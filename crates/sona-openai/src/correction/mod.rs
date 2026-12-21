//! Dictation correction with an OpenAI model over the user's ChatGPT plan.
//! Only the confirmed final text is sent. No audio, no automatic model switch and
//! never a fallback to another billing path.
use crate::{auth::Token, OpenAiClient};
use reqwest::{
    header::{HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE},
    redirect::Policy,
    Client, Method, Response,
};
use serde_json::{json, Value};
use sona_core::{async_trait, Corrector, Error, Result, ServiceAccess, CORRECTION_TIMEOUT};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Upper bound for one dictation. Longer input keeps the original.
const MAX_INPUT: usize = 20_000;
const MAX_STREAM: usize = 512 * 1024;
const MAX_LIST: usize = 1024 * 1024;
const MAX_ERROR_BODY: usize = 16 * 1024;
const CODEX_BASE: &str = "https://chatgpt.com/backend-api/codex";
/// `/models` lists only models the given Codex CLI version supports. Sona's own
/// version returns an empty list. Current Codex CLI release as of 2026-12-17.
const CODEX_CLIENT_VERSION: &str = "0.179.0";

/// Base URL for API-key style tokens. ChatGPT sign-ins go to `CODEX_BASE` instead.
pub(crate) const RESOURCE: &str = "https://api.openai.com/v1";

fn backend(client: &OpenAiClient) -> &'static str {
    if client.auth.chatgpt() {
        CODEX_BASE
    } else {
        RESOURCE
    }
}

/// A model the plan offers, in the server's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAiModel {
    /// Pass this as the model.
    pub slug: String,
    /// Show this to the user.
    pub display_name: String,
    /// Lowest reasoning effort the model supports. `None` leaves the server default.
    pub reasoning_effort: Option<String>,
    /// The model accepts `text.verbosity`.
    pub verbosity: bool,
}

impl OpenAiModel {
    /// Request settings to keep with the model choice: `<effort>|<0|1>`. Passing them to
    /// `with_settings` spares the model list before the first correction of a session.
    pub fn settings(&self) -> String {
        format!(
            "{}|{}",
            self.reasoning_effort.as_deref().unwrap_or(""),
            u8::from(self.verbosity)
        )
    }
}

/// Reasoning efforts from fastest to slowest.
const EFFORTS: [&str; 6] = ["none", "minimal", "low", "medium", "high", "xhigh"];

/// Lowest entry of the Codex field `supported_reasoning_levels`.
fn lowest_effort(item: &Value) -> Option<String> {
    item["supported_reasoning_levels"]
        .as_array()?
        .iter()
        .filter_map(|level| EFFORTS.iter().position(|e| level["effort"] == *e))
        .min()
        .map(|i| EFFORTS[i].to_owned())
}

/// Bound for the model list fetched before the first correction of a session.
const TUNING_TIMEOUT: Duration = Duration::from_secs(3);

/// Diagnostics of the last request. Never dictation, prompt, server prose or credentials.
#[derive(Default)]
struct Info {
    model: String,
    status: Option<u16>,
    error: Option<String>,
    request_id: Option<String>,
    server_id: Option<String>,
    input_bytes: usize,
    usage: String,
    effort: Option<String>,
    /// Model list fetched before this correction.
    listing: Option<Duration>,
    /// Start of the `/responses` request.
    sent: Option<Instant>,
    /// From `sent` to the first text delta.
    first_text: Option<Duration>,
    /// From `sent` to `response.output_text.done`.
    last_text: Option<Duration>,
    /// From `sent` to the end of the stream or the failure.
    total: Option<Duration>,
}

fn ms(d: Option<Duration>) -> String {
    d.map_or_else(|| "–".into(), |d| format!("{} ms", d.as_millis()))
}
type Note = Mutex<Info>;

fn note(sink: &Note, detail: String) {
    if let Ok(mut info) = sink.lock() {
        info.error = Some(detail);
    }
}

/// Keeps only diagnostic data after the correction worker finishes.
#[derive(Clone)]
pub struct CorrectionReport(Arc<Note>);

impl CorrectionReport {
    pub fn last_failure(&self) -> Option<String> {
        self.0.lock().ok()?.error.clone()
    }

    pub fn report(&self) -> String {
        let Ok(info) = self.0.lock() else {
            return String::new();
        };
        let status = info.status.map_or_else(|| "–".into(), |s| s.to_string());
        let usage = if info.usage.is_empty() {
            "Tokenverbrauch unbekannt"
        } else {
            &info.usage
        };
        format!(
            "OpenAI {} · HTTP {status}\nResponses API · Streaming · store false · Reasoning {}\nDiktat {} Bytes\n{usage}\nModellliste {} · Erster Text {} · Letzter Text {} · Gesamt {}\nAnfrage {}\nServer {}",
            info.model,
            info.effort.as_deref().unwrap_or("Standard"),
            info.input_bytes,
            info.listing.map_or_else(|| "nicht geladen".into(), |d| ms(Some(d))),
            ms(info.first_text),
            ms(info.last_text),
            ms(info.total),
            info.request_id.as_deref().unwrap_or("–"),
            info.server_id.as_deref().unwrap_or("–"),
        )
    }
}

pub struct OpenAiCorrector {
    client: Arc<OpenAiClient>,
    model: String,
    prompt: String,
    http: Client,
    base: String,
    info: Arc<Note>,
    /// Settings kept with the model choice. `None` takes them from the model list.
    preset: Option<OpenAiModel>,
}

/// Built once per `OpenAiClient`, so later requests reuse an open connection.
pub(crate) fn http_client() -> Result<Client> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(CORRECTION_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| Error::Transport)
}

fn valid_slug(slug: &str) -> bool {
    (1..=128).contains(&slug.len())
        && slug
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-' | b':'))
}

impl OpenAiCorrector {
    pub fn default_prompt() -> &'static str {
        sona_core::DEFAULT_CORRECTION_PROMPT
    }

    /// Models the signed-in plan offers. Refresh the list when the account changes.
    pub async fn models(client: &OpenAiClient) -> Result<Vec<OpenAiModel>> {
        Self::models_detailed(client).await.map_err(|(e, _)| e)
    }

    /// Like `models`, with the reason of a failure: HTTP status and error code only.
    pub async fn models_detailed(
        client: &OpenAiClient,
    ) -> std::result::Result<Vec<OpenAiModel>, (Error, String)> {
        let info = Note::default();
        models_at(client, backend(client), &info)
            .await
            .map_err(|e| {
                let detail = info.lock().ok().and_then(|i| i.error.clone());
                (
                    e.clone(),
                    format!("models · {}", detail.unwrap_or_else(|| e.to_string())),
                )
            })
    }

    /// `model` is a slug from `models()` or a stored selection. There is no default.
    pub fn new(client: Arc<OpenAiClient>, model: String, prompt: String) -> Result<Self> {
        if !valid_slug(&model) {
            return Err(Error::ModelUnavailable);
        }
        let base = backend(&client).into();
        Ok(Self {
            http: client.http()?,
            client,
            prompt: sona_core::correction_system_prompt(&prompt),
            base,
            info: Arc::new(Mutex::new(Info {
                model: model.clone(),
                ..Info::default()
            })),
            model,
            preset: None,
        })
    }

    /// Settings from `OpenAiModel::settings`, stored with the model choice. An empty or
    /// invalid value leaves the model list as the source.
    pub fn with_settings(mut self, settings: &str) -> Self {
        self.preset = settings.split_once('|').and_then(|(effort, verbosity)| {
            let verbosity = match verbosity {
                "0" => false,
                "1" => true,
                _ => return None,
            };
            let reasoning_effort = match effort {
                "" => None,
                e if EFFORTS.contains(&e) => Some(e.to_owned()),
                _ => return None,
            };
            Some(OpenAiModel {
                slug: self.model.clone(),
                display_name: String::new(),
                reasoning_effort,
                verbosity,
            })
        });
        self
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn diagnostics(&self) -> CorrectionReport {
        CorrectionReport(self.info.clone())
    }

    pub fn last_failure(&self) -> Option<String> {
        self.diagnostics().last_failure()
    }

    /// System instructions go in `instructions`; system-role input items are rejected.
    /// Fields the plan flow refuses, such as max_output_tokens or temperature, are omitted.
    /// The lowest reasoning effort and low verbosity keep the latency down; both are sent
    /// only when the model list says the model supports them.
    fn body(&self, text: &str, tuning: Option<&OpenAiModel>) -> Value {
        let mut body = json!({
            "model": self.model,
            "instructions": self.prompt,
            "input": [{"type": "message", "role": "user",
                "content": [{"type": "input_text", "text": text}]}],
            "stream": true,
            "store": false,
        });
        if let Some(effort) = tuning.and_then(|m| m.reasoning_effort.as_deref()) {
            body["reasoning"] = json!({"effort": effort});
        }
        if tuning.is_some_and(|m| m.verbosity) {
            body["text"] = json!({"verbosity": "low"});
        }
        body
    }

    /// The model's entry from the account's model list. Fetches the list once if no
    /// listing happened yet; a failure leaves the server defaults.
    async fn tuning(&self) -> Option<OpenAiModel> {
        if !self.client.auth.chatgpt() {
            return None;
        }
        if self.preset.is_some() {
            return self.preset.clone();
        }
        if !self.client.listed() {
            let start = Instant::now();
            let _ = tokio::time::timeout(
                TUNING_TIMEOUT,
                models_at(&self.client, &self.base, &Note::default()),
            )
            .await;
            if let Ok(mut info) = self.info.lock() {
                info.listing = Some(start.elapsed());
            }
        }
        self.client.listed_model(&self.model)
    }
}

async fn models_at(client: &OpenAiClient, base: &str, info: &Note) -> Result<Vec<OpenAiModel>> {
    let list = fetch_list(client, base, info).await?;
    let mut models: Vec<OpenAiModel> = Vec::new();
    for item in list["models"].as_array().ok_or(Error::Protocol)? {
        let Some(slug) = item["slug"].as_str().filter(|s| valid_slug(s)) else {
            continue;
        };
        if item["visibility"] != "list" || models.iter().any(|m| m.slug == slug) {
            continue;
        }
        if client.auth.chatgpt() && !codex_eligible(slug) {
            continue;
        }
        let display_name = item["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .unwrap_or(slug);
        models.push(OpenAiModel {
            slug: slug.to_owned(),
            display_name: display_name.to_owned(),
            reasoning_effort: lowest_effort(item),
            verbosity: item["support_verbosity"] == true,
        });
    }
    client.remember_models(&models);
    Ok(models)
}

/// The backend's model list as JSON.
async fn fetch_list(client: &OpenAiClient, base: &str, info: &Note) -> Result<Value> {
    let http = client.http()?;
    let url = if client.auth.chatgpt() {
        format!("{base}/models?client_version={CODEX_CLIENT_VERSION}")
    } else {
        format!("{base}/models")
    };
    let response = open(
        client,
        &http,
        Method::GET,
        &url,
        None,
        "application/json",
        info,
    )
    .await;
    // Recorded for listing as well, so the settings show a refused plan right away.
    client.record_correction(access(response.as_ref().map(|_| ())));
    let bytes = read_limited(response?, MAX_LIST).await?;
    serde_json::from_slice(&bytes).map_err(|_| Error::Protocol)
}

/// Models ChatGPT-plan tokens may use: `gpt-<major>[.<minor>]` above 5.5,
/// except the exact slug `gpt-5.6`.
fn codex_eligible(slug: &str) -> bool {
    const DISALLOWED: [&str; 1] = ["gpt-5.6"];
    let Some(rest) = slug.strip_prefix("gpt-") else {
        return false;
    };
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let n = digits(rest);
    let Ok(major) = rest[..n].parse::<u64>() else {
        return false;
    };
    let minor = match rest[n..].strip_prefix('.') {
        Some(tail) if digits(tail) > 0 => tail[..digits(tail)].parse::<u64>().unwrap_or(u64::MAX),
        _ => 0,
    };
    !DISALLOWED.contains(&slug) && (major > 5 || (major == 5 && minor > 5))
}

fn access(result: std::result::Result<(), &Error>) -> ServiceAccess {
    match result {
        Ok(()) | Err(Error::ModelUnavailable) => ServiceAccess::Available,
        Err(Error::Unauthorized) => ServiceAccess::Unauthorized,
        Err(Error::Rejected(403)) => ServiceAccess::Forbidden,
        Err(_) => ServiceAccess::Unavailable,
    }
}

#[async_trait]
impl Corrector for OpenAiCorrector {
    fn id(&self) -> &'static str {
        "openai-correction"
    }

    async fn correct(&self, text: &str, _language: &str) -> Result<String> {
        if let Ok(mut info) = self.info.lock() {
            *info = Info {
                model: self.model.clone(),
                input_bytes: text.len(),
                ..Info::default()
            };
        }
        if text.len() > MAX_INPUT {
            note(&self.info, "input too long".into());
            return Err(Error::Protocol);
        }
        let tuning = self.tuning().await;
        let body = self.body(text, tuning.as_ref());
        if let Ok(mut info) = self.info.lock() {
            info.effort = tuning.and_then(|m| m.reasoning_effort);
            info.sent = Some(Instant::now());
        }
        let url = format!("{}/responses", self.base);
        let result = match open(
            &self.client,
            &self.http,
            Method::POST,
            &url,
            Some(&body),
            "text/event-stream",
            &self.info,
        )
        .await
        {
            Ok(response) => read_stream(response, &self.info).await,
            Err(e) => Err(e),
        };
        if let Ok(mut info) = self.info.lock() {
            info.total = info.sent.map(|t| t.elapsed());
        }
        self.client
            .record_correction(access(result.as_ref().map(|_| ())));
        if let Err(e) = &result {
            if self.last_failure().is_none() {
                note(&self.info, e.to_string());
            }
        }
        result
    }
}

/// One authorized request. Retries once with a renewed token after a 401.
async fn open(
    client: &OpenAiClient,
    http: &Client,
    method: Method,
    url: &str,
    body: Option<&Value>,
    accept: &'static str,
    info: &Note,
) -> Result<Response> {
    let auth = &client.auth;
    let token: Token = auth.acquire(None).await?;
    let attempt = |header: HeaderValue| {
        let mut request = http
            .request(method.clone(), url)
            .header(AUTHORIZATION, header);
        let chatgpt = auth.chatgpt();
        if chatgpt {
            request = request
                .header("originator", crate::oauth::ORIGINATOR)
                .header("x-codex-beta-features", "remote_compaction_v2");
            if let Some(id) = auth.account_id() {
                request = request.header("chatgpt-account-id", id);
            }
            if body.is_some() {
                request = request.header("session-id", client.session.as_str());
            }
        }
        attempt(request, body, chatgpt, accept, info)
    };
    match attempt(token.header.clone()).await {
        Err(Error::Unauthorized) if auth.can_renew() => {
            let fresh = auth.acquire(Some(&token)).await?;
            let retry = attempt(fresh.header.clone()).await;
            if matches!(retry, Err(Error::Unauthorized)) {
                auth.denied().await;
            }
            retry
        }
        Err(Error::Unauthorized) => {
            auth.denied().await;
            Err(Error::Unauthorized)
        }
        result => result,
    }
}

async fn attempt(
    request: reqwest::RequestBuilder,
    body: Option<&Value>,
    zstd: bool,
    accept: &'static str,
    info: &Note,
) -> Result<Response> {
    let request_id = new_request_id()?;
    if let Ok(mut i) = info.lock() {
        i.status = None;
        i.error = None;
        i.request_id = Some(request_id.clone());
    }
    let mut request = request.header(ACCEPT, accept).header(
        "x-client-request-id",
        HeaderValue::from_str(&request_id).map_err(|_| Error::Protocol)?,
    );
    if let Some(body) = body {
        let json = serde_json::to_vec(body).map_err(|_| Error::Protocol)?;
        request = request.header(CONTENT_TYPE, "application/json");
        request = if zstd {
            // The ChatGPT backend decodes zstd bodies.
            let packed = ruzstd::encoding::compress_to_vec(
                json.as_slice(),
                ruzstd::encoding::CompressionLevel::Fastest,
            );
            request.header(CONTENT_ENCODING, "zstd").body(packed)
        } else {
            request.body(json)
        };
    }
    let response = request.send().await.map_err(|e| {
        note(
            info,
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
    if let Ok(mut i) = info.lock() {
        i.status = Some(status);
        i.server_id = response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .filter(|v| {
                v.len() <= 80
                    && v.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
            })
            .map(str::to_owned);
    }
    if status == 200 {
        return Ok(response);
    }
    let retry = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.len() <= 16 && v.bytes().all(|c| c.is_ascii_digit()))
        .map(|v| format!(" · retry-after={v}"))
        .unwrap_or_default();
    let bytes = read_limited(response, MAX_ERROR_BODY)
        .await
        .unwrap_or_default();
    note(info, format!("{}{retry}", error_detail(status, &bytes)));
    Err(match status {
        401 => Error::Unauthorized,
        404 => Error::ModelUnavailable,
        408 | 504 => Error::Timeout,
        code => Error::Rejected(code),
    })
}

/// Only a code, never server prose, which can echo the prompt or dictation.
fn error_code(body: &Value) -> Option<&str> {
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

fn hint(code: &str) -> &'static str {
    match code {
        "subscription_sharing_usage_limit_exceeded" => " · Kontingent des Abos aufgebraucht",
        "subscription_sharing_usage_unavailable" => " · Abo-Nutzung derzeit nicht verfügbar",
        "subscription_sharing_user_not_eligible" => " · Konto oder Workspace nicht berechtigt",
        _ => "",
    }
}

fn error_detail(status: u16, body: &[u8]) -> String {
    let parsed: Value = serde_json::from_slice(body).unwrap_or_default();
    match error_code(&parsed) {
        Some(code) => format!("HTTP {status} · {code}{}", hint(code)),
        None => format!("HTTP {status} · unknown"),
    }
}

async fn read_limited(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes.len() + chunk.len() > limit {
            return Err(Error::Protocol);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Server-sent events. Only `response.completed` counts as success.
async fn read_stream(mut response: Response, info: &Note) -> Result<String> {
    let mut parser = Stream::default();
    let mut total = 0;
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        total += chunk.len();
        if total > MAX_STREAM {
            return Err(Error::Protocol);
        }
        if let Some(done) = parser.feed(&chunk, info) {
            tokio::spawn(drain(response, total));
            return done;
        }
    }
    if let Some(done) = parser.feed(b"\n\n", info) {
        return done;
    }
    note(info, "stream ended before response.completed".into());
    Err(Error::Incomplete)
}

/// Reads the stream to its end so the connection returns to the pool. The result is
/// already out; a stream that does not end in time only loses the connection.
async fn drain(mut response: Response, mut total: usize) {
    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        while let Ok(Some(chunk)) = response.chunk().await {
            total += chunk.len();
            if total > MAX_STREAM {
                break;
            }
        }
    })
    .await;
}

#[derive(Default)]
struct Stream {
    pending: Vec<u8>,
    data: String,
    text: String,
}

impl Stream {
    /// Returns the outcome once a terminal event arrives.
    fn feed(&mut self, bytes: &[u8], info: &Note) -> Option<Result<String>> {
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let Ok(line) = std::str::from_utf8(&line) else {
                return Some(Err(Error::Protocol));
            };
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if self.data.is_empty() {
                    continue;
                }
                let data = std::mem::take(&mut self.data);
                if let Some(done) = self.event(&data, info) {
                    return Some(done);
                }
            } else if let Some(value) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(value.strip_prefix(' ').unwrap_or(value));
            }
        }
        None
    }

    fn event(&mut self, data: &str, info: &Note) -> Option<Result<String>> {
        if data == "[DONE]" {
            return None;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return Some(Err(Error::Protocol));
        };
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" => {
                if let Ok(mut i) = info.lock() {
                    if i.first_text.is_none() {
                        i.first_text = i.sent.map(|t| t.elapsed());
                    }
                }
                self.text
                    .push_str(event["delta"].as_str().unwrap_or_default());
                None
            }
            "response.output_text.done" => {
                if let Ok(mut i) = info.lock() {
                    if i.last_text.is_none() {
                        i.last_text = i.sent.map(|t| t.elapsed());
                    }
                }
                None
            }
            "response.completed" => {
                let response = &event["response"];
                if let Ok(mut i) = info.lock() {
                    i.usage = usage(&response["usage"]);
                }
                let text = if self.text.trim().is_empty() {
                    output_text(response)
                } else {
                    std::mem::take(&mut self.text)
                };
                let text = text.trim();
                Some(if text.is_empty() {
                    Err(Error::Protocol)
                } else {
                    Ok(text.to_owned())
                })
            }
            "response.incomplete" => {
                let reason = event["response"]["incomplete_details"]["reason"]
                    .as_str()
                    .filter(|r| {
                        r.len() <= 64 && r.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    })
                    .unwrap_or("unknown");
                note(info, format!("response.incomplete · {reason}"));
                Some(Err(Error::Incomplete))
            }
            "response.failed" | "error" => {
                let code = error_code(&event["response"])
                    .or_else(|| error_code(&event))
                    .unwrap_or("unknown");
                note(
                    info,
                    format!(
                        "{} · {code}{}",
                        event["type"].as_str().unwrap_or("error"),
                        hint(code)
                    ),
                );
                Some(Err(Error::Service))
            }
            _ => None,
        }
    }
}

/// Fallback when no deltas arrived: the final output items.
fn output_text(response: &Value) -> String {
    response["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["type"] == "message")
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter(|part| part["type"] == "output_text")
        .filter_map(|part| part["text"].as_str())
        .collect()
}

fn usage(v: &Value) -> String {
    let parts: Vec<String> = [("input_tokens", "Eingabe"), ("output_tokens", "Ausgabe")]
        .into_iter()
        .filter_map(|(field, label)| v[field].as_u64().map(|n| format!("{label} {n}")))
        .chain(
            v["input_tokens_details"]["cached_tokens"]
                .as_u64()
                .map(|n| format!("Cache {n}")),
        )
        .chain(
            v["output_tokens_details"]["reasoning_tokens"]
                .as_u64()
                .map(|n| format!("Reasoning {n}")),
        )
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("Tokens · {}", parts.join(" · "))
    }
}

fn network_error(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else {
        Error::Transport
    }
}

/// Random request ID for correlation, unrelated to credentials or client identity.
pub(crate) fn new_request_id() -> Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut b = [0u8; 16];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| Error::Transport)?;
    b[6] = (b[6] & 15) | 64;
    b[8] = (b[8] & 63) | 128;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

#[cfg(test)]
mod tests;
