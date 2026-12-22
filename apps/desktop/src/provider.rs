//! Creates the speech provider once at startup. The choice comes from the environment until the
//! settings exist. A failure never switches to another provider.
use crate::Code;
use sona_core::Provider;
use sona_mock::Mock;
use sona_vosk::{LoadError, ModelSpec, Vosk};
use std::sync::Arc;

pub const LANGUAGE: &str = "de";

/// Blocks while Vosk reads its model.
pub fn load() -> Result<Arc<dyn Provider>, Code> {
    let name = std::env::var("SONA_PROVIDER").unwrap_or_else(|_| "vosk".into());
    match name.as_str() {
        "vosk" => vosk(),
        "mock" => Ok(Arc::new(Mock::default())),
        _ => {
            eprintln!("SONA_PROVIDER must be vosk or mock.");
            Err("provider")
        }
    }
}

fn vosk() -> Result<Arc<dyn Provider>, Code> {
    let model = std::env::var_os("SONA_VOSK_MODEL").ok_or_else(|| {
        eprintln!("Set SONA_VOSK_MODEL to an unpacked Vosk model.");
        "model"
    })?;
    let vosk = ModelSpec::new(model, LANGUAGE)
        .and_then(Vosk::load)
        .map_err(|e| {
            eprintln!("{e}");
            match e {
                LoadError::LibraryPath | LoadError::Library(_) => "library",
                _ => "model",
            }
        })?;
    Ok(Arc::new(vosk))
}
