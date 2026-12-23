//! Creates the speech provider and the optional corrector for the choice. A failure never switches
//! to another provider.
use crate::accounts::Accounts;
use crate::platform;
use crate::settings::{self, Model, Settings, Speech};
use crate::{session_code, Code};
use sona_anthropic::{AnthropicClient, AnthropicCorrector, AnthropicStt};
use sona_core::{Corrector, Transcriber};
use sona_mock::{MockStt, ScriptedCorrector};
use sona_openai::{OpenAiClient, OpenAiCorrector, OpenAiStt};
use sona_texts::Texts;
use sona_vosk::{LoadError, ModelSpec, VoskStt};
use std::{sync::Arc, time::Duration};

/// Language of the Vosk model.
const VOSK_LANGUAGE: &str = "de";

pub struct Correcting {
    pub corrector: Arc<dyn Corrector>,
    /// Shown in the overlay.
    pub model: String,
}

pub struct Providers {
    pub transcriber: Result<Arc<dyn Transcriber>, Code>,
    /// None if switched off. After an error Sona inserts the original and names the reason.
    pub correcting: Option<Result<Correcting, Code>>,
    /// Two-letter code of the spoken language.
    pub language: String,
    speech: Option<Speech>,
}

impl Providers {
    /// The loaded Vosk model, if it is the one in use.
    pub fn vosk(&self) -> Option<Arc<dyn Transcriber>> {
        let local = self.speech == Some(Speech::Vosk);
        self.transcriber.clone().ok().filter(|_| local)
    }

    pub fn failed(code: Code) -> Self {
        Self {
            transcriber: Err(code),
            correcting: None,
            language: VOSK_LANGUAGE.into(),
            speech: None,
        }
    }
}

/// Language of the window. The supplied instructions follow it.
pub fn window_language() -> &'static str {
    Texts::new(platform::languages()).language
}

/// The cloud services get the system language, as on Android. Vosk only knows that of its model.
fn dictation_language(speech: Speech, system: &str) -> String {
    match speech {
        Speech::OpenAi => OpenAiStt::dictation_language(system),
        Speech::Anthropic => AnthropicStt::dictation_language(system).into(),
        Speech::Vosk | Speech::Mock => VOSK_LANGUAGE.into(),
    }
}

/// `loaded` is a Vosk model that is already in memory.
pub async fn load(
    settings: &Settings,
    accounts: &Accounts,
    loaded: Option<Arc<dyn Transcriber>>,
) -> Providers {
    let transcriber: Result<Arc<dyn Transcriber>, Code> = match settings.speech {
        Speech::Vosk => match loaded {
            Some(vosk) => Ok(vosk),
            None => tauri::async_runtime::spawn_blocking(vosk)
                .await
                .unwrap_or(Err("failed")),
        },
        Speech::OpenAi => match accounts.openai().await {
            Ok(client) => Ok(Arc::new(OpenAiStt::with_client(client))),
            Err(e) => Err(session_code(&e)),
        },
        Speech::Anthropic => match accounts.anthropic().await {
            Ok(client) => Ok(Arc::new(AnthropicStt::with_client(client))),
            Err(e) => Err(session_code(&e)),
        },
        Speech::Mock => Ok(Arc::new(MockStt::default())),
    };
    let correcting = if settings.correct {
        Some(correcting(settings, accounts).await)
    } else {
        None
    };
    let system = platform::languages();
    let system = system.first().map_or("", String::as_str);
    Providers {
        transcriber,
        correcting,
        language: dictation_language(settings.speech, system),
        speech: Some(settings.speech),
    }
}

async fn correcting(settings: &Settings, accounts: &Accounts) -> Result<Correcting, Code> {
    let instruction = settings.instruction(window_language()).to_owned();
    match settings.corrector {
        settings::Corrector::OpenAi => {
            let client = accounts.openai().await.map_err(|e| session_code(&e))?;
            let model = settings.openai_model.clone().unwrap_or_default();
            openai_corrector(client, model, instruction)
        }
        settings::Corrector::Anthropic => {
            let client = accounts.anthropic().await.map_err(|e| session_code(&e))?;
            anthropic_corrector(client, instruction)
        }
        settings::Corrector::Mock => Ok(Correcting {
            // Slow enough to try the buttons.
            corrector: Arc::new(
                ScriptedCorrector::new()
                    .reply("Hallo von Sona.", "Hallo von Sona, korrigiert.")
                    .delay(Duration::from_secs(4)),
            ),
            model: "Testkorrektur".into(),
        }),
    }
}

fn openai_corrector(
    client: Arc<OpenAiClient>,
    model: Model,
    instruction: String,
) -> Result<Correcting, Code> {
    let corrector = OpenAiCorrector::new(client, model.slug, instruction)
        .map_err(|e| {
            eprintln!("OpenAI correction: {e}");
            "correction-model"
        })?
        .with_settings(&model.settings);
    Ok(Correcting {
        corrector: Arc::new(corrector),
        model: model.name,
    })
}

fn anthropic_corrector(
    client: Arc<AnthropicClient>,
    instruction: String,
) -> Result<Correcting, Code> {
    let corrector = AnthropicCorrector::new(client, instruction).map_err(|e| session_code(&e))?;
    Ok(Correcting {
        corrector: Arc::new(corrector),
        model: "Claude Haiku 4.5".into(),
    })
}

/// Blocks while Vosk reads its model.
fn vosk() -> Result<Arc<dyn Transcriber>, Code> {
    let model = std::env::var_os("SONA_VOSK_MODEL").ok_or_else(|| {
        eprintln!("Set SONA_VOSK_MODEL to an unpacked Vosk model.");
        "model"
    })?;
    let vosk = ModelSpec::new(model, VOSK_LANGUAGE)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cloud_follows_the_system_language() {
        for (speech, system, language) in [
            (Speech::OpenAi, "fr-CA", "fr"),
            (Speech::Anthropic, "fr-CA", "fr"),
            (Speech::OpenAi, "de-DE", "de"),
            (Speech::Anthropic, "de-DE", "de"),
            (Speech::OpenAi, "", "en"),
            (Speech::Anthropic, "", "en"),
            (Speech::Vosk, "fr-CA", "de"),
            (Speech::Mock, "fr-CA", "de"),
        ] {
            assert_eq!(dictation_language(speech, system), language);
        }
    }
}
