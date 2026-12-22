//! OpenAI over the user's ChatGPT plan: sign-in, status, sign-out, model list and
//! correction of typed text. The refresh token lives in the system credential store.
use crate::correct::{EXAMPLE, MAX_INPUT};
use sona_core::{Correction, Error, Outcome, Result};
use sona_credentials::openai::Profile;
use sona_openai::{revoke, OpenAiCorrector, OpenAiOAuth, OpenAiStt};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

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
            let text = match profile.load()? {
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
    let signed_in = profile.load()?.is_some_and(|r| r.refresh_token.is_some());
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
        result = tokio::time::timeout(SIGN_IN_TIMEOUT, oauth.finish(profile.store())) => {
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
    let Some(record) = profile.load()? else {
        profile.delete()?;
        println!("Not signed in.");
        return Ok(());
    };
    let revoked = match record.refresh_token.as_deref() {
        Some(refresh) => Some(revoke(refresh).await),
        None => None,
    };
    // Local tokens are removed in any case.
    profile.delete()?;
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
}
