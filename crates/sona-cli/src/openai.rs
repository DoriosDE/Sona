//! OpenAI over the user's ChatGPT plan: sign-in, status, sign-out, model list and
//! correction of typed text. The refresh token lives in the system credential store.
use crate::{
    correct::{EXAMPLE, MAX_INPUT},
    oauth::{create_profile_dir, lock_dir},
};
use serde::{Deserialize, Serialize};
use sona_anthropic::SecureStorage;
use sona_core::{Correction, Error, Outcome, Result};
use sona_openai::{
    revoke, OpenAiAccount, OpenAiClient, OpenAiCorrector, OpenAiOAuth, OpenAiSource, OpenAiStt,
    RefreshStore,
};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use zeroize::Zeroize;

const SERVICE: &str = "sona.openai.oauth.v1";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

pub const HELP: &str = "sona-cli openai login --profile-dir ABSOLUTE_DIR
sona-cli openai (status | logout | models) --profile-dir ABSOLUTE_DIR
sona-cli openai correct [lang] --model SLUG --profile-dir ABSOLUTE_DIR
sona-cli openai stt [lang] --profile-dir ABSOLUTE_DIR
login signs in with ChatGPT (Codex client). It prints a link:
open it in a browser on this computer, the answer arrives on localhost:1455 or 1457.
Sona signs in with your ChatGPT plan and never uses an API key.
correct reads UTF-8 text via stdin and sends only that text to the selected OpenAI model.
stt is experimental: it reads raw s16le mono 16 kHz via stdin and sends the audio to an OpenAI
service that is not documented for apps with a ChatGPT sign-in.";

/// What the profile keeps: the ChatGPT account id and the refresh token.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account_id: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
}

impl Drop for Record {
    fn drop(&mut self) {
        if let Some(t) = &mut self.refresh_token {
            t.zeroize();
        }
    }
}

impl Record {
    fn account(&self) -> OpenAiAccount {
        OpenAiAccount {
            account_id: self.account_id.clone(),
        }
    }
}

/// The credential store of one profile directory, shared with the refresh-token saver.
#[derive(Clone)]
struct Vault(Arc<dyn SecureStorage>);

impl Vault {
    /// A record of an older Sona (dynamic registration) counts as signed out.
    fn load(&self) -> Result<Option<Record>> {
        let Some(bytes) = self.0.read()? else {
            return Ok(None);
        };
        let bytes = zeroize::Zeroizing::new(bytes);
        Ok(serde_json::from_slice(&bytes).ok())
    }

    /// Writes and reads back, so a silently failing store is noticed.
    fn commit(&self, record: &Record) -> Result<()> {
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(record).map_err(|_| Error::Storage)?);
        self.0.write(&bytes)?;
        let stored = zeroize::Zeroizing::new(self.0.read()?.ok_or(Error::Storage)?);
        if *stored != *bytes {
            return Err(Error::Storage);
        }
        Ok(())
    }
}

impl RefreshStore for Vault {
    /// A rotated refresh token for the stored login.
    fn save(&self, refresh: &str) -> Result<()> {
        let mut record = self.load()?.ok_or(Error::Storage)?;
        record.refresh_token.zeroize();
        record.refresh_token = Some(refresh.to_owned());
        self.commit(&record)
    }

    /// A new login, or a refresh that returned another account id.
    fn save_login(&self, account: &OpenAiAccount, refresh: &str) -> Result<()> {
        self.commit(&Record {
            account_id: account.account_id.clone(),
            refresh_token: Some(refresh.to_owned()),
        })
    }
}

struct Profile {
    vault: Vault,
    _lock: File,
}

impl Profile {
    fn open(dir: &Path, create: bool) -> Result<Self> {
        if !dir.is_absolute() {
            return Err(Error::Protocol);
        }
        if create && !dir.try_exists().map_err(|_| Error::Storage)? {
            create_profile_dir(dir).map_err(|_| Error::Storage)?;
        }
        let lock = lock_dir(dir)?;
        let vault = Vault(Arc::from(crate::vault::open_service(dir, SERVICE)?));
        Ok(Self { vault, _lock: lock })
    }

    fn client(&self) -> Result<OpenAiClient> {
        let record = self.vault.load()?.ok_or(Error::Unauthorized)?;
        let refresh = record.refresh_token.clone().ok_or(Error::Unauthorized)?;
        let source = OpenAiSource::new(&record.account(), refresh, self.vault.clone())?;
        Ok(OpenAiClient::with_source(Arc::new(source)))
    }
}

#[derive(Debug, Default, PartialEq)]
struct Options {
    command: String,
    language: Option<String>,
    model: Option<String>,
    dir: Option<PathBuf>,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options> {
    let mut o = Options {
        command: args.next().ok_or(Error::Protocol)?,
        ..Options::default()
    };
    let mut args = args.peekable();
    let spoken = matches!(o.command.as_str(), "correct" | "stt");
    if spoken && args.peek().is_some_and(|a| !a.starts_with('-')) {
        o.language = args.next();
    }
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(Error::Protocol)?;
        let taken = match flag.as_str() {
            "--profile-dir" => o.dir.replace(value.into()).is_some(),
            "--model" if o.command == "correct" => o.model.replace(value).is_some(),
            _ => true,
        };
        if taken {
            return Err(Error::Protocol);
        }
    }
    let known = matches!(
        o.command.as_str(),
        "login" | "status" | "logout" | "models" | "correct" | "stt"
    );
    if !known || o.dir.is_none() || (o.command == "correct" && o.model.is_none()) {
        return Err(Error::Protocol);
    }
    Ok(o)
}

pub async fn run(args: impl Iterator<Item = String>) -> Result<()> {
    let args: Vec<String> = args.collect();
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        println!("{HELP}");
        return Ok(());
    }
    let o = parse(args.into_iter()).inspect_err(|_| eprintln!("{HELP}"))?;
    let dir = o.dir.clone().expect("checked by parse");
    match o.command.as_str() {
        "login" => login(&dir).await,
        "status" => {
            let profile = Profile::open(&dir, false)?;
            let text = match profile.vault.load()? {
                Some(r) if r.refresh_token.is_some() => format!(
                    "Signed in with ChatGPT (account {}). Refresh token stored. Remote validity not checked.",
                    r.account_id.as_deref().unwrap_or("unknown")
                ),
                _ => "Not signed in.".to_owned(),
            };
            println!("{text}");
            Ok(())
        }
        "logout" => logout(&dir).await,
        "models" => {
            let client = Profile::open(&dir, false)?.client()?;
            let models = OpenAiCorrector::models(&client).await?;
            if models.is_empty() {
                eprintln!("The plan offers no models for this app.");
            }
            for m in models {
                println!("{}\t{}", m.slug, m.display_name);
            }
            Ok(())
        }
        "correct" => correct(&o, &dir).await,
        "stt" => stt(&o, &dir).await,
        _ => Err(Error::Protocol),
    }
}

async fn login(dir: &Path) -> Result<()> {
    let profile = Profile::open(dir, true)?;
    let signed_in = profile
        .vault
        .load()?
        .is_some_and(|r| r.refresh_token.is_some());
    if signed_in {
        eprintln!("This profile is already signed in. Run logout first to switch accounts.");
        return Err(Error::Conflict);
    }
    let oauth = OpenAiOAuth::start().await.map_err(failed)?;
    eprintln!(
        "Open this link in a browser on this computer and sign in with ChatGPT:\n{}\n\
         Waiting up to five minutes for the browser. Ctrl+C cancels.",
        oauth.authorization_url()
    );
    let report = oauth.diagnostics();
    let result = tokio::select! {
        result = tokio::time::timeout(SIGN_IN_TIMEOUT, oauth.finish(profile.vault.clone())) => {
            result.map_err(|_| Error::Timeout).and_then(|r| r)
        }
        _ = tokio::signal::ctrl_c() => Err(Error::Cancelled),
    };
    match result {
        Ok((account, _)) => {
            eprintln!(
                "Signed in (account {}). Sona may now use this account for text correction and, if you start it, transcription.",
                account.account_id.as_deref().unwrap_or("unknown")
            );
            Ok(())
        }
        Err(e) => {
            if e == Error::Unauthorized {
                eprintln!("Sign-in was cancelled or refused.");
            }
            if let Some(detail) = report.last_failure() {
                eprintln!("Details: {detail}");
            }
            Err(e)
        }
    }
}

/// A sign-in that failed before the browser step, with its reason.
fn failed((error, detail): (Error, String)) -> Error {
    eprintln!("Sign-in could not start: {detail}");
    error
}

async fn logout(dir: &Path) -> Result<()> {
    let profile = Profile::open(dir, false)?;
    let Some(record) = profile.vault.load()? else {
        profile.vault.0.delete()?;
        println!("Not signed in.");
        return Ok(());
    };
    let revoked = match record.refresh_token.as_deref() {
        Some(refresh) => Some(revoke(refresh).await),
        None => None,
    };
    // Local tokens are removed in any case.
    profile.vault.0.delete()?;
    match revoked {
        Some(Ok(())) => println!("Signed out. Refresh token revoked and removed."),
        Some(Err(_)) => println!(
            "Signed out locally. OpenAI did not confirm the revocation. You can disconnect the app in the ChatGPT settings."
        ),
        None => println!("Signed out."),
    }
    Ok(())
}

async fn stt(o: &Options, dir: &Path) -> Result<()> {
    let language = o.language.as_deref().unwrap_or("de");
    let client = Arc::new(Profile::open(dir, false)?.client()?);
    let provider = Arc::new(OpenAiStt::with_client(client));
    let result = crate::dictate("openai", language, provider.clone()).await;
    eprintln!("{}", provider.report());
    result
}

async fn correct(o: &Options, dir: &Path) -> Result<()> {
    let language = o.language.as_deref().unwrap_or("de").to_ascii_lowercase();
    let client = Arc::new(Profile::open(dir, false)?.client()?);
    let model = o.model.clone().expect("checked by parse");
    let corrector = Arc::new(OpenAiCorrector::new(client, model, String::new())?);
    let mut text = String::new();
    io::stdin()
        .take(MAX_INPUT)
        .read_to_string(&mut text)
        .map_err(|_| Error::Protocol)?;
    let text = text.trim().to_owned();
    if text.is_empty() {
        eprintln!("Type or pipe the text to correct, for example:\necho \"{EXAMPLE}\" | sona-cli openai correct de --model SLUG --profile-dir DIR");
        return Err(Error::Protocol);
    }
    eprintln!(
        "Sona · openai-correction · {} · correcting …",
        corrector.model()
    );
    let correction = Correction::start(Some(corrector.clone()), text, &language);
    tokio::select! {
        outcome = correction.finish() => match outcome {
            Outcome::Unavailable { original, error } => {
                println!("{original}");
                eprintln!("Correction unavailable, original kept.");
                if let Some(reason) = corrector.last_failure() {
                    eprintln!("Reason: {reason}");
                }
                eprintln!("{}", corrector.diagnostics().report());
                Err(error)
            }
            outcome => {
                println!("{}", outcome.text());
                eprintln!("{}", corrector.diagnostics().report());
                Ok(())
            }
        },
        _ = tokio::signal::ctrl_c() => Err(Error::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn options() {
        let o = parse(args(&[
            "correct",
            "en",
            "--model",
            "gpt-x",
            "--profile-dir",
            "/p",
        ]))
        .unwrap();
        assert_eq!(o.language.as_deref(), Some("en"));
        assert_eq!(o.model.as_deref(), Some("gpt-x"));
        assert_eq!(o.dir, Some("/p".into()));
        assert!(parse(args(&["login", "--profile-dir", "/p"])).is_ok());
        let o = parse(args(&["stt", "de", "--profile-dir", "/p"])).unwrap();
        assert_eq!(o.language.as_deref(), Some("de"));
        assert!(parse(args(&["stt", "--model", "x", "--profile-dir", "/p"])).is_err());
        for bad in [
            &["login", "--device", "--profile-dir", "/p"][..],
            &[][..],
            &["login"],
            &["login", "--profile-dir"],
            &["login", "--model", "x", "--profile-dir", "/p"],
            &["login", "--client-id", "x", "--profile-dir", "/p"],
            &["login", "--codex-legacy", "--profile-dir", "/p"],
            &["correct", "--profile-dir", "/p"],
            &["status", "--profile-dir", "/a", "--profile-dir", "/b"],
            &["delete", "--profile-dir", "/p"],
        ] {
            assert!(parse(args(bad)).is_err(), "{bad:?}");
        }
    }

    #[derive(Default)]
    struct Memory(Mutex<Option<Vec<u8>>>);
    impl SecureStorage for Memory {
        fn read(&self) -> Result<Option<Vec<u8>>> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&self, data: &[u8]) -> Result<()> {
            self.0.lock().unwrap().replace(data.to_vec());
            Ok(())
        }
        fn delete(&self) -> Result<()> {
            self.0.lock().unwrap().take();
            Ok(())
        }
    }

    #[test]
    fn login_and_rotation_keep_the_account_id() {
        let vault = Vault(Arc::new(Memory::default()));
        assert!(vault.save("r0").is_err(), "no login yet");
        let account = OpenAiAccount {
            account_id: Some("acc-1".into()),
        };
        vault.save_login(&account, "r1").unwrap();
        vault.save("r2").unwrap();
        let r = vault.load().unwrap().unwrap();
        assert_eq!(r.refresh_token.as_deref(), Some("r2"));
        assert_eq!(r.account(), account);

        let moved = OpenAiAccount {
            account_id: Some("acc-2".into()),
        };
        vault.save_login(&moved, "r3").unwrap();
        assert_eq!(vault.load().unwrap().unwrap().account(), moved);
    }

    #[test]
    fn records_of_the_registered_login_count_as_signed_out() {
        let vault = Vault(Arc::new(Memory::default()));
        vault
            .0
            .write(br#"{"host_id":"h","client_id":"oaiapp_1","subject":"u","refresh_token":"r"}"#)
            .unwrap();
        assert!(vault.load().unwrap().is_none());
        assert!(vault.save("r2").is_err());
    }
}
