//! Shared account state. Reuse one client per account across services.
use crate::{auth::AnthropicAuth, AccessToken, AnthropicCapabilities, AuthStatus, TokenSource};
use sona_core::{Result, ServiceAccess};
use std::sync::Arc;
use tokio::sync::watch;

pub struct AnthropicClient {
    pub(crate) auth: AnthropicAuth,
    stt: Option<watch::Sender<ServiceAccess>>,
    correction: Option<watch::Sender<ServiceAccess>>,
    #[cfg(feature = "correction")]
    http: std::sync::OnceLock<reqwest::Client>,
}

#[cfg(feature = "correction")]
pub(crate) const CORRECTION_API_VERSION: &str = "2023-06-01";

impl AnthropicClient {
    /// Sona correction HTTP profile. Kept separate from STT.
    /// The OAuth credential must be authorized for the requested service.
    #[cfg(feature = "correction")]
    pub(crate) fn correction_headers(
        authorization: reqwest::header::HeaderValue,
    ) -> reqwest::header::HeaderMap {
        use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};

        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, authorization);
        headers.insert(
            "anthropic-version",
            HeaderValue::from_static(CORRECTION_API_VERSION),
        );
        headers.insert(
            "anthropic-beta",
            HeaderValue::from_static("oauth-2025-04-20"),
        );

        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("accept", HeaderValue::from_static("application/json"));
        headers
    }

    fn from_auth(auth: AnthropicAuth) -> Self {
        Self {
            auth,
            stt: cfg!(feature = "stt").then(|| watch::channel(ServiceAccess::Unknown).0),
            correction: cfg!(feature = "correction")
                .then(|| watch::channel(ServiceAccess::Unknown).0),
            #[cfg(feature = "correction")]
            http: Default::default(),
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

    /// Later corrections reuse an open connection.
    #[cfg(feature = "correction")]
    pub(crate) fn http(&self) -> Result<reqwest::Client> {
        if let Some(http) = self.http.get() {
            return Ok(http.clone());
        }
        let http = crate::correction::http_client()?;
        Ok(self.http.get_or_init(|| http).clone())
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

    /// Renew a missing or expired token in the background, before the user starts to speak.
    /// Needs a Tokio runtime context.
    pub fn warm_up(&self) {
        self.auth.warm_up()
    }

    pub async fn prepare(&self) -> Result<()> {
        self.auth.prepare().await
    }
}
