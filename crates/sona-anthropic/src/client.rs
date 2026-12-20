//! Shared account state. Reuse one client per account across services.
use crate::{auth::AnthropicAuth, AccessToken, AuthStatus, TokenSource};
use sona_core::Result;
use std::sync::Arc;
use tokio::sync::watch;

pub struct AnthropicClient {
    pub(crate) auth: AnthropicAuth,
}

impl AnthropicClient {
    pub fn new(value: &str) -> Result<Self> {
        Ok(Self::with_token(AccessToken::new(value, None)?))
    }

    pub fn with_token(token: AccessToken) -> Self {
        Self {
            auth: AnthropicAuth::with_token(token),
        }
    }

    pub fn with_source(source: Arc<dyn TokenSource>) -> Self {
        Self {
            auth: AnthropicAuth::with_source(source),
        }
    }

    /// Mobile hosts only refresh on demand.
    pub fn with_on_demand_source(source: Arc<dyn TokenSource>) -> Self {
        Self {
            auth: AnthropicAuth::with_on_demand_source(source),
        }
    }

    pub fn auth_status(&self) -> watch::Receiver<AuthStatus> {
        self.auth.auth_status()
    }

    pub async fn prepare(&self) -> Result<()> {
        self.auth.prepare().await
    }
}
