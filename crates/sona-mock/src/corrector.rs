use sona_core::{async_trait, Corrector, Error, Result};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::time::sleep;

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
