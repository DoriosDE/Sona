//! Test the dictation correction with typed text. stdout carries the inserted text only.
use crate::{credentials, oauth};
use sona_anthropic::{AnthropicClient, AnthropicCorrector};
use sona_core::{Correction, Corrector, Error, Outcome, Result, ScriptedCorrector};
use std::{
    io::{self, Read},
    path::PathBuf,
    sync::Arc,
};

pub const EXAMPLE: &str = "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr";
const EXAMPLE_FIXED: &str = "Wir treffen uns am Mittwoch um 14 Uhr.";
const MAX_INPUT: u64 = 64 * 1024;

#[derive(Default)]
struct Options {
    language: Option<String>,
    model: Option<String>,
    helper: Option<PathBuf>,
    oauth_dir: Option<PathBuf>,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options> {
    let mut o = Options::default();
    let mut args = args.peekable();
    if args.peek().is_some_and(|a| !a.starts_with('-')) {
        o.language = args.next();
    }
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(Error::Protocol)?;
        let slot = match flag.as_str() {
            "--model" => o.model.replace(value).is_some(),
            "--token-helper" => o.helper.replace(value.into()).is_some(),
            "--oauth-dir" => o.oauth_dir.replace(value.into()).is_some(),
            _ => true,
        };
        if slot {
            return Err(Error::Protocol);
        }
    }
    if o.helper.is_some() && o.oauth_dir.is_some() {
        return Err(Error::Protocol);
    }
    Ok(o)
}

fn client(o: &Options) -> Result<Arc<AnthropicClient>> {
    Ok(Arc::new(match (&o.helper, &o.oauth_dir) {
        (Some(path), None) => credentials::client(Some(path.clone()))?,
        (None, Some(dir)) => oauth::client(dir.clone())?,
        _ => credentials::client(None)?,
    }))
}

/// `models` lists what the account offers. Nothing is preselected.
pub async fn models(args: impl Iterator<Item = String>) -> Result<()> {
    let o = parse(args)?;
    if o.language.is_some() || o.model.is_some() {
        return Err(Error::Protocol);
    }
    for m in AnthropicCorrector::models(&*client(&o)?).await? {
        let effort = m.effort.map(|e| e.as_str()).unwrap_or("-");
        println!("{}\t{}\teffort={effort}", m.id, m.display_name);
    }
    Ok(())
}

/// `correct` reads UTF-8 text from stdin. `--model scripted` runs offline.
pub async fn correct(args: impl Iterator<Item = String>) -> Result<()> {
    let o = parse(args)?;
    let language = o.language.as_deref().unwrap_or("de").to_ascii_lowercase();
    let model = o.model.as_deref().ok_or_else(|| {
        eprintln!("Specify --model ID. List the models with: sona-cli models");
        Error::Protocol
    })?;
    let mut text = String::new();
    io::stdin()
        .take(MAX_INPUT)
        .read_to_string(&mut text)
        .map_err(|_| Error::Protocol)?;
    let text = text.trim().to_owned();
    let mut report: Option<Arc<AnthropicCorrector>> = None;
    let corrector: Arc<dyn Corrector> = if model == "scripted" {
        if o.helper.is_some() || o.oauth_dir.is_some() {
            return Err(Error::Protocol);
        }
        Arc::new(ScriptedCorrector::new().reply(EXAMPLE, EXAMPLE_FIXED))
    } else {
        let client = client(&o)?;
        let found = AnthropicCorrector::models(&client)
            .await?
            .into_iter()
            .find(|m| m.id == model)
            .ok_or(Error::ModelUnavailable)?;
        let anthropic = Arc::new(AnthropicCorrector::new(client, found)?);
        report = Some(anthropic.clone());
        anthropic
    };
    eprintln!("Sona · {} · correcting …", corrector.id());
    let correction = Correction::start(Some(corrector), text, &language);
    tokio::select! {
        outcome = correction.finish() => match outcome {
            Outcome::Unavailable { original, error } => {
                println!("{original}");
                eprintln!("Correction unavailable, original kept.");
                if let Some(reason) = report.and_then(|c| c.last_failure()) {
                    eprintln!("Reason: {reason}");
                }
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

    fn args(list: &[&str]) -> impl Iterator<Item = String> {
        list.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn options() {
        let o = parse(args(&["en", "--model", "m", "--oauth-dir", "/x"])).unwrap();
        assert_eq!(o.language.as_deref(), Some("en"));
        assert_eq!(o.model.as_deref(), Some("m"));
        assert!(o.oauth_dir.is_some());
        for bad in [
            &["--model"][..],
            &["--model", "a", "--model", "b"],
            &["--unknown", "x"],
            &["--token-helper", "/a", "--oauth-dir", "/b"],
        ] {
            assert!(parse(args(bad)).is_err());
        }
    }
}
