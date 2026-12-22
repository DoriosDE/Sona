//! Failure codes from OpenAI responses, for diagnostics.
use serde_json::Value;

/// Only a code, never server prose, which can echo the prompt or dictation.
pub(crate) fn error_code(body: &Value) -> Option<&str> {
    let error = &body["error"];
    [
        error["code"].as_str(),
        error["type"].as_str(),
        body["detail"]["code"].as_str(),
        body["code"].as_str(),
    ]
    .into_iter()
    .flatten()
    .find(|c| {
        (1..=64).contains(&c.len())
            && c.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
    })
}

pub(crate) fn hint(code: &str) -> &'static str {
    match code {
        "subscription_sharing_usage_limit_exceeded" => " · Kontingent des Abos aufgebraucht",
        "subscription_sharing_usage_unavailable" => " · Abo-Nutzung derzeit nicht verfügbar",
        "subscription_sharing_user_not_eligible" => " · Konto oder Workspace nicht berechtigt",
        _ => "",
    }
}

pub(crate) fn error_detail(status: u16, body: &[u8]) -> String {
    let parsed: Value = serde_json::from_slice(body).unwrap_or_default();
    match error_code(&parsed) {
        Some(code) => format!("HTTP {status} · {code}{}", hint(code)),
        None => format!("HTTP {status} · unknown"),
    }
}
