use crate::{diagnostics::Event, AnthropicDiagnostics};
use sona_core::{Error, Result, Stream};

pub(super) enum Update {
    Interim,
    Endpoint,
    Other,
}
pub(super) fn apply(
    io: &Stream,
    text: &str,
    trace: Option<&AnthropicDiagnostics>,
) -> Result<Update> {
    let obj: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::Protocol)?;
    let kind = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or(Error::Protocol)?;
    if let Some(d) = trace {
        d.record(match kind {
            "TranscriptInterim" => Event::Interim,
            "TranscriptText" => Event::Text,
            "TranscriptEndpoint" => Event::Endpoint,
            "TranscriptError" | "error" => Event::Error,
            _ => Event::Other,
        });
    }
    match kind {
        "TranscriptText" | "TranscriptInterim" => {
            let value = obj
                .get("data")
                .and_then(|v| v.as_str())
                .ok_or(Error::Protocol)?;
            if !value.trim().is_empty() {
                io.partial(value)
            }
            Ok(Update::Interim)
        }
        "TranscriptEndpoint" => {
            io.commit();
            Ok(Update::Endpoint)
        }
        "TranscriptError" | "error" => Err(Error::Service),
        _ => Ok(Update::Other),
    }
}
