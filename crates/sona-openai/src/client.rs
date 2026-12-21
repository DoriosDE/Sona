//! Shared account state. Reuse one client per account across services.
use crate::{
    auth::{AuthStatus, OpenAiAuth},
    AccessToken, OpenAiCapabilities, TokenSource,
};
use sona_core::{Result, ServiceAccess};
use std::sync::Arc;
use tokio::sync::watch;

pub struct OpenAiClient {
    pub(crate) auth: OpenAiAuth,
    correction: Option<watch::Sender<ServiceAccess>>,
    #[cfg(feature = "correction")]
    /// `session-id` for model requests. ChatGPT routes its prompt cache on it.
    pub(crate) session: String,
}

impl OpenAiClient {
    fn from_auth(auth: OpenAiAuth) -> Self {
        Self {
            auth,
            #[cfg(feature = "correction")]
            session: crate::correction::new_request_id().unwrap_or_default(),
            correction: cfg!(feature = "correction")
                .then(|| watch::channel(ServiceAccess::Unknown).0),
        }
    }

    /// A fixed access token without renewal, for tests and the CLI.
    pub fn new(value: &str) -> Result<Self> {
        Ok(Self::with_token(AccessToken::new(value, None)?))
    }

    pub fn with_token(token: AccessToken) -> Self {
        Self::from_auth(OpenAiAuth::fixed(token))
    }

    /// Renews on demand, one refresh at a time.
    pub fn with_source(source: Arc<dyn TokenSource>) -> Self {
        Self::from_auth(OpenAiAuth::renewable(source))
    }

    pub fn auth_status(&self) -> watch::Receiver<AuthStatus> {
        self.auth.status()
    }

    pub fn capabilities(&self) -> OpenAiCapabilities {
        let signed_out = *self.auth_status().borrow() == AuthStatus::SignInRequired;
        OpenAiCapabilities {
            correction: self.correction.as_ref().map(|state| {
                if signed_out {
                    ServiceAccess::Unauthorized
                } else {
                    *state.borrow()
                }
            }),
        }
    }

    #[cfg(feature = "correction")]
    pub(crate) fn record_correction(&self, access: ServiceAccess) {
        if let Some(state) = &self.correction {
            state.send_replace(access);
        }
    }
}
