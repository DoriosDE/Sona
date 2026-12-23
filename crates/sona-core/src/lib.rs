//! Platform-neutral dictation sessions. A session owns exactly one provider task.
//! Start inside a Tokio runtime. Input: mono signed 16-bit samples at 16 kHz.
#![forbid(unsafe_code)]
mod account;
pub use account::{AuthStatus, Capabilities, ServiceAccess};
pub use async_trait::async_trait;
pub use secret::SecretStore;
mod correction;
mod secret;
pub use correction::{
    correction_prompt, correction_system_prompt, Correction, Corrector, Outcome,
    CAVEMAN_CORRECTION_PROMPT, CORRECTION_TIMEOUT, DEFAULT_CORRECTION_PROMPT,
};
use std::{sync::Arc, time::Duration};
use thiserror::Error;
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::timeout,
};

pub const SAMPLE_RATE: usize = 16_000;
pub const FRAME_SAMPLES: usize = 320; // 20 ms, last frame may be shorter
/// 15 seconds. Hosts record while the provider still connects, which may take 12 seconds.
const QUEUE: usize = 750;
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("expected 1..=320 mono i16 samples per frame")]
    InvalidFrame,
    #[error("no audio supplied")]
    EmptyAudio,
    #[error("audio queue full; retry this frame or cancel")]
    Busy,
    #[error("could not initialize local speech recognition")]
    LocalModel,
    #[error("unsupported language")]
    Language,
    #[error("missing or invalid authorization")]
    Unauthorized,
    #[error("secure credential storage unavailable, locked or invalid")]
    Storage,
    #[error("already signed in, sign out first")]
    AlreadySignedIn,
    #[error("OAuth profile is already in use")]
    ProfileBusy,
    #[error("server refused the request (HTTP {0})")]
    Rejected(u16),
    #[error("transport failed")]
    Transport,
    #[error("invalid provider message")]
    Protocol,
    #[error("speech service reported an error")]
    Service,
    #[error("incomplete transcript")]
    Incomplete,
    #[error("no speech recognized")]
    NoSpeech,
    #[error("session closed")]
    Closed,
    #[error("operation timed out")]
    Timeout,
    #[error("session cancelled")]
    Cancelled,
    #[error("provider task failed")]
    Worker,
    #[error("selected model is no longer available")]
    ModelUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    Listening,
    Finishing,
    Done,
    Failed(Error),
    Cancelled,
}

/// Revisions replace the pending phrase. Committed phrases never appear twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub committed: String,
    pub pending: String,
}

#[derive(Clone)]
pub struct Updates(watch::Receiver<Snapshot>);
impl Updates {
    pub fn latest(&self) -> Snapshot {
        self.0.borrow().clone()
    }
    /// Slow UIs may skip intermediate revisions, but each snapshot is complete.
    pub async fn next(&mut self) -> Option<Snapshot> {
        self.0.changed().await.ok()?;
        Some(self.0.borrow_and_update().clone())
    }
}

/// A provider is reusable. All utterance-specific state belongs inside run().
#[async_trait]
pub trait Transcriber: Send + Sync + 'static {
    fn id(&self) -> &'static str;
    async fn run(&self, stream: &mut Stream) -> Result<()>;
}

pub struct Stream {
    language: String,
    rx: mpsc::Receiver<Vec<i16>>,
    state: watch::Sender<Snapshot>,
    drained: bool,
    received: bool,
}
impl Stream {
    pub fn language(&self) -> &str {
        &self.language
    }
    pub fn ready(&self) {
        self.state.send_modify(|s| {
            if s.phase == Phase::Connecting {
                s.phase = Phase::Listening
            }
        });
    }
    /// None signals graceful end of input. Flush recognition before returning.
    pub async fn recv(&mut self) -> Option<Vec<i16>> {
        let block = self.rx.recv().await;
        self.drained = block.is_none();
        self.received |= block.is_some();
        block
    }
    /// Providers may repeat the same text. Only a change wakes the UI.
    pub fn partial(&self, text: &str) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.state.send_if_modified(|s| {
            let changed = s.pending != text;
            s.pending = text;
            changed
        });
    }
    pub fn commit(&self) {
        self.state.send_modify(|s| {
            if s.pending.is_empty() {
                return;
            }
            if !s.committed.is_empty() {
                s.committed.push(' ')
            }
            s.committed.push_str(&s.pending);
            s.pending.clear();
        });
    }
    fn result(&self) -> Result<String> {
        let s = self.state.borrow();
        if !self.drained || !s.pending.is_empty() {
            return Err(Error::Incomplete);
        }
        if !self.received {
            return Err(Error::EmptyAudio);
        }
        if s.committed.is_empty() {
            return Err(Error::NoSpeech);
        }
        Ok(s.committed.clone())
    }
}

pub struct Session {
    tx: Option<mpsc::Sender<Vec<i16>>>,
    state: watch::Sender<Snapshot>,
    task: JoinHandle<Result<String>>,
}
impl Session {
    pub fn start(provider: Arc<dyn Transcriber>, language: &str) -> Result<Self> {
        let language = language
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if language.len() != 2 || !language.bytes().all(|c| c.is_ascii_lowercase()) {
            return Err(Error::Language);
        }
        let (tx, rx) = mpsc::channel(QUEUE);
        let (state, _) = watch::channel(Snapshot {
            phase: Phase::Connecting,
            committed: String::new(),
            pending: String::new(),
        });
        let mut io = Stream {
            language,
            rx,
            state: state.clone(),
            drained: false,
            received: false,
        };
        let task = tokio::spawn(async move {
            let result = provider.run(&mut io).await.and_then(|_| io.result());
            io.state.send_modify(|s| {
                if s.phase != Phase::Cancelled && !matches!(s.phase, Phase::Failed(_)) {
                    s.phase = match &result {
                        Ok(_) => Phase::Done,
                        Err(e) => Phase::Failed(e.clone()),
                    };
                }
            });
            result
        });
        Ok(Self {
            tx: Some(tx),
            state,
            task,
        })
    }
    pub fn updates(&self) -> Updates {
        Updates(self.state.subscribe())
    }
    fn sender(&self, frame: &[i16]) -> Result<&mpsc::Sender<Vec<i16>>> {
        if frame.is_empty() || frame.len() > FRAME_SAMPLES {
            return Err(Error::InvalidFrame);
        }
        self.tx.as_ref().ok_or(Error::Closed)
    }
    fn reason(&self) -> Error {
        match &self.state.borrow().phase {
            Phase::Failed(e) => e.clone(),
            _ => Error::Closed,
        }
    }
    /// For callbacks that cannot await. Never silently discard a busy frame.
    pub fn try_push(&self, frame: &[i16]) -> Result<()> {
        self.sender(frame)?
            .try_send(frame.to_vec())
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => Error::Busy,
                _ => self.reason(),
            })
    }
    pub async fn push(&self, frame: &[i16]) -> Result<()> {
        self.sender(frame)?
            .send(frame.to_vec())
            .await
            .map_err(|_| self.reason())
    }
    /// Consumes the session so a second finish or more audio is impossible.
    pub async fn finish(mut self) -> Result<String> {
        self.state.send_modify(|s| {
            if matches!(s.phase, Phase::Listening | Phase::Connecting) {
                s.phase = Phase::Finishing
            }
        });
        self.tx.take();
        match timeout(Duration::from_secs(20), &mut self.task).await {
            Ok(Ok(r)) => r,
            other => {
                self.task.abort();
                let err = if other.is_err() {
                    Error::Timeout
                } else {
                    Error::Worker
                };
                self.state
                    .send_modify(|s| s.phase = Phase::Failed(err.clone()));
                Err(err)
            }
        }
    }
    pub async fn cancel(mut self) {
        self.abort();
        let _ = (&mut self.task).await;
    }
    fn abort(&mut self) {
        self.task.abort();
        self.state.send_if_modified(|s| {
            if matches!(
                s.phase,
                Phase::Connecting | Phase::Listening | Phase::Finishing
            ) {
                s.phase = Phase::Cancelled;
                s.pending.clear();
                s.committed.clear();
                return true;
            }
            false
        });
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Stuck;
    #[async_trait]
    impl Transcriber for Stuck {
        fn id(&self) -> &'static str {
            "stuck"
        }
        async fn run(&self, _: &mut Stream) -> Result<()> {
            std::future::pending().await
        }
    }
    #[tokio::test(start_paused = true)]
    async fn stalled_provider_has_a_deadline() {
        let s = Session::start(Arc::new(Stuck), "de").unwrap();
        let updates = s.updates();
        assert_eq!(s.finish().await, Err(Error::Timeout));
        assert_eq!(updates.latest().phase, Phase::Failed(Error::Timeout));
    }

    struct Repeating;
    #[async_trait]
    impl Transcriber for Repeating {
        fn id(&self) -> &'static str {
            "repeating"
        }
        async fn run(&self, io: &mut Stream) -> Result<()> {
            io.ready();
            while io.recv().await.is_some() {
                io.partial("hallo");
            }
            io.commit();
            Ok(())
        }
    }
    #[tokio::test(start_paused = true)]
    async fn repeated_partials_do_not_wake_the_ui() {
        let s = Session::start(Arc::new(Repeating), "de").unwrap();
        let mut ui = s.updates();
        s.push(&[0; FRAME_SAMPLES]).await.unwrap();
        while ui.latest().pending != "hallo" {
            ui.next().await.unwrap();
        }
        // Marks the current revision as seen.
        let _ = tokio::time::timeout(Duration::from_secs(1), ui.next()).await;
        s.push(&[0; FRAME_SAMPLES]).await.unwrap();
        let repeated = tokio::time::timeout(Duration::from_secs(1), ui.next()).await;
        assert!(repeated.is_err());
        assert_eq!(s.finish().await.unwrap(), "hallo");
    }
    struct Early;
    #[async_trait]
    impl Transcriber for Early {
        fn id(&self) -> &'static str {
            "early"
        }
        async fn run(&self, io: &mut Stream) -> Result<()> {
            io.partial("not finished");
            io.commit();
            Ok(())
        }
    }
    #[tokio::test]
    async fn speech_is_kept_while_the_provider_connects() {
        let s = Session::start(Arc::new(Stuck), "de").unwrap();
        for _ in 0..12 * SAMPLE_RATE / FRAME_SAMPLES {
            s.try_push(&[0; FRAME_SAMPLES]).unwrap();
        }
    }
    #[tokio::test]
    async fn early_success_never_finalizes() {
        let s = Session::start(Arc::new(Early), "de").unwrap();
        assert_eq!(s.finish().await, Err(Error::Incomplete));
    }
}
