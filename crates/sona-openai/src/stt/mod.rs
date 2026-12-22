//! Experimental live transcription over the Realtime API with the ChatGPT sign-in.
//! OpenAI does not document this access for apps. It can disappear at any time.
//! Never falls back to an API key or another model.
mod audio;
mod events;
mod transport;

use crate::OpenAiClient;
use sona_core::{async_trait, Result, Stream, Transcriber};
use std::{
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};

pub struct OpenAiStt {
    client: Arc<OpenAiClient>,
    report: Mutex<OpenAiSttReport>,
}

/// Timings and failure code of the last dictation. Never audio, text or credentials.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenAiSttReport {
    /// Start until the server accepted the session.
    pub ready: Option<Duration>,
    /// Session ready until the first text.
    pub first_text: Option<Duration>,
    /// Text events received before the end of the recording.
    pub live_texts: u32,
    /// End of the recording until the final text.
    pub finish: Option<Duration>,
    pub failure: Option<String>,
}

impl fmt::Display for OpenAiSttReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = |d: Option<Duration>| d.map_or("-".into(), |d| format!("{} ms", d.as_millis()));
        write!(
            f,
            "ready={} · first text={} · live texts={} · finish={} · failure={}",
            ms(self.ready),
            ms(self.first_text),
            self.live_texts,
            ms(self.finish),
            self.failure.as_deref().unwrap_or("-")
        )
    }
}

impl OpenAiStt {
    pub fn with_client(client: Arc<OpenAiClient>) -> Self {
        Self {
            client,
            report: Default::default(),
        }
    }

    /// ISO 639-1 code of a locale tag, English without one. Never sends region or extensions.
    pub fn dictation_language(tag: &str) -> String {
        let base = tag.split(['-', '_']).next().unwrap_or_default();
        let base = base.to_ascii_lowercase();
        match base.as_str() {
            "in" => "id".into(),
            "iw" => "he".into(),
            "nb" | "nn" => "no".into(),
            code if code.len() == 2 && code.bytes().all(|b| b.is_ascii_lowercase()) => base,
            _ => "en".into(),
        }
    }

    pub fn report(&self) -> OpenAiSttReport {
        self.report.lock().map(|r| r.clone()).unwrap_or_default()
    }

    fn note(&self, change: impl FnOnce(&mut OpenAiSttReport)) {
        if let Ok(mut report) = self.report.lock() {
            change(&mut report);
        }
    }
}

#[async_trait]
impl Transcriber for OpenAiStt {
    fn id(&self) -> &'static str {
        "openai-stt"
    }

    async fn run(&self, io: &mut Stream) -> Result<()> {
        self.note(|r| *r = OpenAiSttReport::default());
        self.stream(io).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_becomes_a_plain_language_code() {
        let cases = [
            ("de-DE", "de"),
            ("pt_BR", "pt"),
            ("nb-NO", "no"),
            ("iw", "he"),
            ("gsw-CH", "en"),
            ("", "en"),
        ];
        for (tag, code) in cases {
            assert_eq!(OpenAiStt::dictation_language(tag), code);
        }
    }
}
