//! Failure codes from OpenAI responses, for diagnostics.
use serde_json::Value;
use sona_texts::Texts;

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

/// Adds what a known code in a recorded failure means.
pub fn explain(detail: &str, texts: &Texts) -> String {
    let hint = detail.split(" · ").find_map(|part| match part {
        "subscription_sharing_usage_limit_exceeded" => Some("hint.limit"),
        "subscription_sharing_usage_unavailable" => Some("hint.unavailable"),
        "subscription_sharing_user_not_eligible" => Some("hint.not-eligible"),
        _ => None,
    });
    match hint {
        Some(key) => format!("{detail} · {}", texts.get(key)),
        None => detail.to_owned(),
    }
}

pub(crate) fn error_detail(status: u16, body: &[u8]) -> String {
    let parsed: Value = serde_json::from_slice(body).unwrap_or_default();
    match error_code(&parsed) {
        Some(code) => format!("HTTP {status} · {code}"),
        None => format!("HTTP {status} · unknown"),
    }
}
