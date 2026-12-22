//! One credential owner per provider. No discovery of other applications' secrets.
use reqwest::header::HeaderValue;
use sona_core::{async_trait, Error, Result};
use std::{
    future::Future,
    sync::{Arc, OnceLock},
    time::{Duration, SystemTime},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{timeout, Instant},
};

const MARGIN: Duration = Duration::from_secs(600);
const PERIOD: Duration = Duration::from_secs(7 * 3600);
const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);
const RETRY: Duration = Duration::from_secs(60);

/// Only a state signal is exposed to the UI. Never includes the credential.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthStatus {
    Idle,
    Refreshing,
    Ready,
    Retrying,
    SignInRequired,
}

/// Never serialized or logged. An absent expiry still permits periodic rotation.
pub struct AccessToken {
    pub(super) header: HeaderValue,
    expires_at: Option<SystemTime>,
}

impl AccessToken {
    pub fn expires_at(&self) -> Option<SystemTime> {
        self.expires_at
    }
    pub fn new(value: &str, expires_at: Option<SystemTime>) -> Result<Self> {
        if value.is_empty() || !value.bytes().all(|c| c.is_ascii_graphic()) {
            return Err(Error::Unauthorized);
        }
        let mut header =
            HeaderValue::from_str(&format!("Bearer {value}")).map_err(|_| Error::Unauthorized)?;
        header.set_sensitive(true);
        Ok(Self { header, expires_at })
    }
    fn lifetime(&self) -> Option<Duration> {
        self.expires_at
            .map(|t| t.duration_since(SystemTime::now()).unwrap_or_default())
    }
    fn valid(&self) -> bool {
        self.lifetime() != Some(Duration::ZERO)
    }
}

/// The authorized host handles sign-in and refresh-token rotation. Return
/// Unauthorized if interactive sign-in is required, Transport for a temporary outage.
/// A call can be cancelled after eight seconds and must be safe to abandon.
#[async_trait]
pub trait TokenSource: Send + Sync + 'static {
    async fn fresh(&self) -> Result<AccessToken>;
}

/// A host can supply an asynchronous credential broker directly.
#[async_trait]
impl<F, Fut> TokenSource for F
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<AccessToken>> + Send,
{
    async fn fresh(&self) -> Result<AccessToken> {
        self().await
    }
}

type Token = Arc<AccessToken>;
enum Command {
    Acquire(Option<Token>, oneshot::Sender<Result<Token>>),
    WarmUp,
    #[cfg(any(feature = "stt", feature = "correction"))]
    Denied(Token, oneshot::Sender<()>),
}

pub(super) struct AnthropicAuth {
    background: bool,
    fixed: Option<Token>,
    source: Option<Arc<dyn TokenSource>>,
    commands: OnceLock<mpsc::Sender<Command>>,
    status: watch::Sender<AuthStatus>,
}

impl AnthropicAuth {
    fn channel(&self) -> &mpsc::Sender<Command> {
        self.commands.get_or_init(|| {
            let (tx, rx) = mpsc::channel(32);
            let source = self
                .source
                .clone()
                .expect("only renewable tokens use a worker");
            tokio::spawn(Manager::new(source, self.status.clone()).run(rx, self.background));
            tx
        })
    }

    pub(crate) async fn acquire(&self, rejected: Option<Token>) -> Result<Token> {
        if let Some(t) = &self.fixed {
            if !t.valid() || *self.status.borrow() == AuthStatus::SignInRequired {
                self.status.send_replace(AuthStatus::SignInRequired);
                return Err(Error::Unauthorized);
            }
            return Ok(t.clone());
        }
        let (reply, rx) = oneshot::channel();
        self.channel()
            .send(Command::Acquire(rejected, reply))
            .await
            .map_err(|_| Error::Worker)?;
        rx.await.map_err(|_| Error::Worker)?
    }

    #[cfg(any(feature = "stt", feature = "correction"))]
    pub(crate) fn renewable(&self) -> bool {
        self.source.is_some()
    }

    #[cfg(any(feature = "stt", feature = "correction"))]
    pub(crate) async fn denied(&self, t: Token) {
        if self.fixed.is_some() {
            self.status.send_replace(AuthStatus::SignInRequired);
        } else {
            let (tx, rx) = oneshot::channel();
            if self.channel().send(Command::Denied(t, tx)).await.is_ok() {
                let _ = rx.await;
            }
        }
    }
}

// One task serializes scheduled renewal, wake-up checks and concurrent 401s.
// It owns no sender for its command queue, so dropping the provider ends it.
struct Manager {
    source: Arc<dyn TokenSource>,
    status: watch::Sender<AuthStatus>,
    token: Option<Token>,
    due: Instant,
    wall_due: SystemTime,
    retry: Option<(Instant, Error)>,
    blocked: bool,
    last_rejected: Option<Token>,
}

impl Manager {
    fn new(source: Arc<dyn TokenSource>, status: watch::Sender<AuthStatus>) -> Self {
        Self {
            source,
            status,
            token: None,
            due: Instant::now(),
            wall_due: SystemTime::now(),
            retry: None,
            blocked: false,
            last_rejected: None,
        }
    }

    fn set_status(&self, status: AuthStatus) {
        self.status.send_replace(status);
    }
    fn require_login(&mut self) {
        self.token = None;
        self.last_rejected = None;
        self.retry = None;
        self.blocked = true;
        self.set_status(AuthStatus::SignInRequired);
    }

    fn schedule(&mut self, token: &AccessToken) {
        // For unusually short grants schedule at half life, never a tight loop.
        let delay = match token.lifetime() {
            Some(ttl) if ttl <= MARGIN => (ttl / 2).max(Duration::from_secs(1)),
            Some(ttl) => (ttl - MARGIN).min(PERIOD).max(Duration::from_secs(1)),
            None => PERIOD,
        };
        self.due = Instant::now() + delay;
        self.wall_due = SystemTime::now() + delay;
    }

    fn fallback(&self, error: Error) -> Result<Token> {
        self.token
            .clone()
            .filter(|t| t.expires_at.is_some() && t.valid())
            .ok_or(error)
    }

    async fn get(&mut self, rejected: Option<Token>) -> Result<Token> {
        if self.blocked {
            return Err(Error::Unauthorized);
        }
        if let Some(bad) = rejected {
            if self.token.as_ref().is_some_and(|t| Arc::ptr_eq(&bad, t)) {
                self.last_rejected = self.token.take();
                self.retry = None;
            }
        }
        if let Some((after, e)) = &self.retry {
            if Instant::now() < *after {
                return self.fallback(e.clone());
            }
        } else if let Some(t) = &self.token {
            // The wall clock may advance while a mobile process is suspended.
            if t.valid() && Instant::now() < self.due && SystemTime::now() < self.wall_due {
                return Ok(t.clone());
            }
        }
        self.set_status(AuthStatus::Refreshing);
        let fresh = timeout(SOURCE_TIMEOUT, self.source.fresh())
            .await
            .unwrap_or(Err(Error::Timeout));
        match fresh {
            Ok(t)
                if t.valid()
                    && self
                        .last_rejected
                        .as_ref()
                        .is_none_or(|bad| bad.header != t.header) =>
            {
                self.schedule(&t);
                let token = Arc::new(t);
                self.token = Some(token.clone());
                self.last_rejected = None;
                self.retry = None;
                self.set_status(AuthStatus::Ready);
                Ok(token)
            }
            Err(
                e @ (Error::Transport
                | Error::Timeout
                | Error::Storage
                | Error::Service
                | Error::Rejected(429 | 500..=599)),
            ) => {
                self.retry = Some((Instant::now() + RETRY, e.clone()));
                self.set_status(AuthStatus::Retrying);
                self.fallback(e)
            }
            _ => {
                self.require_login();
                Err(Error::Unauthorized)
            }
        }
    }

    /// Nobody waits for this result. Being offline here must not delay the next real use.
    async fn warm_up(&mut self) {
        let cooling = self.retry.as_ref().is_some_and(|(t, _)| Instant::now() < *t);
        let _ = self.get(None).await;
        if !cooling && matches!(self.retry, Some((_, Error::Transport | Error::Timeout))) {
            self.retry = None;
        }
    }

    async fn run(mut self, mut rx: mpsc::Receiver<Command>, background: bool) {
        loop {
            let next = self
                .retry
                .as_ref()
                .map(|(when, _)| *when)
                .unwrap_or(self.due);
            tokio::select! {
                biased;
                command=rx.recv()=>match command {
                    None=>break,
                    Some(Command::Acquire(rejected,reply))=>{
                        let _=reply.send(self.get(rejected).await);
                    }
                    Some(Command::WarmUp)=>self.warm_up().await,
                    #[cfg(any(feature = "stt", feature = "correction"))]
                    Some(Command::Denied(t,reply))=>{
                        if self.token.as_ref().is_some_and(|old|Arc::ptr_eq(old,&t)){
                            self.require_login();
                        }
                        let _=reply.send(());
                    }
                },
                _=tokio::time::sleep_until(next), if background && !self.blocked=>{
                    let _=self.get(None).await;
                }
            }
        }
    }
}

impl AnthropicAuth {
    pub fn with_token(token: AccessToken) -> Self {
        let status = if token.valid() {
            AuthStatus::Ready
        } else {
            AuthStatus::SignInRequired
        };
        Self {
            background: false,
            fixed: Some(Arc::new(token)),
            source: None,
            commands: OnceLock::new(),
            status: watch::channel(status).0,
        }
    }
    /// Reuse one instance per account on a persistent Tokio runtime.
    pub fn with_source(source: Arc<dyn TokenSource>) -> Self {
        Self {
            background: true,
            fixed: None,
            source: Some(source),
            commands: OnceLock::new(),
            status: watch::channel(AuthStatus::Idle).0,
        }
    }
    /// For mobile hosts: no scheduled requests while the microphone is idle.
    /// The same expiry, rotation, cooldown and 401 checks apply on acquisition.
    pub fn with_on_demand_source(source: Arc<dyn TokenSource>) -> Self {
        let mut provider = Self::with_source(source);
        provider.background = false;
        provider
    }
    pub fn auth_status(&self) -> watch::Receiver<AuthStatus> {
        self.status.subscribe()
    }
    /// Renew a missing or expired token in the background. Needs a Tokio runtime context.
    pub fn warm_up(&self) {
        if self.source.is_some() {
            let _ = self.channel().try_send(Command::WarmUp);
        }
    }
    /// Optional warm-up before opening the microphone, also suitable for app resume.
    pub async fn prepare(&self) -> Result<()> {
        self.acquire(None).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::advance;

    fn rotating(ttl: Option<Duration>) -> (AnthropicAuth, Arc<AtomicUsize>) {
        let counter = Arc::new(AtomicUsize::new(0));
        let c = counter.clone();
        let p = AnthropicAuth::with_source(Arc::new(move || {
            let i = c.fetch_add(1, Ordering::SeqCst);
            async move {
                AccessToken::new(
                    &format!("generation-{i}"),
                    ttl.map(|t| SystemTime::now() + t),
                )
            }
        }));
        (p, counter)
    }

    async fn pass(duration: Duration) {
        advance(duration).await;
        tokio::task::yield_now().await;
    }

    #[tokio::test(start_paused = true)]
    async fn seven_hour_rotation_runs_idle_and_stops_on_drop() {
        let (p, count) = rotating(None);
        let status = p.auth_status();
        assert_eq!(*status.borrow(), AuthStatus::Idle);
        p.prepare().await.unwrap();
        pass(PERIOD - Duration::from_secs(1)).await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
        pass(Duration::from_secs(1)).await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert_eq!(*status.borrow(), AuthStatus::Ready);
        drop(p);
        pass(PERIOD).await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert!(status.has_changed().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn refresh_ten_minutes_before_expiry() {
        let (p, count) = rotating(Some(Duration::from_secs(3600)));
        p.prepare().await.unwrap();
        pass(Duration::from_secs(2999)).await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
        pass(Duration::from_secs(2)).await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn short_lifetime_does_not_spin() {
        let (p, count) = rotating(Some(Duration::from_secs(120)));
        p.prepare().await.unwrap();
        for _ in 0..10 {
            p.prepare().await.unwrap();
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
        pass(Duration::from_secs(61)).await;
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn wake_up_checks_wall_clock_before_issuing_token() {
        let src = Arc::new(|| async { AccessToken::new("new", None) });
        let mut m = Manager::new(src, watch::channel(AuthStatus::Idle).0);
        let prev = m.get(None).await.unwrap();
        assert!(m.due > Instant::now());
        m.wall_due = SystemTime::UNIX_EPOCH;
        assert!(!Arc::ptr_eq(&prev, &m.get(None).await.unwrap()));
    }

    #[tokio::test(start_paused = true)]
    async fn network_failure_keeps_valid_token_and_retries_once() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let p = AnthropicAuth::with_source(Arc::new(move || {
            let n = c.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 1 {
                    return Err(Error::Transport);
                }
                AccessToken::new("ok", Some(SystemTime::now() + Duration::from_secs(3600)))
            }
        }));
        p.prepare().await.unwrap();
        pass(Duration::from_secs(3001)).await;
        p.prepare().await.unwrap();
        assert_eq!(*p.auth_status().borrow(), AuthStatus::Retrying);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        pass(RETRY).await;
        assert_eq!(*p.auth_status().borrow(), AuthStatus::Ready);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn no_fallback_for_rejected_or_expired_token() {
        let src = Arc::new(|| async { Err(Error::Transport) });
        for (expiry, reject) in [
            (Some(SystemTime::UNIX_EPOCH), false),
            (Some(SystemTime::now() + PERIOD), true),
            (None, false),
        ] {
            let mut m = Manager::new(src.clone(), watch::channel(AuthStatus::Idle).0);
            let t = Arc::new(AccessToken::new("old", expiry).unwrap());
            m.token = Some(t.clone());
            assert!(matches!(
                m.get(reject.then_some(t)).await,
                Err(Error::Transport)
            ));
            assert!(matches!(m.get(None).await, Err(Error::Transport)));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn timeout_has_cooldown() {
        let p = AnthropicAuth::with_source(Arc::new(|| async { std::future::pending().await }));
        assert_eq!(p.prepare().await, Err(Error::Timeout));
        let before = Instant::now();
        assert_eq!(p.prepare().await, Err(Error::Timeout));
        assert_eq!(before, Instant::now());
    }

    #[tokio::test(start_paused = true)]
    async fn login_required_blocks_silent_retries() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let p = AnthropicAuth::with_source(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
            async { Err(Error::Unauthorized) }
        }));
        assert_eq!(p.prepare().await, Err(Error::Unauthorized));
        pass(PERIOD * 2).await;
        assert_eq!(p.prepare().await, Err(Error::Unauthorized));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(*p.auth_status().borrow(), AuthStatus::SignInRequired);
    }

    #[tokio::test(start_paused = true)]
    async fn warm_up_saves_the_refresh_and_offline_does_not_block_the_next_use() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let p = AnthropicAuth::with_on_demand_source(Arc::new(move || {
            let n = c.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    return Err(Error::Transport);
                }
                AccessToken::new("ok", None)
            }
        }));
        p.warm_up();
        pass(Duration::from_millis(1)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        p.warm_up();
        pass(Duration::from_millis(1)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        p.prepare().await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        let offline = AnthropicAuth::with_on_demand_source(Arc::new({
            let calls = calls.clone();
            move || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Err(Error::Transport) }
            }
        }));
        offline.warm_up();
        assert_eq!(offline.prepare().await, Err(Error::Transport));
        assert_eq!(calls.load(Ordering::SeqCst), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn on_demand_refresh_waits_for_next_use() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let p = AnthropicAuth::with_on_demand_source(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
            async { AccessToken::new("synthetic", None) }
        }));
        p.prepare().await.unwrap();
        pass(PERIOD * 2).await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        p.prepare().await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
