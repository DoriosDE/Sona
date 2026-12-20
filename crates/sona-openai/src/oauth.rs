//! Sign in with ChatGPT for open-source apps: public client, authorization code with
//! PKCE (S256), loopback redirect and dynamic registration on the first sign-in.
//! No client secret, no API key and no API billing.
use crate::{id_token, loopback::Loopback, AccessToken, TokenSource};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{redirect::Policy, Client};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Value};
use sona_core::{async_trait, Error, Result};
use std::{
    sync::{Arc, Mutex as StdMutex},
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;
use zeroize::Zeroizing;

const AUTHORIZE: &str = "/api/accounts/authorize";
const TOKEN: &str = "/api/accounts/oauth/token";
const REVOKE: &str = "/api/accounts/oauth/revoke";
const JWKS: &str = "/.well-known/jwks.json";
pub(crate) const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const REGISTER: &str = "dynamic_agent_client";
const AGENT_NAME: &str = "Sona";
const MAX_BODY: usize = 64 * 1024;

/// Refresh-token errors after which the user has to sign in again.
const SIGN_IN_AGAIN: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

/// Synchronous, atomic save of a replacement refresh token. Keep it short and never log it.
pub trait RefreshStore: Send + Sync + 'static {
    fn save(&self, refresh_token: &str) -> Result<()>;
}

/// The registration OpenAI issued for one account. Not secret, but keep it private.
/// Store it with the refresh token and reuse it for every later sign-in and refresh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAiAccount {
    pub client_id: String,
    /// Stable account identity from the ID token (`sub`). Empty for a registration
    /// whose first sign-in did not finish: then any account may complete it.
    pub subject: String,
}

impl OpenAiAccount {
    pub fn to_json(&self) -> String {
        json!({"client_id": self.client_id, "subject": self.subject}).to_string()
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let v: Value = serde_json::from_str(text).map_err(|_| Error::Storage)?;
        let account = Self {
            client_id: v["client_id"].as_str().ok_or(Error::Storage)?.to_owned(),
            subject: v["subject"].as_str().ok_or(Error::Storage)?.to_owned(),
        };
        if !valid_client(&account.client_id) {
            return Err(Error::Storage);
        }
        Ok(account)
    }
}

/// A new installation identifier (`urn:uuid:` with a random UUIDv4).
/// Create it once per installation and keep it.
pub fn new_host_id() -> Result<String> {
    let mut b = [0u8; 16];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| Error::Worker)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

fn valid_host(id: &str) -> bool {
    let uuid = id.strip_prefix("urn:uuid:").is_some_and(|u| {
        u.len() == 36
            && u.bytes().enumerate().all(|(i, c)| {
                matches!(i, 8 | 13 | 18 | 23) == (c == b'-') && (c == b'-' || c.is_ascii_hexdigit())
            })
    });
    let other = (id.starts_with("urn:ietf:params:oauth:jwk-thumbprint:")
        || id.starts_with("did:key:"))
        && id.len() <= 512
        && id.bytes().all(|c| c.is_ascii_graphic());
    uuid || other
}

fn valid_client(id: &str) -> bool {
    id != REGISTER
        && (1..=256).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

fn valid_secret(value: &str) -> bool {
    !value.is_empty() && value.len() <= 16384 && value.bytes().all(|c| c.is_ascii_graphic())
}

fn random(rng: &SystemRandom, len: usize) -> Result<String> {
    let mut bytes = Zeroizing::new(vec![0u8; len]);
    rng.fill(&mut bytes).map_err(|_| Error::Worker)?;
    Ok(URL_SAFE_NO_PAD.encode(&bytes[..]))
}

fn http_client() -> Result<Client> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| Error::Transport)
}

fn network_error(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else {
        Error::Transport
    }
}

/// Returns status and parsed body. The body is kept small and never logged.
async fn send(request: reqwest::RequestBuilder) -> Result<(u16, Value)> {
    let mut response = request.send().await.map_err(network_error)?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err(Error::Protocol);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Ok((status, body))
}

/// OAuth error code from `{"error":"…"}` or `{"error":{"code":"…"}}`.
fn error_code(body: &Value) -> Option<&str> {
    body["error"]
        .as_str()
        .or_else(|| body["error"]["code"].as_str())
}

fn token_error(status: u16, body: &Value) -> Error {
    match (status, error_code(body)) {
        (_, Some(code)) if SIGN_IN_AGAIN.contains(&code) => Error::Unauthorized,
        (_, Some("invalid_client")) => Error::Protocol,
        (401, _) => Error::Unauthorized,
        (408, _) => Error::Timeout,
        (code, _) => Error::Rejected(code),
    }
}

fn access_token(reply: &Value, started: SystemTime) -> Result<AccessToken> {
    if reply
        .get("token_type")
        .is_some_and(|t| !t.as_str().is_some_and(|s| s.eq_ignore_ascii_case("bearer")))
    {
        return Err(Error::Protocol);
    }
    let access = reply["access_token"]
        .as_str()
        .filter(|s| valid_secret(s))
        .ok_or(Error::Protocol)?;
    let ttl = reply["expires_in"].as_u64().ok_or(Error::Protocol)?;
    let expiry = started
        .checked_add(Duration::from_secs(ttl))
        .filter(|t| *t > SystemTime::now())
        .ok_or(Error::Protocol)?;
    AccessToken::new(access, Some(expiry))
}

/// One browser sign-in. Open `authorization_url()` in the system browser
/// (Custom Tabs on Android, never a WebView), then await `finish`.
/// Dropping the value stops the listener.
pub struct OpenAiOAuth {
    loopback: Loopback,
    verifier: Zeroizing<String>,
    state: String,
    nonce: String,
    host_id: String,
    previous: Option<OpenAiAccount>,
    issuer: String,
    report: SignInReport,
}

/// Why the last sign-in failed: step, HTTP status and OAuth error code.
/// Never tokens, codes or server prose.
#[derive(Clone, Default)]
pub struct SignInReport(Arc<StdMutex<(Option<String>, Option<String>)>>);

impl SignInReport {
    pub fn last_failure(&self) -> Option<String> {
        self.0.lock().ok()?.0.clone()
    }
    /// The client id OpenAI issued in the callback, also when the sign-in failed later.
    /// Keep it and pass it as `previous` (with an empty subject) for the next attempt,
    /// so a retry does not register the app again.
    pub fn issued_client(&self) -> Option<String> {
        self.0.lock().ok()?.1.clone()
    }
    fn set(&self, detail: String) {
        if let Ok(mut slot) = self.0.lock() {
            slot.0 = Some(detail);
        }
    }
    fn issued(&self, client_id: &str) {
        if let Ok(mut slot) = self.0.lock() {
            slot.1 = Some(client_id.to_owned());
        }
    }
}

type Step<T> = std::result::Result<T, (Error, String)>;

fn step<T>(result: Result<T>, what: &str) -> Step<T> {
    result.map_err(|e| (e.clone(), format!("{what} · {e}")))
}

/// OAuth `error_description` of the token endpoint, shortened to plain ASCII.
/// The exchange carries no dictation, so this text cannot echo it.
fn description(body: &Value) -> String {
    let text: String = body["error_description"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(160)
        .collect();
    if text.is_empty() {
        String::new()
    } else {
        format!(" · {text}")
    }
}

/// Only a short code, never prose that could echo request data.
fn code_of(body: &Value) -> String {
    error_code(body)
        .filter(|c| {
            c.len() <= 64
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
        })
        .unwrap_or("–")
        .to_owned()
}

impl OpenAiOAuth {
    /// `previous` is the saved registration of the account to sign in again, if any.
    pub async fn start(host_id: &str, previous: Option<OpenAiAccount>) -> Result<Self> {
        Self::start_at(id_token::ISSUER, host_id, previous).await
    }

    async fn start_at(
        issuer: &str,
        host_id: &str,
        previous: Option<OpenAiAccount>,
    ) -> Result<Self> {
        if !valid_host(host_id) {
            return Err(Error::Storage);
        }
        let rng = SystemRandom::new();
        Ok(Self {
            loopback: Loopback::bind().await?,
            verifier: Zeroizing::new(random(&rng, 64)?),
            state: random(&rng, 32)?,
            nonce: random(&rng, 32)?,
            host_id: host_id.to_owned(),
            previous,
            issuer: issuer.to_owned(),
            report: SignInReport::default(),
        })
    }

    /// Stays readable after `finish` consumed the sign-in.
    pub fn diagnostics(&self) -> SignInReport {
        self.report.clone()
    }

    pub fn authorization_url(&self) -> String {
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, self.verifier.as_bytes()));
        let redirect = self.loopback.redirect_uri();
        let mut url = reqwest::Url::parse(&format!("{}{AUTHORIZE}", self.issuer))
            .expect("issuer is a valid URL");
        {
            let mut q = url.query_pairs_mut();
            match &self.previous {
                Some(account) => q.append_pair("client_id", &account.client_id),
                None => q
                    .append_pair("client_id", REGISTER)
                    .append_pair("agent_name_hint", AGENT_NAME),
            };
            q.extend_pairs([
                ("ext_agent_host_id", self.host_id.as_str()),
                ("response_type", "code"),
                ("redirect_uri", &redirect),
                ("scope", SCOPES),
                ("resource", RESOURCE),
                ("state", &self.state),
                ("nonce", &self.nonce),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ]);
        }
        url.into()
    }

    /// Waits for the browser, redeems the code and checks the ID token and the plan scope.
    /// The refresh token is saved before this returns.
    pub async fn finish(self, store: impl RefreshStore) -> Result<(OpenAiAccount, OpenAiSource)> {
        let report = self.report.clone();
        self.complete(store).await.map_err(|(error, detail)| {
            report.set(detail);
            error
        })
    }

    async fn complete(self, store: impl RefreshStore) -> Step<(OpenAiAccount, OpenAiSource)> {
        let query = step(self.loopback.wait(&self.state).await, "callback")?;
        if let Some(error) = query.get("error") {
            let error = code_of(&json!({ "error": error }));
            return Err((Error::Unauthorized, format!("callback · error={error}")));
        }
        let code = query
            .get("code")
            .filter(|c| valid_secret(c))
            .ok_or((Error::Protocol, "callback · code missing".into()))?;
        let previous = self.previous.as_ref().map(|a| a.client_id.as_str());
        let client_id = match (query.get("client_id").map(String::as_str), previous) {
            (Some(issued), Some(saved)) if issued != saved => {
                return Err((Error::Conflict, "callback · other client_id".into()))
            }
            (Some(issued), _) => issued,
            (None, Some(saved)) => saved,
            (None, None) => return Err((Error::Protocol, "callback · client_id missing".into())),
        };
        if !valid_client(client_id) {
            return Err((Error::Protocol, "callback · client_id invalid".into()));
        }
        self.report.issued(client_id);

        let http = step(http_client(), "client")?;
        let redirect = self.loopback.redirect_uri();
        let started = SystemTime::now();
        let received = std::time::Instant::now();
        let (status, reply) = step(
            send(http.post(format!("{}{TOKEN}", self.issuer)).form(&[
                ("grant_type", "authorization_code"),
                ("client_id", client_id),
                ("code", code),
                ("code_verifier", self.verifier.as_str()),
                ("redirect_uri", &redirect),
                ("resource", RESOURCE),
            ]))
            .await,
            "token",
        )?;
        if status != 200 {
            return Err((
                token_error(status, &reply),
                format!(
                    "token · HTTP {status} · {}{} · {} ms",
                    code_of(&reply),
                    description(&reply),
                    received.elapsed().as_millis()
                ),
            ));
        }
        let granted = reply["scope"].as_str().unwrap_or_default();
        if !granted.split_whitespace().any(|s| s == PLAN_SCOPE) {
            // Plan usage was not granted. Never fall back to another billing path.
            return Err((Error::Rejected(403), "token · plan scope missing".into()));
        }
        let id_token = reply["id_token"]
            .as_str()
            .ok_or((Error::Protocol, "token · id_token missing".into()))?;
        let (jwks_status, jwks) = step(
            send(http.get(format!("{}{JWKS}", self.issuer))).await,
            "jwks",
        )?;
        if jwks_status != 200 {
            return Err((
                Error::Rejected(jwks_status),
                format!("jwks · HTTP {jwks_status}"),
            ));
        }
        let identity = id_token::verify(id_token, &jwks, client_id, &self.nonce)
            .map_err(|(e, what)| (e, what.to_owned()))?;
        if let Some(account) = &self.previous {
            if !account.subject.is_empty() && account.subject != identity.subject {
                return Err((Error::Conflict, "id_token · other account".into()));
            }
        }
        let access = step(access_token(&reply, started), "token · access_token")?;
        let refresh = reply["refresh_token"]
            .as_str()
            .filter(|s| valid_secret(s))
            .ok_or((Error::Protocol, "token · refresh_token missing".into()))?;
        step(store.save(refresh).map_err(|_| Error::Storage), "store")?;

        let account = OpenAiAccount {
            client_id: client_id.to_owned(),
            subject: identity.subject,
        };
        let mut source = step(
            OpenAiSource::at(&self.issuer, &account, refresh.to_owned(), store),
            "source",
        )?;
        source.grant.get_mut().initial = Some(access);
        Ok((account, source))
    }
}

struct Grant {
    initial: Option<AccessToken>,
    refresh: Zeroizing<String>,
    /// A rotated refresh token that could not be saved yet.
    unsaved: bool,
}

/// Renews access tokens for one account. Refreshes are serialized because every
/// successful refresh replaces the refresh token.
pub struct OpenAiSource {
    http: Client,
    client_id: String,
    endpoint: String,
    grant: Mutex<Grant>,
    store: Box<dyn RefreshStore>,
}

impl OpenAiSource {
    pub fn new(account: &OpenAiAccount, refresh: String, store: impl RefreshStore) -> Result<Self> {
        Self::at(id_token::ISSUER, account, refresh, store)
    }

    fn at(
        issuer: &str,
        account: &OpenAiAccount,
        refresh: String,
        store: impl RefreshStore,
    ) -> Result<Self> {
        let refresh = Zeroizing::new(refresh);
        if !valid_client(&account.client_id) || !valid_secret(&refresh) {
            return Err(Error::Unauthorized);
        }
        Ok(Self {
            http: http_client()?,
            client_id: account.client_id.clone(),
            endpoint: format!("{issuer}{TOKEN}"),
            grant: Mutex::new(Grant {
                initial: None,
                refresh,
                unsaved: false,
            }),
            store: Box::new(store),
        })
    }
}

#[async_trait]
impl TokenSource for OpenAiSource {
    async fn fresh(&self) -> Result<AccessToken> {
        let mut grant = self.grant.lock().await;
        if let Some(first) = grant.initial.take().filter(AccessToken::usable) {
            return Ok(first);
        }
        if grant.unsaved {
            self.store
                .save(&grant.refresh)
                .map_err(|_| Error::Storage)?;
            grant.unsaved = false;
        }
        let started = SystemTime::now();
        let (status, reply) = send(self.http.post(&self.endpoint).form(&[
            ("grant_type", "refresh_token"),
            ("client_id", self.client_id.as_str()),
            ("refresh_token", grant.refresh.as_str()),
            ("resource", RESOURCE),
        ]))
        .await?;
        if status != 200 {
            return Err(token_error(status, &reply));
        }
        // Keep a rotated token even if another field is invalid: the old one is spent.
        // No await point between receiving the response and committing the grant.
        if let Some(new) = reply.get("refresh_token") {
            let new = new
                .as_str()
                .filter(|s| valid_secret(s))
                .ok_or(Error::Protocol)?;
            if new != grant.refresh.as_str() {
                grant.refresh = Zeroizing::new(new.to_owned());
                if self.store.save(new).is_err() {
                    grant.unsaved = true;
                    return Err(Error::Storage);
                }
            }
        }
        access_token(&reply, started)
    }
}

/// Revokes the refresh token on sign-out. An empty 200 counts as success, also for a
/// token that is already invalid. Retries transient failures. Clear local tokens
/// in any case and tell the user if this returns an error.
pub async fn revoke(account: &OpenAiAccount, refresh: &str) -> Result<()> {
    revoke_at(
        id_token::ISSUER,
        account,
        refresh,
        Duration::from_millis(500),
    )
    .await
}

async fn revoke_at(
    issuer: &str,
    account: &OpenAiAccount,
    refresh: &str,
    pause: Duration,
) -> Result<()> {
    let http = http_client()?;
    let mut last = Error::Transport;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(pause * attempt).await;
        }
        let request = http.post(format!("{issuer}{REVOKE}")).form(&[
            ("token", refresh),
            ("token_type_hint", "refresh_token"),
            ("client_id", account.client_id.as_str()),
        ]);
        match send(request).await {
            Ok((200, _)) => return Ok(()),
            Ok((code @ 500..=599, _)) => last = Error::Rejected(code),
            Ok((code, _)) => return Err(Error::Rejected(code)),
            Err(e @ (Error::Transport | Error::Timeout)) => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests;
