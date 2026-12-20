//! Single-session counters. No payload, server-provided label or URL is retained.
use super::{AnthropicVoice, Provider, Result, Stream};
use sona_core::async_trait;
use std::sync::{Arc, Mutex};
use tokio::time::Instant;

#[derive(Clone, Copy)]
pub(super) enum Event {
    Interim,
    Text,
    Endpoint,
    Error,
    Other,
    Binary,
}
const NAMES: [&str; 6] = [
    "TranscriptInterim",
    "TranscriptText",
    "TranscriptEndpoint",
    "Fehler",
    "Sonstige",
    "Binär",
];
#[derive(Clone, Copy, Default)]
struct Count {
    n: u64,
    first: u128,
    last: u128,
}
#[derive(Default)]
struct Stats {
    ready: Option<Instant>,
    stop: Option<u128>,
    events: [[Count; 6]; 2],
}
#[derive(Default)]
pub struct Diagnostics(Mutex<Stats>);
impl Diagnostics {
    pub(super) fn ready(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.ready = Some(Instant::now());
        }
    }
    pub(super) fn stop(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.stop = s.ready.map(|t| t.elapsed().as_millis());
        }
    }
    pub(super) fn record(&self, event: Event) {
        if let Ok(mut s) = self.0.lock() {
            let Some(start) = s.ready else { return };
            let phase = usize::from(s.stop.is_some());
            let c = &mut s.events[phase][event as usize];
            c.last = start.elapsed().as_millis();
            if c.n == 0 {
                c.first = c.last;
            }
            c.n += 1;
        }
    }
    pub fn report(&self) -> String {
        let Ok(s) = self.0.lock() else {
            return String::new();
        };
        if s.ready.is_none() {
            return "Verbindung nicht bereit".into();
        }
        let mut lines = vec!["Ab Streamstart · erstes / letztes Ereignis".to_owned()];
        for (i, events) in s.events.iter().enumerate() {
            if i == 0 {
                lines.push("\nAufnahme".into())
            } else if let Some(ms) = s.stop {
                lines.push(format!("\nAb Aufnahmeende ({ms} ms)"))
            } else {
                break;
            }
            for (name, c) in NAMES.iter().zip(events) {
                if c.n > 0 {
                    lines.push(format!("{name} × {} · {} / {} ms", c.n, c.first, c.last));
                }
            }
            if events.iter().all(|c| c.n == 0) {
                lines.push("Keine Nachrichten".into());
            }
        }
        lines.join("\n")
    }
}

struct Observed(Arc<AnthropicVoice>, Arc<Diagnostics>);
#[async_trait]
impl Provider for Observed {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        self.0.stream(io, Some(&self.1)).await
    }
}
impl AnthropicVoice {
    pub fn observed(self: Arc<Self>, trace: Arc<Diagnostics>) -> Arc<dyn Provider> {
        Arc::new(Observed(self, trace))
    }
}
