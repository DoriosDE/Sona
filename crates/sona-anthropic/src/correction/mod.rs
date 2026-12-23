//! Dictation correction with Claude over the shared Sona login.
//! Only the confirmed final text is sent. No audio, no STT state, no automatic model switch.
const MODEL: &str = "claude-haiku-4-5-20251001";
use crate::{auth::AnthropicAuth, client::CORRECTION_API_VERSION, AnthropicClient};
use reqwest::{
    header::{HeaderMap, HeaderValue},
    redirect::Policy,
    Client, Method,
};
use serde_json::{json, Value};
use sona_core::{async_trait, Corrector, Error, Result, ServiceAccess, CORRECTION_TIMEOUT};
use sona_texts::Texts;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const API: &str = "https://api.anthropic.com";
const MAX_OUTPUT: u64 = 8192;
/// Upper bound for one dictation. Longer input keeps the original.
const MAX_INPUT: usize = 20_000;
const MAX_REPLY: usize = 256 * 1024;
const MAX_ERROR_BODY: usize = 16 * 1024;

/// Last failure reason for diagnostics. Server error text only, never dictation or credentials.
#[derive(Default)]
struct ResponseInfo {
    status: Option<u16>,
    error: Option<String>,
    request_id: Option<String>,
    input_bytes: usize,
    /// Text key and count.
    usage: Vec<(&'static str, u64)>,
    server_id: Option<String>,
}
type Note = Mutex<ResponseInfo>;

fn note(sink: &Note, detail: String) {
    if let Ok(mut slot) = sink.lock() {
        slot.error = Some(detail);
    }
}

pub struct AnthropicCorrector {
    client: Arc<AnthropicClient>,
    prompt: String,
    http: Client,
    base: String,
    failure: Arc<Note>,
}

/// Retain only diagnostic data after the correction worker finishes.
#[derive(Clone)]
pub struct AnthropicCorrectionReport(Arc<Note>);
impl AnthropicCorrectionReport {
    pub fn last_failure(&self) -> Option<String> {
        self.0.lock().ok()?.error.clone()
    }
    pub fn report(&self, texts: &Texts) -> String {
        let Ok(info) = self.0.lock() else {
            return String::new();
        };
        let status = info
            .status
            .map(|v| v.to_string())
            .unwrap_or_else(|| "–".into());
        let client = info.request_id.as_deref().unwrap_or("–");
        let server = info.server_id.as_deref().unwrap_or("–");
        let size = info.input_bytes.to_string();
        [
            format!("{MODEL} · HTTP {status}"),
            format!("API {CORRECTION_API_VERSION} · JSON · max_tokens {MAX_OUTPUT}"),
            texts.fill("report.dictation", &[("size", &size)]),
            texts.tokens(&info.usage),
            texts.fill("report.request", &[("id", client)]),
            format!("Server {server}"),
        ]
        .join("\n")
    }
}

fn usage(v: &Value) -> Vec<(&'static str, u64)> {
    [
        ("report.input", "input_tokens"),
        ("report.output", "output_tokens"),
        ("report.cache-read", "cache_read_input_tokens"),
        ("report.cache-written", "cache_creation_input_tokens"),
        ("report.thinking", "thinking_tokens"),
    ]
    .into_iter()
    .filter_map(|(key, field)| Some((key, v[field].as_u64()?)))
    .collect()
}

pub(crate) fn http_client() -> Result<Client> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(CORRECTION_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| Error::Transport)
}

impl AnthropicCorrector {
    pub const MODEL_ID: &'static str = MODEL;

    pub fn new(client: Arc<AnthropicClient>, prompt: String) -> Result<Self> {
        Ok(Self {
            http: client.http()?,
            client,
            prompt: sona_core::correction_system_prompt(&prompt),
            base: API.into(),
            failure: Arc::default(),
        })
    }
    pub fn diagnostics(&self) -> AnthropicCorrectionReport {
        AnthropicCorrectionReport(self.failure.clone())
    }
    pub fn last_failure(&self) -> Option<String> {
        self.diagnostics().last_failure()
    }
    fn body(&self, text: &str) -> Value {
        json!({"model":MODEL,"max_tokens":MAX_OUTPUT,"thinking":{"type":"disabled"},
            "system":self.prompt,
            "messages":[{"role":"user","content":text}]})
    }
}

#[async_trait]
impl Corrector for AnthropicCorrector {
    fn id(&self) -> &'static str {
        "anthropic-correction"
    }

    async fn correct(&self, text: &str, _language: &str) -> Result<String> {
        if let Ok(mut f) = self.failure.lock() {
            *f = ResponseInfo {
                input_bytes: text.len(),
                ..ResponseInfo::default()
            };
        }
        if text.len() > MAX_INPUT {
            note(&self.failure, "input too long".into());
            return Err(Error::Protocol);
        }
        let body = self.body(text);
        let url = format!("{}/v1/messages", self.base);
        let reply = call(
            &self.client,
            &self.http,
            Method::POST,
            &url,
            Some(&body),
            MAX_REPLY,
            &self.failure,
        )
        .await
        .map_err(|e| match e {
            Error::Rejected(404) => Error::ModelUnavailable,
            e => e,
        });
        record(&self.client, &reply);
        if let Err(e) = &reply {
            if self.last_failure().is_none() {
                note(&self.failure, e.to_string());
            }
        }
        let reply = reply?;
        let text = reply_text(&reply);
        if let Err(e) = &text {
            let stop = reply
                .get("stop_reason")
                .and_then(Value::as_str)
                .filter(|s| {
                    matches!(
                        *s,
                        "end_turn"
                            | "stop_sequence"
                            | "refusal"
                            | "max_tokens"
                            | "pause_turn"
                            | "tool_use"
                    )
                })
                .unwrap_or("none");
            note(&self.failure, format!("{e} · stop_reason={stop}"));
        }
        text
    }
}

fn record(client: &AnthropicClient, result: &Result<Value>) {
    client.record_correction(match result {
        Ok(_) | Err(Error::ModelUnavailable) => ServiceAccess::Available,
        Err(Error::Unauthorized) => ServiceAccess::Unauthorized,
        Err(Error::Rejected(403)) => ServiceAccess::Forbidden,
        Err(_) => ServiceAccess::Unavailable,
    });
}

/// One authorized request. Retries once with a renewed token after a 401.
async fn call(
    client: &AnthropicClient,
    http: &Client,
    method: Method,
    url: &str,
    body: Option<&Value>,
    limit: usize,
    failure: &Note,
) -> Result<Value> {
    let auth: &AnthropicAuth = &client.auth;
    let token = auth.acquire(None).await?;
    let send = |header: HeaderValue| send(http, method.clone(), url, body, header, limit, failure);
    match send(token.header.clone()).await {
        Err(Error::Unauthorized) if auth.renewable() => {
            let fresh = auth.acquire(Some(token)).await?;
            let retry = send(fresh.header.clone()).await;
            if matches!(retry, Err(Error::Unauthorized)) {
                auth.denied(fresh).await;
            }
            retry
        }
        Err(Error::Unauthorized) => {
            auth.denied(token).await;
            Err(Error::Unauthorized)
        }
        result => result,
    }
}

async fn send(
    http: &Client,
    method: Method,
    url: &str,
    body: Option<&Value>,
    authorization: HeaderValue,
    limit: usize,
    failure: &Note,
) -> Result<Value> {
    let request_id = new_request_id()?;
    if let Ok(mut info) = failure.lock() {
        info.status = None;
        info.error = None;
        info.request_id = Some(request_id.clone());
    }
    let mut headers = AnthropicClient::correction_headers(authorization);
    headers.insert(
        "x-client-request-id",
        HeaderValue::from_str(&request_id).map_err(|_| Error::Protocol)?,
    );
    let mut request = http.request(method, url).headers(headers);
    if let Some(body) = body {
        request = request.json(body);
    }
    let mut response = request.send().await.map_err(|e| {
        note(
            failure,
            format!(
                "network · {}",
                if e.is_timeout() {
                    "timeout"
                } else if e.is_connect() {
                    "connect"
                } else {
                    "transport"
                }
            ),
        );
        network_error(e)
    })?;
    let status = response.status().as_u16();
    if let Ok(mut info) = failure.lock() {
        info.status = Some(status);
        info.server_id = response
            .headers()
            .get("request-id")
            .and_then(|v| v.to_str().ok())
            .filter(|v| {
                v.starts_with("req_")
                    && v.len() <= 80
                    && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            })
            .map(str::to_owned);
    }
    if status != 200 {
        let headers = header_detail(response.headers());
        let mut bytes = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            if bytes.len() + chunk.len() > MAX_ERROR_BODY {
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        let reason = if status == 429 && headers.contains("no rate-limit headers") {
            " · 429 ohne Limit-Header: Ursache unklar (Kontingent oder Zugriff)"
        } else {
            ""
        };
        note(
            failure,
            format!("{} · {headers}{reason}", error_detail(status, &bytes)),
        );
        return Err(match status {
            401 => Error::Unauthorized,
            408 | 504 => Error::Timeout,
            code => Error::Rejected(code),
        });
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes.len() + chunk.len() > limit {
            return Err(Error::Protocol);
        }
        bytes.extend_from_slice(&chunk);
    }
    let reply: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)?;
    if let Ok(mut info) = failure.lock() {
        info.usage = usage(&reply["usage"]);
    }
    Ok(reply)
}

/// Random request ID for correlation, unrelated to credentials or client identity.
fn new_request_id() -> Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error::Transport)?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// Diagnostic response headers only: request id, retry delay and rate-limit state.
/// Never request headers, so no credential can appear here.
fn header_detail(headers: &HeaderMap) -> String {
    let mut parts: Vec<String> = headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            name == "request-id" || name == "retry-after" || name.starts_with("anthropic-ratelimit")
        })
        .take(24)
        .map(|(name, value)| {
            let value: String = value
                .to_str()
                .unwrap_or("?")
                .chars()
                .filter(|c| c.is_ascii_graphic() || *c == ' ')
                .take(80)
                .collect();
            format!("{name}={value}")
        })
        .collect();
    parts.sort();
    if !parts
        .iter()
        .any(|p| p.starts_with("anthropic-ratelimit") || p.starts_with("retry-after"))
    {
        parts.push("no rate-limit headers".into());
    }
    parts.join(" · ")
}

/// Never retain server prose, which can echo the prompt or dictation.
fn error_detail(status: u16, body: &[u8]) -> String {
    let parsed: Value = serde_json::from_slice(body).unwrap_or_default();
    let kind = parsed["error"]["type"]
        .as_str()
        .filter(|v| {
            matches!(
                *v,
                "invalid_request_error"
                    | "authentication_error"
                    | "permission_error"
                    | "not_found_error"
                    | "rate_limit_error"
                    | "overloaded_error"
                    | "api_error"
                    | "request_too_large"
            )
        })
        .unwrap_or("unknown");
    format!("HTTP {status} · {kind}")
}

fn network_error(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else {
        Error::Transport
    }
}

/// Only a complete answer counts. Refusals and truncated replies keep the original.
fn reply_text(reply: &Value) -> Result<String> {
    match reply.get("stop_reason").and_then(Value::as_str) {
        Some("end_turn" | "stop_sequence") => (),
        Some("max_tokens") => return Err(Error::Incomplete),
        _ => return Err(Error::Service),
    }
    let text: String = reply
        .get("content")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests;
