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
    new_host_id, revoke, OpenAiAccount, OpenAiClient, OpenAiCorrector, OpenAiOAuth, OpenAiSource,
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

pub const HELP: &str =
    "sona-cli openai (login | status | logout | models) --profile-dir ABSOLUTE_DIR
sona-cli openai correct [lang] --model SLUG --profile-dir ABSOLUTE_DIR
login prints a link. Open it in a browser on this computer and sign in with ChatGPT.
Sona receives the answer on 127.0.0.1 and uses your ChatGPT plan, never an API key or API billing.
correct reads UTF-8 text via stdin and sends only that text to the selected OpenAI model.";

/// What the profile keeps. The installation id survives sign-out.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    host_id: String,
    #[serde(default)]
    client_id: Option<String>,
    #[serde(default)]
    subject: Option<String>,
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
    /// A signed-out record that only keeps the installation id.
    fn signed_out(host_id: String) -> Self {
        Self {
            host_id,
            client_id: None,
            subject: None,
            refresh_token: None,
        }
    }

    /// The registration to reuse, also one whose first sign-in did not finish.
    fn registration(&self) -> Option<OpenAiAccount> {
        Some(OpenAiAccount {
            client_id: self.client_id.clone()?,
            subject: self.subject.clone().unwrap_or_default(),
        })
    }

    fn account(&self) -> Option<OpenAiAccount> {
        Some(OpenAiAccount {
            client_id: self.client_id.clone()?,
            subject: self.subject.clone()?,
        })
    }
}

/// The credential store of one profile directory, shared with the refresh-token saver.
#[derive(Clone)]
struct Vault(Arc<dyn SecureStorage>);

impl Vault {
    fn load(&self) -> Result<Option<Record>> {
        let Some(bytes) = self.0.read()? else {
            return Ok(None);
        };
        let bytes = zeroize::Zeroizing::new(bytes);
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| Error::Storage)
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

    fn update(&self, change: impl FnOnce(&mut Record)) -> Result<()> {
        let mut record = self.load()?.ok_or(Error::Storage)?;
        change(&mut record);
        self.commit(&record)
    }
}

impl RefreshStore for Vault {
    fn save(&self, refresh: &str) -> Result<()> {
        self.update(|r| r.refresh_token = Some(refresh.to_owned()))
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

    /// The installation id is created once and kept.
    fn record(&self) -> Result<Record> {
        if let Some(record) = self.vault.load()? {
            return Ok(record);
        }
        let record = Record::signed_out(new_host_id()?);
        self.vault.commit(&record)?;
        Ok(record)
    }

    fn client(&self) -> Result<OpenAiClient> {
        let record = self.vault.load()?.ok_or(Error::Unauthorized)?;
        let account = record.account().ok_or(Error::Unauthorized)?;
        let refresh = record.refresh_token.clone().ok_or(Error::Unauthorized)?;
        let source = OpenAiSource::new(&account, refresh, self.vault.clone())?;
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
    if o.command == "correct" && args.peek().is_some_and(|a| !a.starts_with('-')) {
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
        "login" | "status" | "logout" | "models" | "correct"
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
                Some(r) if r.refresh_token.is_some() && r.account().is_some() => format!(
                    "Signed in with ChatGPT (registration {}). Refresh token stored. Remote validity not checked.",
                    r.client_id.as_deref().unwrap_or_default()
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
        _ => Err(Error::Protocol),
    }
}

async fn login(dir: &Path) -> Result<()> {
    let profile = Profile::open(dir, true)?;
    let record = profile.record()?;
    let previous = record.registration();
    let returning = record.account().is_some();
    let oauth = OpenAiOAuth::start(&record.host_id, previous).await?;
    let report = oauth.diagnostics();
    drop(record);
    eprintln!(
        "Open this link in a browser on this computer and sign in with ChatGPT:\n{}\n\
         Waiting up to five minutes for the browser. Ctrl+C cancels.",
        oauth.authorization_url()
    );
    let result = tokio::select! {
        result = tokio::time::timeout(SIGN_IN_TIMEOUT, oauth.finish(profile.vault.clone())) => {
            result.map_err(|_| Error::Timeout).and_then(|r| r)
        }
        _ = tokio::signal::ctrl_c() => Err(Error::Cancelled),
    };
    let (account, _source) = match result {
        Ok(signed_in) => signed_in,
        Err(e) => {
            // Keep the issued registration, so the next attempt does not register again.
            if let Some(client) = report.issued_client() {
                let _ = profile.vault.update(|r| {
                    if r.client_id.is_none() {
                        r.client_id = Some(client);
                    }
                });
            }
            explain(&e, returning);
            if let Some(detail) = report.last_failure() {
                eprintln!("Details: {detail}");
            }
            return Err(e);
        }
    };
    profile.vault.update(|r| {
        r.client_id = Some(account.client_id.clone());
        r.subject = Some(account.subject.clone());
    })?;
    eprintln!("Signed in. Sona may now use your ChatGPT plan for text correction.");
    Ok(())
}

fn explain(error: &Error, returning: bool) {
    match error {
        Error::Rejected(403) => eprintln!(
            "ChatGPT did not allow plan usage for Sona. Nothing was saved and no other billing path is used."
        ),
        Error::Conflict if returning => eprintln!(
            "This profile belongs to another ChatGPT account. Run logout first to switch accounts."
        ),
        Error::Unauthorized => eprintln!("Sign-in was cancelled or refused."),
        _ => (),
    }
}

async fn logout(dir: &Path) -> Result<()> {
    let profile = Profile::open(dir, false)?;
    let Some(record) = profile.vault.load()? else {
        println!("Not signed in.");
        return Ok(());
    };
    let revoked = match (record.account(), record.refresh_token.as_deref()) {
        (Some(account), Some(refresh)) => Some(revoke(&account, refresh).await),
        _ => None,
    };
    // Local tokens are removed in any case. The installation id stays.
    profile
        .vault
        .commit(&Record::signed_out(record.host_id.clone()))?;
    match revoked {
        Some(Ok(())) => println!("Signed out. Refresh token revoked and removed."),
        Some(Err(_)) => println!(
            "Signed out locally. OpenAI did not confirm the revocation. You can disconnect Sona in the ChatGPT settings."
        ),
        None => println!("Signed out."),
    }
    Ok(())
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
        for bad in [
            &[][..],
            &["login"],
            &["login", "--profile-dir"],
            &["login", "--model", "x", "--profile-dir", "/p"],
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
    fn rotated_refresh_tokens_keep_the_registration() {
        let vault = Vault(Arc::new(Memory::default()));
        assert!(vault.save("r0").is_err(), "no record yet");
        vault
            .commit(&Record {
                host_id: "urn:uuid:3f2504e0-4f89-41d3-9a0c-0305e82c3301".into(),
                client_id: Some("oaiapp_1".into()),
                subject: Some("user-1".into()),
                refresh_token: Some("r1".into()),
            })
            .unwrap();
        vault.save("r2").unwrap();
        let r = vault.load().unwrap().unwrap();
        assert_eq!(r.refresh_token.as_deref(), Some("r2"));
        assert_eq!(
            r.account(),
            Some(OpenAiAccount {
                client_id: "oaiapp_1".into(),
                subject: "user-1".into()
            })
        );
        assert!(r.host_id.starts_with("urn:uuid:"));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let vault = Vault(Arc::new(Memory::default()));
        vault.0.write(br#"{"host_id":"h","extra":1}"#).unwrap();
        assert_eq!(vault.load().err(), Some(Error::Storage));
    }
}
