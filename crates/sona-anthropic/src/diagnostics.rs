//! Single-session counters. No payload, server-provided label or URL is retained.
use sona_texts::Texts;
use std::sync::Mutex;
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
/// Message types keep their name, the others are text keys.
const NAMES: [&str; 6] = [
    "TranscriptInterim",
    "TranscriptText",
    "TranscriptEndpoint",
    "voice.error",
    "voice.other",
    "voice.binary",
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
pub struct AnthropicDiagnostics(Mutex<Stats>);
impl AnthropicDiagnostics {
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
    pub fn report(&self, texts: &Texts) -> String {
        let Ok(s) = self.0.lock() else {
            return String::new();
        };
        if s.ready.is_none() {
            return texts.get("voice.not-ready").into();
        }
        let mut lines = vec![texts.get("voice.head").to_owned()];
        for (i, events) in s.events.iter().enumerate() {
            if i == 0 {
                lines.push(format!("\n{}", texts.get("voice.recording")))
            } else if let Some(ms) = s.stop {
                let stopped = texts.fill("voice.stopped", &[("time", &ms.to_string())]);
                lines.push(format!("\n{stopped}"))
            } else {
                break;
            }
            for (name, c) in NAMES.iter().zip(events) {
                let name = texts.get(name);
                if c.n > 0 {
                    lines.push(format!("{name} × {} · {} / {} ms", c.n, c.first, c.last));
                }
            }
            if events.iter().all(|c| c.n == 0) {
                lines.push(texts.get("voice.none").into());
            }
        }
        lines.join("\n")
    }
}
