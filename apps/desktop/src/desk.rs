//! What the window and the dictation share: accounts, choice, providers and the last text.
use crate::accounts::Accounts;
use crate::hotkey::{Combination, Mode};
use crate::platform::{self, Window, ACTIVE};
use crate::provider::{self, Providers};
use crate::settings::{Corrector, General, Model, Service, Settings, Speech, Style};
use crate::{session_code, Code};
use serde::Serialize;
use sona_anthropic::AnthropicOAuth;
use sona_core::{correction_prompt, AuthStatus, Error};
use sona_openai::{OpenAiCorrector, OpenAiOAuth};
use sona_texts::Texts;
use sona_vosk::{DownloadError, Model as VoskModel, Models, MODELS};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{atomic::Ordering, Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::oneshot;

const OPENAI_LIMIT: Duration = Duration::from_secs(5 * 60);
/// Longer, because the user copies a code by hand.
const ANTHROPIC_LIMIT: Duration = Duration::from_secs(10 * 60);

/// A sign-in that waits for the user. Both senders are used at most once.
struct Waiting {
    service: Service,
    code: Option<oneshot::Sender<String>>,
    cancel: Option<oneshot::Sender<()>>,
}

/// The one speech model that is being downloaded.
struct Download {
    name: &'static str,
    percent: u8,
    cancel: Option<oneshot::Sender<()>>,
}

/// A speech model for Vosk, as the window lists it.
#[derive(Serialize)]
struct Listed {
    name: &'static str,
    /// Language tag. The window knows its name.
    language: &'static str,
    bytes: u64,
    /// Matches the system.
    suggested: bool,
    installed: bool,
    chosen: bool,
    /// None unless it is being downloaded.
    percent: Option<u8>,
}

pub struct Desk {
    accounts: Accounts,
    models: Models,
    texts: Texts,
    /// Where the choice is stored.
    file: PathBuf,
    choice: Mutex<Settings>,
    /// What went wrong with the file: "unreadable" or "unsaved". The next save clears it.
    notice: Mutex<Option<Code>>,
    providers: Mutex<Arc<Providers>>,
    /// One reload at a time, so the last one sees the last choice.
    reloading: tokio::sync::Mutex<()>,
    waiting: Mutex<Option<Waiting>>,
    download: Mutex<Option<Download>>,
    /// The last dictation. Never leaves the memory.
    last: Mutex<String>,
    changed: Box<dyn Fn() + Send + Sync>,
}

/// Everything the window shows. Never contains a credential.
#[derive(Serialize)]
pub struct View {
    version: &'static str,
    /// What to do for a dictation, such as "Hold Ctrl + Win".
    hotkey: String,
    /// Only the keys.
    keys: String,
    hotkey_mode: Mode,
    general: General,
    notice: Option<Code>,
    speech: Speech,
    models: Vec<Listed>,
    /// None while the correction is off.
    corrector: Option<Corrector>,
    /// Stays chosen while the correction is off.
    chosen_corrector: Corrector,
    openai_model: Option<Model>,
    /// With the texts to show, in the language of the window.
    styles: Vec<Style>,
    style: u32,
    /// Name of the model that corrects.
    model: Option<String>,
    problem: Option<Code>,
    correction_problem: Option<Code>,
    active: bool,
    openai: Code,
    anthropic: Code,
    waiting: Option<Service>,
    last: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn account_code(status: sona_core::Result<AuthStatus>) -> Code {
    match status {
        Ok(AuthStatus::SignInRequired) => "expired",
        Ok(_) => "in",
        Err(Error::Unauthorized) => "out",
        Err(e) => session_code(&e),
    }
}

fn has_model(settings: &Settings) -> Result<(), Code> {
    if settings.corrector == Corrector::OpenAi && settings.openai_model.is_none() {
        return Err("model");
    }
    Ok(())
}

fn sign_in_code(e: &Error) -> Code {
    match e {
        Error::Rejected(403) => "forbidden",
        Error::Unauthorized | Error::Rejected(400..=428) => "refused",
        e => session_code(e),
    }
}

/// The address carries a one-time challenge, so no message repeats it.
fn browse(url: String) -> Result<(), Code> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|_| "browser")
}

impl Desk {
    pub fn new(
        accounts: Accounts,
        models: Models,
        texts: Texts,
        file: PathBuf,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (choice, notice) = match Settings::load(&file) {
            Ok(settings) => (settings, None),
            Err(e) => {
                eprintln!("{}: {e}", file.display());
                (Settings::default(), Some("unreadable"))
            }
        };
        Self {
            accounts,
            models,
            texts,
            file,
            choice: Mutex::new(choice),
            notice: Mutex::new(notice),
            providers: Mutex::new(Arc::new(Providers::failed("loading"))),
            reloading: tokio::sync::Mutex::default(),
            waiting: Mutex::default(),
            download: Mutex::default(),
            last: Mutex::default(),
            changed: Box::new(changed),
        }
    }

    /// Tells the window to ask for a new view.
    pub fn changed(&self) {
        (self.changed)()
    }

    /// For one dictation. A change applies from the next one.
    pub fn providers(&self) -> Arc<Providers> {
        lock(&self.providers).clone()
    }

    pub fn keep(&self, text: &str) {
        text.clone_into(&mut lock(&self.last));
    }

    pub fn discard(&self) {
        lock(&self.last).clear();
        self.changed();
    }

    /// Creates the providers for the current choice and accounts.
    pub async fn reload(&self) {
        let _one = self.reloading.lock().await;
        let settings = lock(&self.choice).clone();
        // Reading the model again would take seconds.
        let vosk = self.providers().vosk(settings.vosk_model.as_deref());
        if settings.speech == Speech::Vosk && vosk.is_none() {
            *lock(&self.providers) = Arc::new(Providers::failed("loading"));
            self.changed();
        }
        let providers = provider::load(&settings, &self.accounts, &self.models, vosk).await;
        *lock(&self.providers) = Arc::new(providers);
        self.changed();
    }

    fn save(&self, settings: &Settings) -> Result<(), Code> {
        let saved = settings.save(&self.file).map_err(|e| {
            eprintln!("{}: {e}", self.file.display());
            "unsaved"
        });
        *lock(&self.notice) = saved.err();
        saved
    }

    /// Saves first, so the window never shows a choice that a restart would lose.
    fn store(&self, edit: impl FnOnce(&mut Settings) -> Result<(), Code>) -> Result<(), Code> {
        let mut choice = lock(&self.choice);
        let mut new = choice.clone();
        edit(&mut new)?;
        self.save(&new)?;
        *choice = new;
        Ok(())
    }

    /// Applies from the next dictation.
    async fn change(
        &self,
        edit: impl FnOnce(&mut Settings) -> Result<(), Code>,
    ) -> Result<(), Code> {
        let stored = self.store(edit);
        // Loading Vosk takes seconds. The window shows the choice at once.
        self.changed();
        stored?;
        self.reload().await;
        Ok(())
    }

    /// Hands the chosen keys to the keyboard hook.
    pub fn apply_hotkey(&self) {
        let choice = lock(&self.choice);
        platform::use_hotkey(choice.hotkey.clone(), choice.hotkey_mode);
    }

    fn change_hotkey(&self, edit: impl FnOnce(&mut Settings)) -> Result<(), Code> {
        // The dictation still needs its keys to stop.
        if ACTIVE.load(Ordering::SeqCst) {
            return Err("dictating");
        }
        let stored = self.store(|settings| {
            edit(settings);
            Ok(())
        });
        if stored.is_ok() {
            self.apply_hotkey();
        }
        self.changed();
        stored
    }

    /// Takes the next keys pressed in this window.
    pub async fn record_hotkey(&self, window: Window) -> Result<(), Code> {
        if ACTIVE.load(Ordering::SeqCst) {
            return Err("dictating");
        }
        let keys = platform::record(window).await?;
        self.use_hotkey(keys)
    }

    fn use_hotkey(&self, keys: Combination) -> Result<(), Code> {
        self.change_hotkey(|settings| settings.hotkey = keys)
    }

    pub fn use_hotkey_mode(&self, mode: Mode) -> Result<(), Code> {
        self.change_hotkey(|settings| settings.hotkey_mode = mode)
    }

    pub fn general(&self) -> General {
        lock(&self.choice).general
    }

    pub fn use_general(&self, general: General) -> Result<(), Code> {
        let stored = self.store(|settings| {
            settings.general = general;
            Ok(())
        });
        self.changed();
        stored
    }

    /// What to do for a dictation, such as "Hold Ctrl + Win".
    pub fn hotkey(&self) -> String {
        let choice = lock(&self.choice);
        let key = match choice.hotkey_mode {
            Mode::Toggle => "hotkey.press",
            Mode::Both | Mode::Hold => "hotkey.hold",
        };
        let keys = choice.hotkey.label(&self.texts);
        self.texts.fill(key, &[("keys", &keys)])
    }

    async fn account(&self, service: Service) -> Code {
        account_code(match service {
            Service::OpenAi => {
                let client = self.accounts.openai().await;
                client.map(|c| *c.auth_status().borrow())
            }
            Service::Anthropic => {
                let client = self.accounts.anthropic().await;
                client.map(|c| *c.auth_status().borrow())
            }
        })
    }

    async fn need(&self, service: Option<Service>) -> Result<(), Code> {
        match service {
            Some(service) if self.account(service).await != "in" => Err("account"),
            _ => Ok(()),
        }
    }

    pub async fn use_speech(&self, speech: Speech) -> Result<(), Code> {
        self.need(speech.service()).await?;
        self.change(|settings| {
            settings.speech = speech;
            Ok(())
        })
        .await
    }

    fn installed(&self, name: &str) -> Result<&'static VoskModel, Code> {
        VoskModel::find(name)
            .filter(|model| self.models.spec(model).is_ok())
            .ok_or("model")
    }

    /// Also makes Vosk listen.
    pub async fn use_vosk_model(&self, name: &str) -> Result<(), Code> {
        let model = self.installed(name)?;
        self.change(|settings| {
            settings.speech = Speech::Vosk;
            settings.vosk_model = Some(model.name.into());
            Ok(())
        })
        .await
    }

    /// Returns once the model is there.
    pub async fn download_model(&self, name: &str) -> Result<(), Code> {
        let model = VoskModel::find(name).ok_or("model")?;
        let (cancel, cancelled) = oneshot::channel();
        {
            let mut download = lock(&self.download);
            if download.is_some() {
                return Err("downloading");
            }
            *download = Some(Download {
                name: model.name,
                percent: 0,
                cancel: Some(cancel),
            });
        }
        self.changed();
        let progress = |percent| {
            if let Some(download) = lock(&self.download).as_mut() {
                download.percent = percent;
            }
            self.changed();
        };
        let result = tokio::select! {
            result = self.models.download(model, progress) => result.map_err(|e| {
                eprintln!("{e}");
                match e {
                    DownloadError::Network(_) => "network",
                    DownloadError::Damaged => "damaged",
                    DownloadError::Storage(_) => "disk",
                }
            }),
            _ = cancelled => Err("cancelled"),
        };
        *lock(&self.download) = None;
        self.changed();
        result?;
        self.keep_downloaded(model).await
    }

    /// Vosk gets the model only if it had none to use. The provider stays the same.
    async fn keep_downloaded(&self, model: &VoskModel) -> Result<(), Code> {
        let chosen = lock(&self.choice).vosk_model.clone();
        match chosen {
            Some(other) if other != model.name && self.installed(&other).is_ok() => Ok(()),
            _ => {
                self.change(|settings| {
                    settings.vosk_model = Some(model.name.into());
                    Ok(())
                })
                .await
            }
        }
    }

    pub fn cancel_download(&self) {
        let sender = lock(&self.download).as_mut().and_then(|d| d.cancel.take());
        if let Some(sender) = sender {
            let _ = sender.send(());
        }
    }

    /// Refuses the model that Vosk is using, unless Vosk cannot load it. Then a new download helps.
    pub fn delete_model(&self, name: &str) -> Result<(), Code> {
        let model = VoskModel::find(name).ok_or("model")?;
        let broken = self.providers().transcriber.as_ref().err() == Some(&"model");
        self.store(|settings| {
            if settings.vosk_model.as_deref() == Some(name) {
                if settings.speech == Speech::Vosk && !broken {
                    return Err("in-use");
                }
                settings.vosk_model = None;
            }
            Ok(())
        })?;
        let deleted = self.models.delete(model).map_err(|e| {
            eprintln!("{e}");
            "disk"
        });
        self.changed();
        deleted
    }

    /// The one for the language of the system comes first.
    fn listed(&self, chosen: Option<&str>) -> Vec<Listed> {
        let system = platform::languages();
        let system = system.first().and_then(|tag| tag.split('-').next());
        let download = lock(&self.download);
        let download = download.as_ref().map(|d| (d.name, d.percent));
        let mut models: Vec<_> = MODELS
            .iter()
            .map(|model| Listed {
                name: model.name,
                language: model.language,
                bytes: model.bytes,
                suggested: system == Some(model.code()),
                installed: self.models.spec(model).is_ok(),
                chosen: chosen == Some(model.name),
                percent: download
                    .filter(|(name, _)| *name == model.name)
                    .map(|(_, percent)| percent),
            })
            .collect();
        models.sort_by_key(|model| !model.suggested);
        models
    }

    /// Switching off always works.
    pub async fn use_correction(&self, on: bool) -> Result<(), Code> {
        if on {
            let corrector = lock(&self.choice).corrector;
            self.need(corrector.service()).await?;
        }
        self.change(|settings| {
            if on {
                has_model(settings)?;
            }
            settings.correct = on;
            Ok(())
        })
        .await
    }

    pub async fn use_corrector(&self, corrector: Corrector) -> Result<(), Code> {
        self.need(corrector.service()).await?;
        self.change(|settings| {
            settings.corrector = corrector;
            has_model(settings)
        })
        .await
    }

    /// Models of the ChatGPT account, in its order.
    pub async fn models(&self) -> Result<Vec<Model>, Code> {
        let client = self.accounts.openai().await.map_err(|e| session_code(&e))?;
        let models = OpenAiCorrector::models(&client).await.map_err(|e| {
            // The account may have been refused.
            self.changed();
            session_code(&e)
        })?;
        Ok(models
            .into_iter()
            .map(|model| Model {
                settings: model.settings(),
                slug: model.slug,
                name: model.display_name,
            })
            .collect())
    }

    /// Also makes OpenAI correct.
    pub async fn use_model(&self, model: Model) -> Result<(), Code> {
        self.need(Some(Service::OpenAi)).await?;
        self.change(|settings| {
            settings.openai_model = Some(model);
            settings.corrector = Corrector::OpenAi;
            Ok(())
        })
        .await
    }

    pub async fn use_style(&self, id: u32) -> Result<(), Code> {
        self.change(|settings| {
            if !settings.styles.iter().any(|style| style.id == id) {
                return Err("style-missing");
            }
            settings.style = id;
            Ok(())
        })
        .await
    }

    pub async fn save_style(&self, id: Option<u32>, name: &str, text: &str) -> Result<(), Code> {
        self.change(|settings| settings.save_style(id, name, text))
            .await
    }

    pub async fn delete_style(&self, id: u32) -> Result<(), Code> {
        self.change(|settings| {
            settings.delete_style(id);
            Ok(())
        })
        .await
    }

    pub async fn view(&self) -> View {
        let openai = self.account(Service::OpenAi).await;
        let anthropic = self.account(Service::Anthropic).await;
        let settings = lock(&self.choice).clone();
        let language = provider::window_language();
        let providers = self.providers();
        let correcting = providers.correcting.as_ref();
        View {
            version: env!("CARGO_PKG_VERSION"),
            hotkey: self.hotkey(),
            keys: settings.hotkey.label(&self.texts),
            hotkey_mode: settings.hotkey_mode,
            general: settings.general,
            notice: *lock(&self.notice),
            speech: settings.speech,
            models: self.listed(settings.vosk_model.as_deref()),
            corrector: settings.correct.then_some(settings.corrector),
            chosen_corrector: settings.corrector,
            openai_model: settings.openai_model,
            styles: settings
                .styles
                .into_iter()
                .map(|style| Style {
                    text: correction_prompt(&style.text, language).to_owned(),
                    ..style
                })
                .collect(),
            style: settings.style,
            model: correcting.and_then(|c| Some(c.as_ref().ok()?.model.clone())),
            problem: providers.transcriber.as_ref().err().copied(),
            correction_problem: correcting.and_then(|c| c.as_ref().err().copied()),
            active: ACTIVE.load(Ordering::SeqCst),
            openai,
            anthropic,
            waiting: lock(&self.waiting).as_ref().map(|w| w.service),
            last: lock(&self.last).clone(),
        }
    }

    /// Opens the browser and waits until the user is done. The old sign-in stays until then.
    pub async fn sign_in(&self, service: Service) -> Result<(), Code> {
        match service {
            Service::OpenAi => {
                let work = |_| async {
                    let oauth = OpenAiOAuth::start(&self.texts)
                        .await
                        .map_err(|(e, detail)| {
                            eprintln!("OpenAI sign-in: {detail}");
                            match e {
                                Error::Transport => "port",
                                e => session_code(&e),
                            }
                        })?;
                    browse(oauth.authorization_url())?;
                    let done = self.accounts.sign_in_openai(oauth).await;
                    done.map_err(|e| sign_in_code(&e))
                };
                self.wait(service, OPENAI_LIMIT, work).await
            }
            Service::Anthropic => {
                let work = |code: oneshot::Receiver<String>| async {
                    let oauth = AnthropicOAuth::start().map_err(|e| session_code(&e))?;
                    browse(oauth.authorization_url())?;
                    let code = code.await.map_err(|_| "cancelled")?;
                    let done = self.accounts.sign_in_anthropic(oauth, &code).await;
                    done.map_err(|e| sign_in_code(&e))
                };
                self.wait(service, ANTHROPIC_LIMIT, work).await
            }
        }
    }

    async fn wait<F: Future<Output = Result<(), Code>>>(
        &self,
        service: Service,
        limit: Duration,
        work: impl FnOnce(oneshot::Receiver<String>) -> F,
    ) -> Result<(), Code> {
        let (code, entered) = oneshot::channel();
        let (cancel, cancelled) = oneshot::channel();
        {
            let mut waiting = lock(&self.waiting);
            if ACTIVE.load(Ordering::SeqCst) {
                return Err("dictating");
            }
            if waiting.is_some() {
                return Err("waiting");
            }
            *waiting = Some(Waiting {
                service,
                code: Some(code),
                cancel: Some(cancel),
            });
        }
        self.changed();
        let result = tokio::select! {
            result = tokio::time::timeout(limit, work(entered)) => result.unwrap_or(Err("timeout")),
            _ = cancelled => Err("cancelled"),
        };
        *lock(&self.waiting) = None;
        // Even after an error, because a cancel can come just after the sign-in was stored.
        self.reload().await;
        result
    }

    /// The code from the browser, only for Anthropic.
    pub fn enter(&self, text: String) {
        let sender = lock(&self.waiting).as_mut().and_then(|w| w.code.take());
        if let Some(sender) = sender {
            let _ = sender.send(text);
        }
    }

    pub fn cancel(&self) {
        let sender = lock(&self.waiting).as_mut().and_then(|w| w.cancel.take());
        if let Some(sender) = sender {
            let _ = sender.send(());
        }
    }

    /// Always removes the account from this device. The code says what the provider did: "revoked",
    /// "unconfirmed" or nothing ("local").
    pub async fn sign_out(&self, service: Service) -> Result<Code, Code> {
        if ACTIVE.load(Ordering::SeqCst) {
            return Err("dictating");
        }
        if lock(&self.waiting).is_some() {
            return Err("waiting");
        }
        let revoked = match service {
            Service::OpenAi => {
                let revoked = self.accounts.sign_out_openai().await;
                revoked.map(|r| match r {
                    Some(Ok(())) => "revoked",
                    Some(Err(_)) => "unconfirmed",
                    None => "local",
                })
            }
            // Offers no way to revoke.
            Service::Anthropic => self.accounts.sign_out_anthropic().await.map(|()| "local"),
        };
        if revoked.is_ok() {
            let mut choice = lock(&self.choice);
            *choice = choice.clone().without(service);
            // The account is gone in any case. The window tells if the file still names it.
            let _ = self.save(&choice);
        }
        self.reload().await;
        revoked.map_err(|e| session_code(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::{accounts, sign_in_anthropic};
    use crate::settings::tests::Dir;

    fn open(dir: &Dir) -> Desk {
        let models = Models::new(dir.file().with_file_name("models"));
        Desk::new(accounts(), models, Texts::new(["de"]), dir.file(), || {})
    }

    /// Complete for Sona, not for Vosk.
    fn install(dir: &Dir, name: &str) {
        let model = dir.file().with_file_name("models").join(name);
        for file in ["am/final.mdl", "conf/model.conf"] {
            let file = model.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
    }

    #[tokio::test]
    async fn a_speech_model_can_be_deleted_unless_vosk_uses_it() {
        let (desk, dir) = desk("vosk-model", mock());
        let name = "vosk-model-small-fr-0.22";
        assert_eq!(desk.use_vosk_model(name).await, Err("model"));
        assert_eq!(desk.use_vosk_model("../models").await, Err("model"));
        install(&dir, name);
        assert_eq!(desk.use_vosk_model(name).await, Ok(()));
        let model = |view: View| view.models.into_iter().find(|m| m.name == name).unwrap();
        let listed = model(desk.view().await);
        assert!(listed.installed && listed.chosen);
        assert_eq!(desk.view().await.speech, Speech::Vosk);
        // Whatever became of the empty files, Vosk is said to work here.
        *lock(&desk.providers) = Arc::new(Providers::failed("loading"));
        assert_eq!(desk.delete_model(name), Err("in-use"));
        assert!(model(desk.view().await).installed);

        desk.store(|settings| {
            settings.speech = Speech::Mock;
            Ok(())
        })
        .unwrap();
        assert_eq!(desk.delete_model(name), Ok(()));
        let listed = model(desk.view().await);
        assert!(!listed.installed && !listed.chosen);
        assert_eq!(Settings::load(&dir.file()).unwrap().vosk_model, None);
    }

    #[tokio::test]
    async fn a_download_never_changes_the_provider() {
        let (desk, dir) = desk("downloaded-vosk-model", mock());
        let find = |name| VoskModel::find(name).unwrap();
        let first = find("vosk-model-small-fr-0.22");
        let second = find("vosk-model-small-de-0.15");
        for model in [first, second] {
            install(&dir, model.name);
            assert_eq!(desk.keep_downloaded(model).await, Ok(()));
            let settings = Settings::load(&dir.file()).unwrap();
            assert_eq!(settings.speech, Speech::Mock);
            assert_eq!(settings.vosk_model.as_deref(), Some(first.name));
        }
    }

    #[tokio::test]
    async fn a_model_that_vosk_cannot_load_can_be_deleted() {
        let name = "vosk-model-small-fr-0.22";
        let settings = Settings {
            vosk_model: Some(name.into()),
            ..Settings::default()
        };
        let (desk, dir) = desk("broken-vosk-model", settings);
        install(&dir, name);
        *lock(&desk.providers) = Arc::new(Providers::failed("model"));
        assert_eq!(desk.delete_model(name), Ok(()));
        assert_eq!(Settings::load(&dir.file()).unwrap().vosk_model, None);
    }

    #[tokio::test]
    async fn without_a_speech_model_vosk_says_so() {
        let (desk, _dir) = desk("no-vosk-model", Settings::default());
        desk.reload().await;
        assert_eq!(desk.view().await.problem, Some("model"));
    }

    /// The directory has to outlive the desk.
    fn desk(name: &str, settings: Settings) -> (Desk, Dir) {
        let dir = Dir::new(name);
        settings.save(&dir.file()).unwrap();
        (open(&dir), dir)
    }

    /// A directory in place of the file makes every save fail.
    fn break_file(dir: &Dir) {
        std::fs::remove_file(dir.file()).unwrap();
        std::fs::create_dir(dir.file()).unwrap();
    }

    fn mock() -> Settings {
        Settings {
            speech: Speech::Mock,
            correct: true,
            corrector: Corrector::Anthropic,
            ..Settings::default()
        }
    }

    #[tokio::test]
    async fn signing_out_turns_off_what_used_the_account() {
        let (desk, dir) = desk("sign-out", mock());
        assert_eq!(desk.view().await.problem, Some("loading"));
        desk.reload().await;
        let view = desk.view().await;
        assert_eq!((view.problem, view.anthropic), (None, "out"));
        assert_eq!(view.correction_problem, Some("login"));

        assert_eq!(desk.sign_out(Service::Anthropic).await, Ok("local"));
        let view = desk.view().await;
        assert_eq!(view.speech, Speech::Mock);
        assert_eq!((view.corrector, view.correction_problem), (None, None));
        assert!(!Settings::load(&dir.file()).unwrap().correct);
    }

    #[tokio::test]
    async fn signing_out_applies_even_if_it_cannot_be_saved() {
        let (desk, dir) = desk("sign-out-unsaved", mock());
        break_file(&dir);
        assert_eq!(desk.sign_out(Service::Anthropic).await, Ok("local"));
        let view = desk.view().await;
        assert_eq!((view.corrector, view.notice), (None, Some("unsaved")));
    }

    #[tokio::test]
    async fn a_change_that_cannot_be_saved_is_not_applied() {
        let (desk, dir) = desk("unsaved", mock());
        break_file(&dir);
        assert_eq!(desk.use_style(1).await, Err("unsaved"));
        let view = desk.view().await;
        assert_eq!((view.style, view.notice), (0, Some("unsaved")));
        std::fs::remove_dir(dir.file()).unwrap();
        assert_eq!(desk.use_style(1).await, Ok(()));
        let view = desk.view().await;
        assert_eq!((view.style, view.notice), (1, None));
        assert_eq!(Settings::load(&dir.file()).unwrap().style, 1);
    }

    #[tokio::test]
    async fn a_damaged_file_means_the_defaults_and_a_notice() {
        let dir = Dir::new("notice");
        std::fs::write(dir.file(), "{").unwrap();
        let view = open(&dir).view().await;
        assert_eq!(view.notice, Some("unreadable"));
        assert_eq!((view.speech, view.corrector), (Speech::Vosk, None));
    }

    #[tokio::test]
    async fn the_cloud_needs_an_account_and_openai_a_model() {
        let settings = Settings {
            correct: false,
            ..mock()
        };
        let (desk, _dir) = desk("locks", settings);
        assert_eq!(desk.use_speech(Speech::OpenAi).await, Err("account"));
        assert_eq!(desk.use_speech(Speech::Anthropic).await, Err("account"));
        assert_eq!(desk.use_corrector(Corrector::OpenAi).await, Err("account"));
        assert_eq!(desk.use_model(Model::default()).await, Err("account"));
        assert_eq!(desk.use_correction(true).await, Err("account"));
        assert_eq!(desk.use_correction(false).await, Ok(()));

        sign_in_anthropic(&desk.accounts).await;
        assert_eq!(desk.use_correction(true).await, Ok(()));
        assert_eq!(desk.view().await.corrector, Some(Corrector::Anthropic));

        let mut openai = Settings {
            corrector: Corrector::OpenAi,
            ..mock()
        };
        assert_eq!(has_model(&openai), Err("model"));
        openai.openai_model = Some(Model::default());
        assert_eq!(has_model(&openai), Ok(()));
    }

    #[tokio::test]
    async fn the_window_gets_the_supplied_instruction_as_text() {
        let (desk, _dir) = desk("styles", mock());
        let text = desk.view().await.styles[0].text.clone();
        assert!(!text.is_empty());
        assert_eq!(desk.save_style(Some(0), "Standard", &text).await, Ok(()));
        assert_eq!(lock(&desk.choice).styles[0].text, "");
        assert_eq!(desk.save_style(None, "Kurz", "Kürze.").await, Ok(()));
        assert_eq!(desk.view().await.style, 2);
        assert_eq!(desk.use_style(9).await, Err("style-missing"));
        assert_eq!(desk.delete_style(2).await, Ok(()));
        assert_eq!(desk.view().await.style, 0);
    }

    #[tokio::test]
    async fn a_new_hotkey_is_saved_and_shown() {
        let (desk, dir) = desk("hotkey", mock());
        assert_eq!(desk.hotkey(), "Strg + Win halten");
        assert_eq!(desk.use_hotkey("alt+f5".parse().unwrap()), Ok(()));
        assert_eq!(desk.use_hotkey_mode(Mode::Toggle), Ok(()));
        let view = desk.view().await;
        assert_eq!(view.hotkey, "Alt + F5 drücken");
        assert_eq!(
            (view.keys.as_str(), view.hotkey_mode),
            ("Alt + F5", Mode::Toggle)
        );
        let saved = Settings::load(&dir.file()).unwrap();
        assert_eq!(String::from(saved.hotkey), "alt+f5");

        break_file(&dir);
        assert_eq!(desk.use_hotkey_mode(Mode::Hold), Err("unsaved"));
        assert_eq!(desk.view().await.hotkey_mode, Mode::Toggle);
    }

    #[tokio::test]
    async fn one_sign_in_waits_until_it_is_cancelled() {
        let (desk, _dir) = desk("cancel", mock());
        let hour = Duration::from_secs(3600);
        let first = desk.wait(Service::OpenAi, hour, |_| std::future::pending());
        let others = async {
            assert_eq!(desk.view().await.waiting, Some(Service::OpenAi));
            let second = desk.wait(Service::Anthropic, hour, |_| async { Ok(()) });
            assert_eq!(second.await, Err("waiting"));
            assert_eq!(desk.sign_out(Service::Anthropic).await, Err("waiting"));
            desk.cancel();
            desk.cancel();
        };
        assert_eq!(tokio::join!(first, others).0, Err("cancelled"));
        assert_eq!(desk.view().await.waiting, None);
    }

    #[tokio::test]
    async fn the_code_reaches_the_sign_in_and_time_runs_out() {
        let (desk, _dir) = desk("code", mock());
        let hour = Duration::from_secs(3600);
        let check = |code: oneshot::Receiver<String>| async {
            assert_eq!(code.await.unwrap(), "abc");
            Ok(())
        };
        let done = desk.wait(Service::Anthropic, hour, check);
        assert_eq!(
            tokio::join!(done, async { desk.enter("abc".into()) }).0,
            Ok(())
        );
        let slow = desk.wait(Service::OpenAi, Duration::ZERO, |_| std::future::pending());
        assert_eq!(slow.await, Err("timeout"));
    }

    #[tokio::test]
    async fn the_last_dictation_can_be_discarded() {
        let (desk, _dir) = desk("last", mock());
        desk.keep("Hallo");
        assert_eq!(desk.view().await.last, "Hallo");
        desk.discard();
        assert_eq!(desk.view().await.last, "");
    }
}
