//! Sign in with ChatGPT (docs/OPENAI_LOGIN.md): the public Codex client in the browser
//! with PKCE (S256) and a callback on localhost:1455/1457. No client secret, no API key,
//! no API billing.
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

pub(crate) const ISSUER: &str = "https://auth.openai.com";
/// The public Codex client.
pub const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
pub(crate) const ORIGINATOR: &str = "sona";
pub(crate) const USER_AGENT: &str = concat!("sona/", env!("CARGO_PKG_VERSION"));
const SCOPES: &str = "openid profile email offline_access";
const TOKEN: &str = "/oauth/token";
const REVOKE: &str = "/oauth/revoke";
const PKCE_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
const DEFAULT_EXPIRES_IN: u64 = 3600;
const MAX_BODY: usize = 64 * 1024;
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

    /// Save a login together with its account. Also called when a refresh returns a
    /// new account id. Stores that own the account metadata write both together.
    fn save_login(&self, _account: &OpenAiAccount, refresh_token: &str) -> Result<()> {
        self.save(refresh_token)
    }
}

/// What Sona keeps besides the tokens: the ChatGPT account id, if the tokens carry one.
/// Not secret, but keep it private.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenAiAccount {
    pub account_id: Option<String>,
}

const KIND: &str = "chatgpt";

impl OpenAiAccount {
    pub fn to_json(&self) -> String {
        let mut value = json!({ "type": KIND });
        if let Some(id) = &self.account_id {
            value["account_id"] = json!(id);
        }
        value.to_string()
    }

    /// A login saved by an older Sona (dynamic registration) is not accepted:
    /// it returns Unauthorized, so the user signs in again.
    pub fn from_json(text: &str) -> Result<Self> {
        let v: Value = serde_json::from_str(text).map_err(|_| Error::Storage)?;
        if v["type"] != KIND {
            return Err(Error::Unauthorized);
        }
        let account_id = match v.get("account_id") {
            None => None,
            Some(id) => Some(
                id.as_str()
                    .filter(|id| valid_account(id))
                    .ok_or(Error::Storage)?
                    .to_owned(),
            ),
        };
        Ok(Self { account_id })
    }
}

/// The account id travels in an HTTP header.
fn valid_account(id: &str) -> bool {
    (1..=256).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_graphic())
}

fn valid_secret(value: &str) -> bool {
    !value.is_empty() && value.len() <= 16384 && value.bytes().all(|c| c.is_ascii_graphic())
}

fn fill<const N: usize>(rng: &SystemRandom) -> Result<Zeroizing<[u8; N]>> {
    let mut bytes = Zeroizing::new([0u8; N]);
    rng.fill(&mut bytes[..]).map_err(|_| Error::Worker)?;
    Ok(bytes)
}

/// PKCE: 43 random bytes mapped onto the unreserved characters, S256 challenge.
fn pkce(rng: &SystemRandom) -> Result<(Zeroizing<String>, String)> {
    let verifier: Zeroizing<String> = Zeroizing::new(
        fill::<43>(rng)?
            .iter()
            .map(|b| PKCE_CHARS[*b as usize % PKCE_CHARS.len()] as char)
            .collect(),
    );
    let challenge = URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
    Ok((verifier, challenge))
}

pub(crate) fn http_client() -> Result<Client> {
    Client::builder()
        .redirect(Policy::none())
        .user_agent(USER_AGENT)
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

fn ok(status: u16) -> bool {
    (200..300).contains(&status)
}

/// Access token with `expires_in`, 3600 seconds when the server omits it.
fn access_token(reply: &Value, started: SystemTime) -> Result<AccessToken> {
    let access = reply["access_token"]
        .as_str()
        .filter(|s| valid_secret(s))
        .ok_or(Error::Protocol)?;
    let ttl = match reply.get("expires_in") {
        None | Some(Value::Null) => DEFAULT_EXPIRES_IN,
        Some(value) => value.as_u64().ok_or(Error::Protocol)?,
    };
    let expiry = started
        .checked_add(Duration::from_secs(ttl))
        .filter(|t| *t > SystemTime::now())
        .ok_or(Error::Protocol)?;
    AccessToken::new(access, Some(expiry))
}

/// The account id: from the id token first, then from the access token.
fn account_id(reply: &Value) -> Option<String> {
    ["id_token", "access_token"]
        .iter()
        .filter_map(|key| reply[*key].as_str())
        .find_map(id_token::account_id)
        .filter(|id| valid_account(id))
}

/// Why the last sign-in failed: step, HTTP status and OAuth error code.
/// Never tokens or codes.
#[derive(Clone, Default)]
pub struct OpenAiSignInReport(Arc<StdMutex<Option<String>>>);

impl OpenAiSignInReport {
    pub fn last_failure(&self) -> Option<String> {
        self.0.lock().ok()?.clone()
    }

    fn set(&self, detail: String) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(detail);
        }
    }
}

/// An error with the failed step for the report.
pub type SignInResult<T> = std::result::Result<T, (Error, String)>;

fn step<T>(result: Result<T>, what: &str) -> SignInResult<T> {
    result.map_err(|e| (e.clone(), format!("{what} · {e}")))
}

/// OAuth `error_description` of the token endpoint, shortened to plain ASCII.
/// The exchange carries no dictation, so this text cannot echo it.
pub(crate) fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(160)
        .collect()
}

fn description(body: &Value) -> String {
    let text = plain(body["error_description"].as_str().unwrap_or_default());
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
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        })
        .unwrap_or("–")
        .to_owned()
}

/// Exchanges an authorization code at `/oauth/token` and saves the login.
async fn exchange(
    issuer: &str,
    http: &Client,
    code: &str,
    redirect: &str,
    verifier: &str,
    store: impl RefreshStore,
) -> SignInResult<(OpenAiAccount, OpenAiSource)> {
    let started = SystemTime::now();
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", CLIENT_ID),
        ("code_verifier", verifier),
    ];
    let (status, reply) = step(
        send(http.post(format!("{issuer}{TOKEN}")).form(&form)).await,
        "token",
    )?;
    if !ok(status) {
        return Err((
            token_error(status, &reply),
            format!(
                "token · HTTP {status} · {}{}",
                code_of(&reply),
                description(&reply)
            ),
        ));
    }
    let access = step(access_token(&reply, started), "token · access_token")?;
    let refresh = reply["refresh_token"]
        .as_str()
        .filter(|s| valid_secret(s))
        .ok_or((Error::Protocol, "token · refresh_token missing".into()))?;
    let account = OpenAiAccount {
        account_id: account_id(&reply),
    };
    step(
        store
            .save_login(&account, refresh)
            .map_err(|_| Error::Storage),
        "store",
    )?;
    let mut source = step(
        OpenAiSource::at(issuer, &account, refresh.to_owned(), store),
        "store",
    )?;
    source.grant.get_mut().initial = Some(access);
    Ok((account, source))
}

/// Browser sign-in. Open `authorization_url()` in the system browser,
/// then await `finish`. Dropping the future closes the callback server.
pub struct OpenAiOAuth {
    issuer: String,
    http: Client,
    loopback: Loopback,
    verifier: Zeroizing<String>,
    challenge: String,
    state: String,
    report: OpenAiSignInReport,
}

impl OpenAiOAuth {
    /// Binds the callback server on port 1455, else 1457. The error carries the reason.
    pub async fn start() -> SignInResult<Self> {
        Self::start_at(ISSUER, Loopback::codex().await).await
    }

    async fn start_at(issuer: &str, loopback: SignInResult<Loopback>) -> SignInResult<Self> {
        let loopback = loopback?;
        let rng = SystemRandom::new();
        let (verifier, challenge) = step(pkce(&rng), "pkce")?;
        let state = URL_SAFE_NO_PAD.encode(&step(fill::<32>(&rng), "state")?[..]);
        Ok(Self {
            issuer: issuer.to_owned(),
            http: step(http_client(), "http")?,
            loopback,
            verifier,
            challenge,
            state,
            report: OpenAiSignInReport::default(),
        })
    }

    /// Records why `finish` failed. Take it before calling `finish`.
    pub fn diagnostics(&self) -> OpenAiSignInReport {
        self.report.clone()
    }

    /// The authorization URL with its parameters in a fixed order.
    pub fn authorization_url(&self) -> String {
        let mut url = reqwest::Url::parse(&format!("{}/oauth/authorize", self.issuer))
            .expect("issuer is a valid URL");
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", self.loopback.redirect_uri().as_str()),
            ("scope", SCOPES),
            ("code_challenge", self.challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("id_token_add_organizations", "true"),
            ("codex_cli_simplified_flow", "true"),
            ("state", self.state.as_str()),
            ("originator", ORIGINATOR),
        ]);
        url.into()
    }

    /// Waits for the browser, exchanges the code and saves the login.
    pub async fn finish(self, store: impl RefreshStore) -> Result<(OpenAiAccount, OpenAiSource)> {
        let report = self.report.clone();
        self.complete(store).await.map_err(|(error, detail)| {
            report.set(detail);
            error
        })
    }

    async fn complete(
        self,
        store: impl RefreshStore,
    ) -> SignInResult<(OpenAiAccount, OpenAiSource)> {
        let code = Zeroizing::new(self.loopback.wait(&self.state).await?);
        let redirect = self.loopback.redirect_uri();
        exchange(
            &self.issuer,
            &self.http,
            &code,
            &redirect,
            &self.verifier,
            store,
        )
        .await
    }
}

struct Grant {
    initial: Option<AccessToken>,
    refresh: Zeroizing<String>,
    account: OpenAiAccount,
    /// A rotated refresh token that could not be saved yet.
    unsaved: bool,
}

/// Renews access tokens for one account. Refreshes are serialized because every
/// successful refresh replaces the refresh token.
pub struct OpenAiSource {
    http: Client,
    endpoint: String,
    account_id: StdMutex<Option<String>>,
    grant: Mutex<Grant>,
    store: Box<dyn RefreshStore>,
}

impl OpenAiSource {
    pub fn new(account: &OpenAiAccount, refresh: String, store: impl RefreshStore) -> Result<Self> {
        Self::at(ISSUER, account, refresh, store)
    }

    fn at(
        issuer: &str,
        account: &OpenAiAccount,
        refresh: String,
        store: impl RefreshStore,
    ) -> Result<Self> {
        let refresh = Zeroizing::new(refresh);
        if !valid_secret(&refresh) {
            return Err(Error::Unauthorized);
        }
        if account
            .account_id
            .as_deref()
            .is_some_and(|id| !valid_account(id))
        {
            return Err(Error::Storage);
        }
        Ok(Self {
            http: http_client()?,
            endpoint: format!("{issuer}{TOKEN}"),
            account_id: StdMutex::new(account.account_id.clone()),
            grant: Mutex::new(Grant {
                initial: None,
                refresh,
                account: account.clone(),
                unsaved: false,
            }),
            store: Box::new(store),
        })
    }
}

#[async_trait]
impl TokenSource for OpenAiSource {
    fn chatgpt(&self) -> bool {
        true
    }

    fn account_id(&self) -> Option<String> {
        self.account_id.lock().ok()?.clone()
    }

    async fn fresh(&self) -> Result<AccessToken> {
        let mut grant = self.grant.lock().await;
        if let Some(first) = grant.initial.take().filter(AccessToken::usable) {
            return Ok(first);
        }
        if grant.unsaved {
            self.store
                .save_login(&grant.account, &grant.refresh)
                .map_err(|_| Error::Storage)?;
            grant.unsaved = false;
        }
        let started = SystemTime::now();
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", grant.refresh.as_str()),
            ("client_id", CLIENT_ID),
        ];
        let (status, reply) = send(self.http.post(&self.endpoint).form(&form)).await?;
        if !ok(status) {
            return Err(token_error(status, &reply));
        }
        // Keep the previous account id when the new tokens carry none.
        let account = OpenAiAccount {
            account_id: account_id(&reply).or_else(|| grant.account.account_id.clone()),
        };
        // Keep a rotated token even if another field is invalid: the old one is spent.
        // No await point between receiving the response and committing the grant.
        let rotated = match reply.get("refresh_token") {
            Some(new) => {
                let new = new
                    .as_str()
                    .filter(|s| valid_secret(s))
                    .ok_or(Error::Protocol)?;
                (new != grant.refresh.as_str()).then(|| new.to_owned())
            }
            None => None,
        };
        let moved = account != grant.account;
        if rotated.is_some() || moved {
            if let Some(new) = rotated {
                grant.refresh = Zeroizing::new(new);
            }
            grant.account = account.clone();
            if let Ok(mut id) = self.account_id.lock() {
                id.clone_from(&account.account_id);
            }
            let saved = if moved {
                self.store.save_login(&account, &grant.refresh)
            } else {
                self.store.save(&grant.refresh)
            };
            if saved.is_err() {
                grant.unsaved = true;
                return Err(Error::Storage);
            }
        }
        access_token(&reply, started)
    }
}

/// Revokes the refresh token on sign-out. An empty 200
/// counts as success, also for a token that is already invalid. Retries transient
/// failures. Clear local tokens in any case and tell the user if this returns an error.
pub async fn revoke(refresh: &str) -> Result<()> {
    revoke_at(ISSUER, refresh, Duration::from_millis(500)).await
}

async fn revoke_at(issuer: &str, refresh: &str, pause: Duration) -> Result<()> {
    let http = http_client()?;
    let mut last = Error::Transport;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(pause * attempt).await;
        }
        let request = http.post(format!("{issuer}{REVOKE}")).form(&[
            ("token", refresh),
            ("token_type_hint", "refresh_token"),
            ("client_id", CLIENT_ID),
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
