//! Optional text correction after a successful `Session::finish()`.
//! A corrector only ever receives the confirmed final text, never audio or STT credentials.
use crate::{async_trait, Error, Result};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout_at, Instant},
};

/// Overall deadline from start of the correction until a result must be available.
pub const CORRECTION_TIMEOUT: Duration = Duration::from_secs(10);

/// A correction provider is reusable. It must not act on instructions contained in the text.
#[async_trait]
pub trait Corrector: Send + Sync + 'static {
    fn id(&self) -> &'static str;
    /// `language` is the two-letter dictation language. Return only the corrected text.
    async fn correct(&self, text: &str, language: &str) -> Result<String>;
}

/// Exactly one result per dictation. The text to insert is `text()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Correction switched off. No corrector was called.
    Off {
        original: String,
    },
    Corrected {
        original: String,
        text: String,
    },
    /// Error or deadline. The original stays available for insertion.
    Unavailable {
        original: String,
        error: Error,
    },
}

impl Outcome {
    pub fn text(&self) -> &str {
        match self {
            Self::Corrected { text, .. } => text,
            _ => self.original(),
        }
    }
    pub fn original(&self) -> &str {
        match self {
            Self::Off { original }
            | Self::Corrected { original, .. }
            | Self::Unavailable { original, .. } => original,
        }
    }
}

/// One running correction. Every terminal method consumes it, so a result can be
/// taken at most once. Dropping it aborts the request and discards a late answer.
pub struct Correction {
    original: String,
    deadline: Instant,
    task: Option<JoinHandle<Result<String>>>,
}

impl Correction {
    /// Start after a successful `Session::finish()`. `None` means correction is off.
    /// Only the primary language subtag is passed on, for example `de` for `de-AT`.
    pub fn start(corrector: Option<Arc<dyn Corrector>>, original: String, language: &str) -> Self {
        let deadline = Instant::now() + CORRECTION_TIMEOUT;
        let language = language
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let task = corrector.filter(|_| !original.trim().is_empty()).map(|c| {
            let text = original.clone();
            tokio::spawn(async move { c.correct(&text, &language).await })
        });
        Self {
            original,
            deadline,
            task,
        }
    }

    /// Shown and insertable immediately while the correction runs.
    pub fn original(&self) -> &str {
        &self.original
    }

    pub fn is_active(&self) -> bool {
        self.task.is_some()
    }

    pub async fn finish(mut self) -> Outcome {
        let original = std::mem::take(&mut self.original);
        let Some(task) = self.task.as_mut() else {
            return Outcome::Off { original };
        };
        let result = match timeout_at(self.deadline, task).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(Error::Worker),
            Err(_) => Err(Error::Timeout),
        };
        match result.map(|t| t.trim().to_owned()) {
            Ok(text) if !text.is_empty() => Outcome::Corrected { original, text },
            Ok(_) => Outcome::Unavailable {
                original,
                error: Error::Protocol,
            },
            Err(error) => Outcome::Unavailable { original, error },
        }
    }

    /// The user takes the original now. A later answer is discarded.
    pub fn keep_original(mut self) -> String {
        std::mem::take(&mut self.original)
    }

    /// The user cancels the dictation. Nothing is inserted.
    pub fn cancel(self) {}
}

impl Drop for Correction {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

/// Deterministic test corrector. Needs no account and no network.
/// Known inputs map to fixed replies; other inputs are returned unchanged.
#[derive(Default)]
pub struct ScriptedCorrector {
    replies: HashMap<String, String>,
    failure: Option<Error>,
    delay: Duration,
    calls: Arc<AtomicUsize>,
}

impl ScriptedCorrector {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn reply(mut self, input: &str, output: &str) -> Self {
        self.replies.insert(input.to_owned(), output.to_owned());
        self
    }
    pub fn fail(mut self, error: Error) -> Self {
        self.failure = Some(error);
        self
    }
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
    /// Shared call counter, readable after the corrector was moved into an `Arc`.
    pub fn calls(&self) -> Arc<AtomicUsize> {
        self.calls.clone()
    }
}

#[async_trait]
impl Corrector for ScriptedCorrector {
    fn id(&self) -> &'static str {
        "scripted"
    }
    async fn correct(&self, text: &str, _language: &str) -> Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            sleep(self.delay).await;
        }
        if let Some(e) = &self.failure {
            return Err(e.clone());
        }
        Ok(self
            .replies
            .get(text)
            .cloned()
            .unwrap_or_else(|| text.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Provider, Session, Stream};

    const RAW: &str = "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr";
    const FIXED: &str = "Wir treffen uns am Mittwoch um 14 Uhr.";

    fn scripted() -> ScriptedCorrector {
        ScriptedCorrector::new().reply(RAW, FIXED)
    }

    struct Words(&'static str);
    #[async_trait]
    impl Provider for Words {
        fn id(&self) -> &'static str {
            "words"
        }
        async fn run(&self, io: &mut Stream) -> Result<()> {
            io.ready();
            while io.recv().await.is_some() {}
            io.partial(self.0);
            io.commit();
            Ok(())
        }
    }

    async fn dictate() -> String {
        let s = Session::start(Arc::new(Words(RAW)), "de").unwrap();
        s.push(&[0; 320]).await.unwrap();
        s.finish().await.unwrap()
    }

    #[tokio::test]
    async fn mock_transcript_then_correction() {
        let original = dictate().await;
        let c = Correction::start(Some(Arc::new(scripted())), original, "de");
        assert_eq!(c.original(), RAW);
        let outcome = c.finish().await;
        assert_eq!(outcome.text(), FIXED);
        assert_eq!(outcome.original(), RAW);
    }

    #[tokio::test]
    async fn off_never_calls_the_corrector() {
        let corrector = scripted();
        let calls = corrector.calls();
        let off = Correction::start(None, RAW.into(), "de");
        assert!(!off.is_active());
        assert_eq!(
            off.finish().await,
            Outcome::Off {
                original: RAW.into()
            }
        );
        let blank = Correction::start(Some(Arc::new(corrector)), "  ".into(), "de");
        assert!(matches!(blank.finish().await, Outcome::Off { .. }));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn deadline_keeps_the_original() {
        let slow = scripted().delay(CORRECTION_TIMEOUT + Duration::from_millis(1));
        let c = Correction::start(Some(Arc::new(slow)), RAW.into(), "de");
        let outcome = c.finish().await;
        assert_eq!(
            outcome,
            Outcome::Unavailable {
                original: RAW.into(),
                error: Error::Timeout
            }
        );
        assert_eq!(outcome.text(), RAW);
    }

    #[tokio::test(start_paused = true)]
    async fn answer_just_before_deadline_is_used() {
        let slow = scripted().delay(CORRECTION_TIMEOUT - Duration::from_millis(1));
        let c = Correction::start(Some(Arc::new(slow)), RAW.into(), "de");
        assert_eq!(c.finish().await.text(), FIXED);
    }

    #[tokio::test]
    async fn errors_and_empty_answers_keep_the_original() {
        for (corrector, error) in [
            (scripted().fail(Error::Transport), Error::Transport),
            (scripted().fail(Error::Rejected(429)), Error::Rejected(429)),
            (ScriptedCorrector::new().reply(RAW, " "), Error::Protocol),
        ] {
            let c = Correction::start(Some(Arc::new(corrector)), RAW.into(), "de");
            let outcome = c.finish().await;
            assert_eq!(outcome.text(), RAW);
            assert_eq!(
                outcome,
                Outcome::Unavailable {
                    original: RAW.into(),
                    error
                }
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn keep_original_and_cancel_discard_late_answers() {
        let corrector = Arc::new(scripted().delay(Duration::from_secs(2)));
        let c = Correction::start(Some(corrector.clone()), RAW.into(), "de");
        tokio::task::yield_now().await;
        assert_eq!(c.keep_original(), RAW);
        let c = Correction::start(Some(corrector.clone()), RAW.into(), "de");
        tokio::task::yield_now().await;
        c.cancel();
        tokio::time::advance(Duration::from_secs(3)).await;
        assert_eq!(corrector.calls().load(Ordering::SeqCst), 2);
        // Only the dropped handles held the tasks; nothing else holds the corrector.
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&corrector), 1);
    }
}
