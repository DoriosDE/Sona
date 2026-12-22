//! Live recognition and session lifecycle.
mod audio;
mod events;
mod transport;

use crate::{AccessToken, AnthropicClient, AnthropicDiagnostics, AuthStatus, TokenSource};
use sona_core::{async_trait, Result, Stream, Transcriber};
use std::sync::Arc;

const LANGS: [&str; 20] = [
    "cs", "da", "de", "el", "en", "es", "fr", "hi", "id", "it", "ja", "ko", "nl", "no", "pl", "pt",
    "ru", "sv", "tr", "uk",
];

pub struct AnthropicStt {
    client: Arc<AnthropicClient>,
}
impl AnthropicStt {
    pub fn with_client(client: Arc<AnthropicClient>) -> Self {
        Self { client }
    }

    pub fn new(value: &str) -> Result<Self> {
        Ok(Self::with_client(AnthropicClient::new(value)?.into()))
    }

    pub fn with_token(token: AccessToken) -> Self {
        Self::with_client(AnthropicClient::with_token(token).into())
    }

    pub fn with_source(source: Arc<dyn TokenSource>) -> Self {
        Self::with_client(AnthropicClient::with_source(source).into())
    }

    pub fn with_on_demand_source(source: Arc<dyn TokenSource>) -> Self {
        Self::with_client(AnthropicClient::with_on_demand_source(source).into())
    }

    pub fn auth_status(&self) -> tokio::sync::watch::Receiver<AuthStatus> {
        self.client.auth_status()
    }

    pub async fn prepare(&self) -> Result<()> {
        self.client.prepare().await
    }

    /// Resolve the primary system locale for dictation. Never send region or extensions.
    pub fn dictation_language(tag: &str) -> &'static str {
        let base = tag
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let code = match base.as_str() {
            "in" => "id",
            "nb" | "nn" => "no",
            code => code,
        };
        LANGS
            .iter()
            .copied()
            .find(|&lang| lang == code)
            .unwrap_or("en")
    }
}
#[async_trait]
impl Transcriber for AnthropicStt {
    fn id(&self) -> &'static str {
        "anthropic-voice"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        self.stream(io, None).await
    }
}

struct Observed(Arc<AnthropicStt>, Arc<AnthropicDiagnostics>);
#[async_trait]
impl Transcriber for Observed {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        self.0.stream(io, Some(&self.1)).await
    }
}
impl AnthropicStt {
    pub fn observed(self: Arc<Self>, trace: Arc<AnthropicDiagnostics>) -> Arc<dyn Transcriber> {
        Arc::new(Observed(self, trace))
    }
}
