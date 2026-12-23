//! Deterministic offline provider. Does not recognize actual speech.
#![forbid(unsafe_code)]
mod corrector;
mod secret;
pub use corrector::ScriptedCorrector;
pub use secret::MemoryStore;
use sona_core::{async_trait, Result, Stream, Transcriber};

pub struct MockStt(pub String);
impl Default for MockStt {
    fn default() -> Self {
        Self("Hallo von Sona.".to_owned())
    }
}
#[async_trait]
impl Transcriber for MockStt {
    fn id(&self) -> &'static str {
        "mock"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        io.ready();
        let mut words = self.0.split_whitespace();
        let mut pending = String::new();
        while io.recv().await.is_some() {
            if let Some(word) = words.next() {
                pending.push_str(word);
                pending.push(' ');
                io.partial(&pending);
            }
        }
        if !pending.is_empty() {
            io.partial(&self.0);
            io.commit();
        }
        Ok(())
    }
}
