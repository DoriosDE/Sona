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
use sona_vosk::{LoadError, Model as VoskModel, ModelSpec, Models, VoskStt};
use std::{sync::Arc, time::Duration};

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
    /// Name of the Vosk model that listens.
    vosk: Option<String>,
}

impl Providers {
    /// The Vosk model with this name, if it is already in memory.
    pub fn vosk(&self, name: Option<&str>) -> Option<Arc<dyn Transcriber>> {
        let same = self.vosk.is_some() && self.vosk.as_deref() == name;
        self.transcriber.clone().ok().filter(|_| same)
    }

    pub fn failed(code: Code) -> Self {
        Self {
            transcriber: Err(code),
            correcting: None,
            language: String::new(),
            vosk: None,
        }
    }
}

/// Language of the window. The supplied instructions follow it.
pub fn window_language() -> &'static str {
    Texts::new(platform::languages()).language
}

/// The cloud services get the system language, as on Android. Vosk only knows that of its model.
fn dictation_language(speech: Speech, system: &str, model: Option<&VoskModel>) -> String {
    match speech {
        Speech::OpenAi => OpenAiStt::dictation_language(system),
        Speech::Anthropic => AnthropicStt::dictation_language(system).into(),
        Speech::Vosk => model.map_or("", VoskModel::code).into(),
        Speech::Mock => "de".into(),
    }
}

/// `loaded` is a Vosk model that is already in memory.
pub async fn load(
    settings: &Settings,
    accounts: &Accounts,
    models: &Models,
    loaded: Option<Arc<dyn Transcriber>>,
) -> Providers {
    let model = settings.vosk_model.as_deref().and_then(VoskModel::find);
    let transcriber: Result<Arc<dyn Transcriber>, Code> = match settings.speech {
        Speech::Vosk => match loaded {
            Some(vosk) => Ok(vosk),
            None => match model.map(|model| models.spec(model)) {
                Some(Ok(spec)) => tauri::async_runtime::spawn_blocking(|| vosk(spec))
                    .await
                    .unwrap_or(Err("failed")),
                _ => Err("model"),
            },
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
        language: dictation_language(settings.speech, system, model),
        vosk: settings
            .vosk_model
            .clone()
            .filter(|_| settings.speech == Speech::Vosk),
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
fn vosk(spec: ModelSpec) -> Result<Arc<dyn Transcriber>, Code> {
    let vosk = VoskStt::load(spec).map_err(|e| {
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
            (Speech::Vosk, "fr-CA", "en"),
            (Speech::Mock, "fr-CA", "de"),
        ] {
            let model = VoskModel::find("vosk-model-small-en-us-0.15");
            assert_eq!(dictation_language(speech, system, model), language);
        }
    }

    #[test]
    fn only_the_same_model_is_reused() {
        let providers = Providers {
            transcriber: Ok(Arc::new(MockStt::default())),
            vosk: Some("a".into()),
            ..Providers::failed("loading")
        };
        assert!(providers.vosk(Some("a")).is_some());
        assert!(providers.vosk(Some("b")).is_none());
        assert!(providers.vosk(None).is_none());
        assert!(Providers::failed("model").vosk(None).is_none());
    }
}
