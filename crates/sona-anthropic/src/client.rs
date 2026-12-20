//! Shared account state. Reuse one client per account across services.
use crate::{auth::AnthropicAuth, AccessToken, AnthropicCapabilities, AuthStatus, TokenSource};
use sona_core::{Result, ServiceAccess};
use std::sync::Arc;
use tokio::sync::watch;

pub struct AnthropicClient {
    pub(crate) auth: AnthropicAuth,
    stt: Option<watch::Sender<ServiceAccess>>,
    correction: Option<watch::Sender<ServiceAccess>>,
}

impl AnthropicClient {
    fn from_auth(auth: AnthropicAuth) -> Self {
        Self {
            auth,
            stt: cfg!(feature = "stt").then(|| watch::channel(ServiceAccess::Unknown).0),
            correction: cfg!(feature = "correction")
                .then(|| watch::channel(ServiceAccess::Unknown).0),
        }
    }

    pub fn capabilities(&self) -> AnthropicCapabilities {
        let signed_out = *self.auth_status().borrow() == AuthStatus::SignInRequired;
        let access = |state: &watch::Sender<ServiceAccess>| {
            if signed_out {
                ServiceAccess::Unauthorized
            } else {
                *state.borrow()
            }
        };
        AnthropicCapabilities {
            stt: self.stt.as_ref().map(access),
            correction: self.correction.as_ref().map(access),
        }
    }

    #[cfg(feature = "correction")]
    pub(crate) fn record_correction(&self, access: ServiceAccess) {
        if let Some(state) = &self.correction {
            state.send_replace(access);
        }
    }

    #[cfg(feature = "stt")]
    pub(crate) fn record_stt(&self, access: ServiceAccess) {
        if let Some(state) = &self.stt {
            state.send_replace(access);
        }
    }

    pub fn new(value: &str) -> Result<Self> {
        Ok(Self::with_token(AccessToken::new(value, None)?))
    }

    pub fn with_token(token: AccessToken) -> Self {
        Self::from_auth(AnthropicAuth::with_token(token))
    }

    pub fn with_source(source: Arc<dyn TokenSource>) -> Self {
        Self::from_auth(AnthropicAuth::with_source(source))
    }

    /// Mobile hosts only refresh on demand.
    pub fn with_on_demand_source(source: Arc<dyn TokenSource>) -> Self {
        Self::from_auth(AnthropicAuth::with_on_demand_source(source))
    }

    pub fn auth_status(&self) -> watch::Receiver<AuthStatus> {
        self.auth.auth_status()
    }

    pub async fn prepare(&self) -> Result<()> {
        self.auth.prepare().await
    }
}
