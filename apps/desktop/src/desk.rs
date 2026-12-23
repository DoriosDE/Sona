//! What the window and the dictation share: accounts, choice, providers and the last text.
use crate::accounts::Accounts;
use crate::platform::{self, ACTIVE};
use crate::provider::{self, Providers};
use crate::settings::{Corrector, Service, Settings, Speech};
use crate::{session_code, Code};
use serde::Serialize;
use sona_anthropic::AnthropicOAuth;
use sona_core::{AuthStatus, Error};
use sona_openai::OpenAiOAuth;
use sona_texts::Texts;
use std::future::Future;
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

pub struct Desk {
    accounts: Accounts,
    hotkey: String,
    /// The error keeps every dictation from starting, for example a wrong hotkey.
    choice: Mutex<Result<Settings, Code>>,
    providers: Mutex<Arc<Providers>>,
    /// One reload at a time, so the last one sees the last choice.
    reloading: tokio::sync::Mutex<()>,
    waiting: Mutex<Option<Waiting>>,
    /// The last dictation. Never leaves the memory.
    last: Mutex<String>,
    changed: Box<dyn Fn() + Send + Sync>,
}

/// Everything the window shows. Never contains a credential.
#[derive(Serialize)]
pub struct View {
    version: &'static str,
    hotkey: String,
    speech: Option<Speech>,
    /// None while the correction is off.
    corrector: Option<Corrector>,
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

fn account(status: sona_core::Result<AuthStatus>) -> Code {
    match status {
        Ok(AuthStatus::SignInRequired) => "expired",
        Ok(_) => "in",
        Err(Error::Unauthorized) => "out",
        Err(e) => session_code(&e),
    }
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
        hotkey: String,
        choice: Result<Settings, Code>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            accounts,
            hotkey,
            choice: Mutex::new(choice),
            providers: Mutex::new(Arc::new(Providers::failed("loading"))),
            reloading: tokio::sync::Mutex::default(),
            waiting: Mutex::default(),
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
        let choice = lock(&self.choice).clone();
        let providers = match choice {
            Ok(settings) => {
                // Reading the model again would take seconds.
                let vosk = self.providers().vosk();
                if settings.speech == Speech::Vosk && vosk.is_none() {
                    *lock(&self.providers) = Arc::new(Providers::failed("loading"));
                    self.changed();
                }
                provider::load(&settings, &self.accounts, vosk).await
            }
            Err(code) => Providers::failed(code),
        };
        *lock(&self.providers) = Arc::new(providers);
        self.changed();
    }

    pub async fn view(&self) -> View {
        let openai = self.accounts.openai().await;
        let anthropic = self.accounts.anthropic().await;
        let settings = lock(&self.choice).clone().ok();
        let providers = self.providers();
        let correcting = providers.correcting.as_ref();
        View {
            version: env!("CARGO_PKG_VERSION"),
            hotkey: self.hotkey.clone(),
            speech: settings.as_ref().map(|s| s.speech),
            corrector: settings.filter(|s| s.correct).map(|s| s.corrector),
            model: correcting.and_then(|c| Some(c.as_ref().ok()?.model.clone())),
            problem: providers.transcriber.as_ref().err().copied(),
            correction_problem: correcting.and_then(|c| c.as_ref().err().copied()),
            active: ACTIVE.load(Ordering::SeqCst),
            openai: account(openai.map(|c| *c.auth_status().borrow())),
            anthropic: account(anthropic.map(|c| *c.auth_status().borrow())),
            waiting: lock(&self.waiting).as_ref().map(|w| w.service),
            last: lock(&self.last).clone(),
        }
    }

    /// Opens the browser and waits until the user is done. The old sign-in stays until then.
    pub async fn sign_in(&self, service: Service) -> Result<(), Code> {
        match service {
            Service::OpenAi => {
                let work = |_| async {
                    let oauth = OpenAiOAuth::start(&Texts::new(platform::languages()))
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
            if let Ok(settings) = choice.as_mut() {
                *settings = std::mem::take(settings).without(service);
            }
        }
        self.reload().await;
        revoked.map_err(|e| session_code(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::tests::accounts;

    fn desk(choice: Result<Settings, Code>) -> Desk {
        Desk::new(accounts(), String::new(), choice, || {})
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
        let desk = desk(Ok(mock()));
        assert_eq!(desk.view().await.problem, Some("loading"));
        desk.reload().await;
        let view = desk.view().await;
        assert_eq!((view.problem, view.anthropic), (None, "out"));
        assert_eq!(view.correction_problem, Some("login"));

        assert_eq!(desk.sign_out(Service::Anthropic).await, Ok("local"));
        let view = desk.view().await;
        assert_eq!(view.speech, Some(Speech::Mock));
        assert_eq!((view.corrector, view.correction_problem), (None, None));
    }

    #[tokio::test]
    async fn a_wrong_choice_survives_a_reload() {
        let desk = desk(Err("hotkey"));
        desk.reload().await;
        assert_eq!(desk.view().await.problem, Some("hotkey"));
    }

    #[tokio::test]
    async fn one_sign_in_waits_until_it_is_cancelled() {
        let desk = desk(Ok(mock()));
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
        let desk = desk(Ok(mock()));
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
        let desk = desk(Ok(mock()));
        desk.keep("Hallo");
        assert_eq!(desk.view().await.last, "Hallo");
        desk.discard();
        assert_eq!(desk.view().await.last, "");
    }
}
