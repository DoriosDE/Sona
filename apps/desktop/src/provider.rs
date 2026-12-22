//! Creates the speech provider once at startup. The choice comes from the environment until the
//! settings exist. A failure never switches to another provider.
use crate::{session_code, Code};
use sona_anthropic::{AnthropicLogin, AnthropicStt};
use sona_core::Transcriber;
use sona_credentials::Profile;
use sona_mock::MockStt;
use sona_openai::{OpenAiLogin, OpenAiStt};
use sona_vosk::{LoadError, ModelSpec, VoskStt};
use std::{path::Path, sync::Arc};

pub const LANGUAGE: &str = "de";

/// Blocks while Vosk reads its model. `profiles` holds one directory per account, and a loaded
/// account stays locked until Sona ends.
pub fn load(profiles: &Path) -> Result<Arc<dyn Transcriber>, Code> {
    let name = std::env::var("SONA_PROVIDER").unwrap_or_else(|_| "vosk".into());
    match name.as_str() {
        "vosk" => vosk(),
        "openai" => {
            let client = Profile::open(&profiles.join("openai"), OpenAiLogin::SERVICE, false)
                .and_then(|profile| OpenAiLogin::new(profile).client())
                .map_err(|e| session_code(&e))?;
            Ok(Arc::new(OpenAiStt::with_client(Arc::new(client))))
        }
        "anthropic" => {
            let client = Profile::open(&profiles.join("anthropic"), AnthropicLogin::SERVICE, false)
                .and_then(|profile| AnthropicLogin::new(profile).client())
                .map_err(|e| session_code(&e))?;
            Ok(Arc::new(AnthropicStt::with_client(Arc::new(client))))
        }
        "mock" => Ok(Arc::new(MockStt::default())),
        _ => {
            eprintln!("SONA_PROVIDER must be vosk, openai, anthropic or mock.");
            Err("provider")
        }
    }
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
