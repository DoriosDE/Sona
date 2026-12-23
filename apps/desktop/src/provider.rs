//! Creates the speech provider and the optional corrector once at startup. The choice comes from the
//! environment until the settings exist. A failure never switches to another provider.
use crate::{session_code, Code};
use sona_anthropic::{AnthropicClient, AnthropicCorrector, AnthropicLogin, AnthropicStt};
use sona_core::{Corrector, Transcriber};
use sona_credentials::Profile;
use sona_mock::{MockStt, ScriptedCorrector};
use sona_openai::{OpenAiClient, OpenAiCorrector, OpenAiLogin, OpenAiStt};
use sona_vosk::{LoadError, ModelSpec, VoskStt};
use std::{cell::LazyCell, path::Path, sync::Arc, time::Duration};

pub const LANGUAGE: &str = "de";

pub struct Correcting {
    pub corrector: Arc<dyn Corrector>,
    /// Shown in the overlay.
    pub model: String,
}

pub struct Providers {
    pub transcriber: Result<Arc<dyn Transcriber>, Code>,
    /// None if switched off. After an error Sona inserts the original and names the reason.
    pub correcting: Option<Result<Correcting, Code>>,
}

impl Providers {
    pub fn failed(code: Code) -> Self {
        Self {
            transcriber: Err(code),
            correcting: None,
        }
    }
}

fn openai(profiles: &Path) -> Result<Arc<OpenAiClient>, Code> {
    Profile::open(&profiles.join("openai"), OpenAiLogin::SERVICE, false)
        .and_then(|profile| OpenAiLogin::new(profile).client())
        .map(Arc::new)
        .map_err(|e| session_code(&e))
}

fn anthropic(profiles: &Path) -> Result<Arc<AnthropicClient>, Code> {
    Profile::open(&profiles.join("anthropic"), AnthropicLogin::SERVICE, false)
        .and_then(|profile| AnthropicLogin::new(profile).client())
        .map(Arc::new)
        .map_err(|e| session_code(&e))
}

/// Blocks while Vosk reads its model. `profiles` holds one directory per account, and a loaded
/// account stays locked until Sona ends. Speech and correction therefore share its client.
pub fn load(profiles: &Path) -> Providers {
    let openai = LazyCell::new(|| openai(profiles));
    let anthropic = LazyCell::new(|| anthropic(profiles));

    let name = std::env::var("SONA_PROVIDER").unwrap_or_else(|_| "vosk".into());
    let transcriber = match name.as_str() {
        "vosk" => vosk(),
        "openai" => (*openai)
            .clone()
            .map(|client| Arc::new(OpenAiStt::with_client(client)) as _),
        "anthropic" => (*anthropic)
            .clone()
            .map(|client| Arc::new(AnthropicStt::with_client(client)) as _),
        "mock" => Ok(Arc::new(MockStt::default()) as _),
        _ => {
            eprintln!("SONA_PROVIDER must be vosk, openai, anthropic or mock.");
            Err("provider")
        }
    };

    let correcting = match std::env::var("SONA_CORRECTION").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("off") => None,
        Ok("openai") => Some((*openai).clone().and_then(openai_corrector)),
        Ok("anthropic") => Some((*anthropic).clone().and_then(anthropic_corrector)),
        Ok("mock") => Some(Ok(Correcting {
            // Slow enough to try the buttons.
            corrector: Arc::new(
                ScriptedCorrector::new()
                    .reply("Hallo von Sona.", "Hallo von Sona, korrigiert.")
                    .delay(Duration::from_secs(4)),
            ),
            model: "Testkorrektur".into(),
        })),
        _ => {
            eprintln!("SONA_CORRECTION must be off, openai, anthropic or mock.");
            Some(Err("correction"))
        }
    };
    Providers {
        transcriber,
        correcting,
    }
}

fn openai_corrector(client: Arc<OpenAiClient>) -> Result<Correcting, Code> {
    let model = std::env::var("SONA_CORRECTION_MODEL").unwrap_or_default();
    let corrector = OpenAiCorrector::new(client, model.clone(), String::new()).map_err(|e| {
        eprintln!("Set SONA_CORRECTION_MODEL to a model of your plan: {e}");
        "correction-model"
    })?;
    Ok(Correcting {
        corrector: Arc::new(corrector),
        model,
    })
}

fn anthropic_corrector(client: Arc<AnthropicClient>) -> Result<Correcting, Code> {
    let corrector = AnthropicCorrector::new(client, String::new()).map_err(|e| session_code(&e))?;
    Ok(Correcting {
        corrector: Arc::new(corrector),
        model: "Claude Haiku 4.5".into(),
    })
}

fn vosk() -> Result<Arc<dyn Transcriber>, Code> {
    let model = std::env::var_os("SONA_VOSK_MODEL").ok_or_else(|| {
        eprintln!("Set SONA_VOSK_MODEL to an unpacked Vosk model.");
        "model"
    })?;
    let vosk = ModelSpec::new(model, LANGUAGE)
        .and_then(VoskStt::load)
        .map_err(|e| {
            eprintln!("{e}");
            match e {
                LoadError::LibraryPath | LoadError::Library(_) => "library",
                _ => "model",
            }
        })?;
    Ok(Arc::new(vosk))
}
