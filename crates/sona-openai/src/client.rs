//! Shared account state. Reuse one client per account across services.
use crate::{
    auth::{AuthStatus, OpenAiAuth},
    AccessToken, OpenAiCapabilities, TokenSource,
};
use sona_core::{Error, Result, ServiceAccess};
use std::sync::Arc;
use tokio::sync::watch;

pub struct OpenAiClient {
    pub(crate) auth: OpenAiAuth,
    correction: Option<watch::Sender<ServiceAccess>>,
    stt: Option<watch::Sender<ServiceAccess>>,
    #[cfg(feature = "correction")]
    /// `session-id` for model requests. ChatGPT routes its prompt cache on it.
    pub(crate) session: String,
    #[cfg(feature = "correction")]
    /// Last model list of this account, for the per-model request settings.
    models: std::sync::Mutex<Option<Vec<crate::OpenAiModel>>>,
    #[cfg(feature = "correction")]
    /// HTTP client with the connection pool of this account.
    http: std::sync::OnceLock<reqwest::Client>,
}

impl OpenAiClient {
    fn from_auth(auth: OpenAiAuth) -> Self {
        Self {
            auth,
            #[cfg(feature = "correction")]
            session: crate::correction::new_request_id().unwrap_or_default(),
            #[cfg(feature = "correction")]
            models: Default::default(),
            #[cfg(feature = "correction")]
            http: Default::default(),
            correction: cfg!(feature = "correction")
                .then(|| watch::channel(ServiceAccess::Unknown).0),
            stt: cfg!(feature = "stt").then(|| watch::channel(ServiceAccess::Unknown).0),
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

    /// Renews a missing or expired token before it is needed. Sends no text.
    /// Without effect once the user has to sign in again.
    pub async fn prepare(&self) -> Result<()> {
        if *self.auth_status().borrow() == AuthStatus::SignInRequired {
            return Err(Error::Unauthorized);
        }
        self.auth.acquire(None).await.map(drop)
    }

    pub fn auth_status(&self) -> watch::Receiver<AuthStatus> {
        self.auth.status()
    }

    pub fn capabilities(&self) -> OpenAiCapabilities {
        let signed_out = *self.auth_status().borrow() == AuthStatus::SignInRequired;
        let access = |state: &watch::Sender<ServiceAccess>| {
            if signed_out {
                ServiceAccess::Unauthorized
            } else {
                *state.borrow()
            }
        };
        OpenAiCapabilities {
            stt: self.stt.as_ref().map(access),
            correction: self.correction.as_ref().map(access),
        }
    }

    /// Shared by correction and model list. Later requests reuse an open connection
    /// instead of a new TCP and TLS handshake.
    #[cfg(feature = "correction")]
    pub(crate) fn http(&self) -> Result<reqwest::Client> {
        if let Some(http) = self.http.get() {
            return Ok(http.clone());
        }
        let http = crate::correction::http_client()?;
        Ok(self.http.get_or_init(|| http).clone())
    }

    #[cfg(feature = "correction")]
    pub(crate) fn remember_models(&self, models: &[crate::OpenAiModel]) {
        if let Ok(mut cached) = self.models.lock() {
            *cached = Some(models.to_vec());
        }
    }

    #[cfg(feature = "correction")]
    pub(crate) fn listed(&self) -> bool {
        self.models.lock().is_ok_and(|m| m.is_some())
    }

    #[cfg(feature = "correction")]
    pub(crate) fn listed_model(&self, slug: &str) -> Option<crate::OpenAiModel> {
        let cached = self.models.lock().ok()?;
        cached.as_ref()?.iter().find(|m| m.slug == slug).cloned()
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
}
