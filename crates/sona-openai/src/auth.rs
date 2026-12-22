//! Access-token cache for one account. Refreshes run one at a time because
//! OpenAI rotates the refresh token on every successful refresh.
use reqwest::header::HeaderValue;
use sona_core::{async_trait, Error, Result};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{
    sync::{watch, Mutex},
    time::timeout,
};

/// Renew this long before the access token expires.
const MARGIN: Duration = Duration::from_secs(60);
const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);

/// Only a state signal is exposed to the UI. Never includes the credential.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthStatus {
    Idle,
    Ready,
    Retrying,
    SignInRequired,
}

/// Never serialized or logged.
pub struct AccessToken {
    pub(crate) header: HeaderValue,
    expires_at: Option<SystemTime>,
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessToken")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl AccessToken {
    pub fn new(value: &str, expires_at: Option<SystemTime>) -> Result<Self> {
        if value.is_empty() || !value.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(Error::Unauthorized);
        }
        let mut header =
            HeaderValue::from_str(&format!("Bearer {value}")).map_err(|_| Error::Unauthorized)?;
        header.set_sensitive(true);
        Ok(Self { header, expires_at })
    }

    pub fn expires_at(&self) -> Option<SystemTime> {
        self.expires_at
    }

    pub(crate) fn usable(&self) -> bool {
        self.expires_at
            .is_none_or(|t| t > SystemTime::now() + MARGIN)
    }
}

/// Supplies a fresh access token. Return Unauthorized when the user must sign in again.
/// A call can be abandoned after eight seconds and must be safe to cancel.
#[async_trait]
pub trait TokenSource: Send + Sync + 'static {
    /// Tokens of a ChatGPT sign-in: requests go to the Codex backend.
    fn chatgpt(&self) -> bool {
        false
    }

    /// The ChatGPT account id for `chatgpt-account-id`. May change after a refresh.
    fn account_id(&self) -> Option<String> {
        None
    }

    async fn fresh(&self) -> Result<AccessToken>;
}

pub(crate) type Token = Arc<AccessToken>;

pub(crate) struct OpenAiAuth {
    source: Option<Arc<dyn TokenSource>>,
    cached: Mutex<Option<Token>>,
    status: watch::Sender<AuthStatus>,
}

impl OpenAiAuth {
    #[cfg(feature = "correction")]
    pub(crate) fn chatgpt(&self) -> bool {
        self.source.as_ref().is_some_and(|s| s.chatgpt())
    }

    pub(crate) fn account_id(&self) -> Option<String> {
        self.source.as_ref()?.account_id()
    }

    pub(crate) fn fixed(token: AccessToken) -> Self {
        Self {
            source: None,
            cached: Mutex::new(Some(Arc::new(token))),
            status: watch::channel(AuthStatus::Ready).0,
        }
    }

    pub(crate) fn renewable(source: Arc<dyn TokenSource>) -> Self {
        Self {
            source: Some(source),
            cached: Mutex::new(None),
            status: watch::channel(AuthStatus::Idle).0,
        }
    }

    pub(crate) fn status(&self) -> watch::Receiver<AuthStatus> {
        self.status.subscribe()
    }

    pub(crate) fn can_renew(&self) -> bool {
        self.source.is_some()
    }

    /// Returns a usable token. `rejected` is a token the server just refused with 401.
    pub(crate) async fn acquire(&self, rejected: Option<&Token>) -> Result<Token> {
        let mut cached = self.cached.lock().await;
        if let Some(t) = cached.as_ref() {
            let refused = rejected.is_some_and(|r| Arc::ptr_eq(r, t));
            if !refused && t.usable() {
                return Ok(t.clone());
            }
        }
        let Some(source) = &self.source else {
            self.status.send_replace(AuthStatus::SignInRequired);
            return Err(Error::Unauthorized);
        };
        *cached = None;
        let result = match timeout(SOURCE_TIMEOUT, source.fresh()).await {
            Ok(result) => result,
            Err(_) => Err(Error::Timeout),
        };
        match result {
            Ok(token) => {
                let token = Arc::new(token);
                *cached = Some(token.clone());
                self.status.send_replace(AuthStatus::Ready);
                Ok(token)
            }
            Err(Error::Unauthorized) => {
                self.status.send_replace(AuthStatus::SignInRequired);
                Err(Error::Unauthorized)
            }
            Err(e) => {
                self.status.send_replace(AuthStatus::Retrying);
                Err(e)
            }
        }
    }

    /// The server refused a freshly renewed token as well.
    pub(crate) async fn denied(&self) {
        *self.cached.lock().await = None;
        self.status.send_replace(AuthStatus::SignInRequired);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting(AtomicUsize, Option<Error>);
    #[async_trait]
    impl TokenSource for Counting {
        async fn fresh(&self) -> Result<AccessToken> {
            let n = self.0.fetch_add(1, Ordering::SeqCst);
            if let Some(e) = &self.1 {
                return Err(e.clone());
            }
            AccessToken::new(
                &format!("t{n}"),
                Some(SystemTime::now() + Duration::from_secs(3600)),
            )
        }
    }

    #[tokio::test]
    async fn caches_until_rejected_and_then_renews_once() {
        let source = Arc::new(Counting(AtomicUsize::new(0), None));
        let auth = OpenAiAuth::renewable(source.clone());
        let first = auth.acquire(None).await.unwrap();
        let again = auth.acquire(None).await.unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        let renewed = auth.acquire(Some(&first)).await.unwrap();
        assert!(!Arc::ptr_eq(&first, &renewed));
        // A second caller holding the old token gets the renewed one without another refresh.
        let shared = auth.acquire(Some(&first)).await.unwrap();
        assert!(Arc::ptr_eq(&renewed, &shared));
        assert_eq!(source.0.load(Ordering::SeqCst), 2);
        assert_eq!(*auth.status().borrow(), AuthStatus::Ready);
    }

    #[tokio::test]
    async fn prepare_saves_the_renewal_and_stops_after_a_lost_sign_in() {
        let source = Arc::new(Counting(AtomicUsize::new(0), None));
        let client = crate::OpenAiClient::with_source(source.clone());
        client.prepare().await.unwrap();
        client.auth.acquire(None).await.unwrap();
        assert_eq!(source.0.load(Ordering::SeqCst), 1);

        // Offline: the next real use tries again at once.
        let offline = Arc::new(Counting(AtomicUsize::new(0), Some(Error::Transport)));
        let client = crate::OpenAiClient::with_source(offline.clone());
        assert_eq!(client.prepare().await, Err(Error::Transport));
        assert!(client.auth.acquire(None).await.is_err());
        assert_eq!(offline.0.load(Ordering::SeqCst), 2);

        let gone = Arc::new(Counting(AtomicUsize::new(0), Some(Error::Unauthorized)));
        let client = crate::OpenAiClient::with_source(gone.clone());
        for _ in 0..2 {
            assert_eq!(client.prepare().await, Err(Error::Unauthorized));
        }
        assert_eq!(gone.0.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn expired_tokens_are_renewed_and_sign_in_is_reported() {
        let auth = OpenAiAuth::fixed(
            AccessToken::new("old", Some(SystemTime::now() + Duration::from_secs(5))).unwrap(),
        );
        assert_eq!(auth.acquire(None).await.unwrap_err(), Error::Unauthorized);
        assert_eq!(*auth.status().borrow(), AuthStatus::SignInRequired);

        let gone = OpenAiAuth::renewable(Arc::new(Counting(
            AtomicUsize::new(0),
            Some(Error::Unauthorized),
        )));
        assert_eq!(gone.acquire(None).await.unwrap_err(), Error::Unauthorized);
        assert_eq!(*gone.status().borrow(), AuthStatus::SignInRequired);

        let offline = OpenAiAuth::renewable(Arc::new(Counting(
            AtomicUsize::new(0),
            Some(Error::Transport),
        )));
        assert_eq!(offline.acquire(None).await.unwrap_err(), Error::Transport);
        assert_eq!(*offline.status().borrow(), AuthStatus::Retrying);
    }
}
