//! Manual OAuth authorization and refresh for Anthropic Voice.
use crate::{AccessToken, TokenSource};
use reqwest::{redirect::Policy, Client};
use serde_json::{json, Value};
use sona_core::{async_trait, Error, Result};
use std::time::{Duration, SystemTime};
use tokio::sync::Mutex;
use zeroize::{Zeroize, Zeroizing};

const TOKEN_URL: &str = "https://console.anthropic.com/v1/oauth/token";
const MAX_BODY: usize = 64 * 1024;

/// Per-profile secure storage implemented by the platform. Android hosts can
/// wrap a Keystore-backed encrypted blob here. Never log the payload.
/// read returns None only for a missing entry. delete must be idempotent.
pub trait SecureStorage: Send + Sync + 'static {
    fn read(&self) -> Result<Option<Vec<u8>>>;
    fn write(&self, payload: &[u8]) -> Result<()>;
    fn delete(&self) -> Result<()>;
}

/// Synchronous, atomic save of a replacement refresh token. Keep this operation
/// short. On failure the source retries the save before any further exchange.
pub trait RefreshStore: Send + Sync + 'static {
    fn save(&self, refresh_token: &str) -> Result<()>;
    /// Also invoked on unchanged grants so hosts can track access expiry.
    fn issued(&self, refresh: &str, _expiry: Option<SystemTime>, rotated: bool) -> Result<()> {
        if rotated {
            self.save(refresh)
        } else {
            Ok(())
        }
    }
}

struct Grant {
    initial: Option<AccessToken>,
    refresh: Zeroizing<String>,
    dirty: bool,
    expiry: Option<SystemTime>,
}

impl Grant {
    fn persist(&mut self, store: &dyn RefreshStore) -> Result<()> {
        if self.dirty {
            store
                .issued(&self.refresh, self.expiry, true)
                .map_err(|_| Error::Storage)?;
            self.dirty = false;
        }
        Ok(())
    }
}

/// One instance per account. The provider owns scheduling and access-token caching.
pub struct OAuthSource {
    client: Client,
    client_id: String,
    grant: Mutex<Grant>,
    store: Box<dyn RefreshStore>,
    endpoint: String,
}

fn valid(value: &str) -> bool {
    !value.is_empty() && value.len() <= 16384 && value.bytes().all(|c| c.is_ascii_graphic())
}

impl OAuthSource {
    pub fn new(client_id: String, refresh: String, store: impl RefreshStore) -> Result<Self> {
        let refresh = Zeroizing::new(refresh);
        if !valid(&client_id) || !valid(&refresh) {
            return Err(Error::Unauthorized);
        }
        let client = http_client()?;
        Ok(Self {
            client,
            client_id,
            store: Box::new(store),
            grant: Mutex::new(Grant {
                initial: None,
                refresh,
                dirty: false,
                expiry: None,
            }),
            endpoint: TOKEN_URL.into(),
        })
    }

    async fn exchange(&self, refresh: &str) -> Result<Value> {
        post(&self.client, &self.endpoint, json!({"grant_type":"refresh_token","client_id":self.client_id,"refresh_token":refresh})).await
    }
}

fn http_client() -> Result<Client> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(7))
        .build()
        .map_err(|_| Error::Transport)
}

async fn post(client: &Client, endpoint: &str, payload: Value) -> Result<Value> {
    let mut response = client
        .post(endpoint)
        .json(&payload)
        .send()
        .await
        .map_err(network_error)?;
    match response.status().as_u16() {
        200 => (),
        408 => return Err(Error::Timeout),
        code @ (429 | 500..=599) => return Err(Error::Rejected(code)),
        _ => return Err(Error::Unauthorized),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err(Error::Service);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Service)
}

fn network_error(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else {
        Error::Transport
    }
}

#[async_trait]
impl TokenSource for OAuthSource {
    async fn fresh(&self) -> Result<AccessToken> {
        let mut grant = self.grant.lock().await;
        if let Some(first) = grant.initial.take().filter(|t| {
            t.expires_at()
                .is_some_and(|e| e > SystemTime::now() + Duration::from_secs(30))
        }) {
            return Ok(first);
        }
        grant.persist(self.store.as_ref())?;
        let started = SystemTime::now();
        let reply = self.exchange(&grant.refresh).await?;
        let token = access_token(&reply, started);
        grant.expiry = token.as_ref().ok().and_then(AccessToken::expires_at);
        // Never lose a rotation because another response field is invalid.
        // No await point between receiving the response and committing the grant.
        if let Some(new) = reply.get("refresh_token") {
            let new = new.as_str().filter(|s| valid(s)).ok_or(Error::Service)?;
            if new != grant.refresh.as_str() {
                grant.refresh = Zeroizing::new(new.to_owned());
                grant.dirty = true;
                grant.persist(self.store.as_ref())?;
                return token;
            }
        }
        if token.is_ok() {
            self.store
                .issued(&grant.refresh, grant.expiry, false)
                .map_err(|_| Error::Storage)?;
        }
        token
    }
}

fn access_token(reply: &Value, started: SystemTime) -> Result<AccessToken> {
    if reply
        .get("token_type")
        .is_some_and(|t| !t.as_str().is_some_and(|s| s.eq_ignore_ascii_case("bearer")))
    {
        return Err(Error::Service);
    }
    let access = reply["access_token"]
        .as_str()
        .filter(|s| valid(s))
        .ok_or(Error::Service)?;
    let ttl = reply["expires_in"].as_u64().ok_or(Error::Service)?;
    let expiry = started
        .checked_add(Duration::from_secs(ttl))
        .filter(|t| *t > SystemTime::now())
        .ok_or(Error::Service)?;
    AccessToken::new(access, Some(expiry))
}

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};

const CALLBACK: &str = "https://console.anthropic.com/oauth/code/callback";

/// A single browser login. Never serialize or log the verifier.
pub struct AnthropicOAuth {
    verifier: String,
    state: String,
}

impl Drop for AnthropicOAuth {
    fn drop(&mut self) {
        self.verifier.zeroize();
    }
}

impl AnthropicOAuth {
    pub const CLIENT_ID: &'static str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";

    pub fn start() -> Result<Self> {
        let rng = SystemRandom::new();
        let mut bytes = Zeroizing::new([0u8; 96]);
        rng.fill(&mut bytes[..]).map_err(|_| Error::Worker)?;
        Ok(Self {
            verifier: URL_SAFE_NO_PAD.encode(&bytes[..64]),
            state: URL_SAFE_NO_PAD.encode(&bytes[64..]),
        })
    }

    pub fn authorization_url(&self) -> String {
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, self.verifier.as_bytes()));
        let mut url =
            reqwest::Url::parse("https://claude.ai/oauth/authorize").expect("constant URL");
        url.query_pairs_mut().extend_pairs([
            ("code", "true"),
            ("client_id", Self::CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", CALLBACK),
            ("scope", "user:profile user:inference"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &self.state),
        ]);
        url.into()
    }

    /// Accept the short code or code#state from the manual callback.
    pub async fn finish(self, input: &str, store: &dyn RefreshStore) -> Result<AccessToken> {
        self.exchange_code(input, store, TOKEN_URL).await
    }

    async fn exchange_code(
        &self,
        input: &str,
        store: &dyn RefreshStore,
        endpoint: &str,
    ) -> Result<AccessToken> {
        let (token, refresh) = self.redeem(input, endpoint).await?;
        store.issued(&refresh, token.expires_at(), true)?;
        Ok(token)
    }

    /// Initialize a renewable provider before committing a replacement grant.
    pub async fn finish_source(self, input: &str, store: impl RefreshStore) -> Result<OAuthSource> {
        self.source_at(input, store, TOKEN_URL).await
    }

    async fn source_at(
        self,
        input: &str,
        store: impl RefreshStore,
        endpoint: &str,
    ) -> Result<OAuthSource> {
        let (token, refresh) = self.redeem(input, endpoint).await?;
        let mut source = OAuthSource::new(Self::CLIENT_ID.into(), refresh.to_string(), store)?;
        source.store.issued(&refresh, token.expires_at(), true)?;
        source.grant.get_mut().initial = Some(token);
        Ok(source)
    }

    async fn redeem(
        &self,
        input: &str,
        endpoint: &str,
    ) -> Result<(AccessToken, Zeroizing<String>)> {
        let input = input.trim();
        let (code, state) = input.split_once('#').unwrap_or((input, &self.state));
        if state != self.state || !valid(code) || code.contains("://") {
            return Err(Error::Unauthorized);
        }
        let started = SystemTime::now();
        let reply = post(
            &http_client()?,
            endpoint,
            json!({
                "grant_type":"authorization_code","code":code,"state":state,
                "redirect_uri":CALLBACK,"client_id":Self::CLIENT_ID,"code_verifier":self.verifier
            }),
        )
        .await?;
        let token = access_token(&reply, started)?;
        let refresh = reply["refresh_token"]
            .as_str()
            .filter(|s| valid(s))
            .ok_or(Error::Service)?;
        Ok((token, Zeroizing::new(refresh.to_owned())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex as StdMutex};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[derive(Default, Clone)]
    struct Saved(Arc<StdMutex<Vec<String>>>);
    impl RefreshStore for Saved {
        fn save(&self, t: &str) -> Result<()> {
            self.0.lock().unwrap().push(t.to_owned());
            Ok(())
        }
    }

    async fn mock(
        store: impl RefreshStore,
        responses: Vec<(u16, Value)>,
    ) -> (OAuthSource, tokio::task::JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut src = OAuthSource::new("client".into(), "first".into(), store).unwrap();
        src.endpoint = format!("http://{}/token", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let mut requests = vec![];
            for (status, body) in responses {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![];
                loop {
                    buf.push(socket.read_u8().await.unwrap());
                    if buf.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let headers = String::from_utf8(buf).unwrap().to_lowercase();
                assert!(headers.starts_with("post /token "));
                let len = headers
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut data = vec![0; len];
                socket.read_exact(&mut data).await.unwrap();
                requests.push(serde_json::from_slice(&data).unwrap());
                let response=format!("HTTP/1.1 {status} mock\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.to_string().len());
                socket.write_all(response.as_bytes()).await.unwrap();
            }
            requests
        });
        (src, task)
    }

    #[tokio::test]
    async fn rotates_and_preserves_when_omitted() {
        let saved = Saved::default();
        let ok = json!({"access_token":"access","expires_in":3600});
        let (src, task) = mock(
            saved.clone(),
            vec![
                (
                    200,
                    json!({"access_token":"one","expires_in":3600,"refresh_token":"second"}),
                ),
                (200, ok.clone()),
                (200, ok),
            ],
        )
        .await;
        assert_eq!(src.fresh().await.unwrap().header, "Bearer one");
        for _ in 0..2 {
            assert_eq!(src.fresh().await.unwrap().header, "Bearer access");
        }
        let requests = task.await.unwrap();
        assert_eq!(
            requests[0],
            json!({"grant_type":"refresh_token","client_id":"client","refresh_token":"first"})
        );
        for req in &requests[1..] {
            assert_eq!(req["refresh_token"], "second");
        }
        assert_eq!(*saved.0.lock().unwrap(), ["second"]);
    }

    #[tokio::test]
    async fn failed_commit_blocks_exchange() {
        struct Broken;
        impl RefreshStore for Broken {
            fn save(&self, _: &str) -> Result<()> {
                Err(Error::Worker)
            }
        }
        let (src, task) = mock(
            Broken,
            vec![(
                200,
                json!({"access_token":"one","expires_in":3600,"refresh_token":"second"}),
            )],
        )
        .await;
        assert!(matches!(src.fresh().await, Err(Error::Storage)));
        task.await.unwrap();
        assert!(matches!(src.fresh().await, Err(Error::Storage)));
    }

    #[tokio::test]
    async fn invalid_grant_and_retryable_errors() {
        for (code, err) in [
            (400, Error::Unauthorized),
            (401, Error::Unauthorized),
            (429, Error::Rejected(429)),
            (503, Error::Rejected(503)),
            (302, Error::Unauthorized),
        ] {
            let (src, task) = mock(
                Saved::default(),
                vec![(code, json!({"error":"invalid_grant"}))],
            )
            .await;
            assert_eq!(src.fresh().await.err(), Some(err));
            task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn malformed_success_never_issues_access() {
        for body in [
            json!({"access_token":"a"}),
            json!({"expires_in":10}),
            json!({"access_token":"x","expires_in":0}),
            json!({"access_token":"x","expires_in":10,"token_type":"Basic"}),
        ] {
            let (src, task) = mock(Saved::default(), vec![(200, body)]).await;
            assert!(matches!(src.fresh().await, Err(Error::Service)));
            task.await.unwrap();
        }
    }

    #[test]
    fn login_url_keeps_verifier_private() {
        let mut login = AnthropicOAuth::start().unwrap();
        assert_ne!(login.state, AnthropicOAuth::start().unwrap().state);
        // RFC 7636 appendix B
        login.verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into();
        let url = reqwest::Url::parse(&login.authorization_url()).unwrap();
        assert!(!url.as_str().contains(&login.verifier));
        assert_eq!(url.host_str(), Some("claude.ai"));
        let fields = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(
            fields["code_challenge"],
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(fields["code_challenge_method"], "S256");
        assert_eq!(fields["state"], login.state);
        assert_eq!(fields["redirect_uri"], CALLBACK);
        assert_eq!(fields["client_id"], AnthropicOAuth::CLIENT_ID);
        assert_eq!(fields["scope"], "user:profile user:inference");
    }

    #[tokio::test]
    async fn browser_source_reuses_initial_access() {
        let (mock_src, task) = mock(
            Saved::default(),
            vec![(
                200,
                json!({"access_token":"initial","refresh_token":"renew","expires_in":3600}),
            )],
        )
        .await;
        let src = AnthropicOAuth::start()
            .unwrap()
            .source_at("short", Saved::default(), &mock_src.endpoint)
            .await
            .unwrap();
        assert_eq!(src.fresh().await.unwrap().header, "Bearer initial");
        assert_eq!(task.await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn manual_login_with_and_without_state() {
        for with_state in [true, false] {
            let login = AnthropicOAuth::start().unwrap();
            let code = if with_state {
                format!("short#{}", login.state)
            } else {
                " short ".into()
            };
            let saved = Saved::default();
            let (src, task) = mock(
                Saved::default(),
                vec![(
                    200,
                    json!({"access_token":"access","refresh_token":"refresh","expires_in":3600}),
                )],
            )
            .await;
            let token = login
                .exchange_code(&code, &saved, &src.endpoint)
                .await
                .unwrap();
            assert_eq!(token.header, "Bearer access");
            assert_eq!(*saved.0.lock().unwrap(), ["refresh"]);
            let req = task.await.unwrap();
            assert_eq!(
                req[0],
                json!({"grant_type":"authorization_code","code":"short","state":login.state,"client_id":AnthropicOAuth::CLIENT_ID,"redirect_uri":CALLBACK,"code_verifier":login.verifier})
            );
        }
    }

    #[tokio::test]
    async fn bad_input_rejected_before_exchange() {
        for input in ["", "code#wrong", "code#", "a b", "https://invalid/"] {
            let login = AnthropicOAuth::start().unwrap();
            assert!(matches!(
                login
                    .exchange_code(input, &Saved::default(), "invalid")
                    .await,
                Err(Error::Unauthorized)
            ));
        }
    }

    #[tokio::test]
    async fn failed_login_does_not_replace_credentials() {
        for response in [
            (400, json!({"error":"invalid_grant"})),
            (200, json!({"access_token":"a","expires_in":3600})),
            (200, json!({"refresh_token":"r"})),
        ] {
            let saved = Saved::default();
            let (src, task) = mock(Saved::default(), vec![response]).await;
            assert!(AnthropicOAuth::start()
                .unwrap()
                .exchange_code("short", &saved, &src.endpoint)
                .await
                .is_err());
            assert!(saved.0.lock().unwrap().is_empty());
            task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn login_rotation_and_local_logout_keep_access_tokens_out_of_storage() {
        #[derive(Clone, Default)]
        struct TestStore(Arc<StdMutex<Option<Vec<u8>>>>);
        impl SecureStorage for TestStore {
            fn read(&self) -> Result<Option<Vec<u8>>> {
                Ok(self.0.lock().unwrap().clone())
            }
            fn write(&self, data: &[u8]) -> Result<()> {
                *self.0.lock().unwrap() = Some(data.to_vec());
                Ok(())
            }
            fn delete(&self) -> Result<()> {
                self.0.lock().unwrap().take();
                Ok(())
            }
        }
        impl RefreshStore for TestStore {
            fn save(&self, t: &str) -> Result<()> {
                self.write(t.as_bytes())
            }
            fn issued(&self, t: &str, expiry: Option<SystemTime>, _: bool) -> Result<()> {
                assert!(expiry.unwrap() > SystemTime::now());
                self.save(t)
            }
        }
        let store = TestStore::default();
        let (mut src, server) = mock(
            store.clone(),
            vec![
                (
                    200,
                    json!({"access_token":"access1","refresh_token":"first","expires_in":3600}),
                ),
                (
                    200,
                    json!({"access_token":"access2","refresh_token":"second","expires_in":3600}),
                ),
                (200, json!({"access_token":"access3","expires_in":3600})),
            ],
        )
        .await;
        let login = AnthropicOAuth::start().unwrap();
        login
            .exchange_code("manual", &store, &src.endpoint)
            .await
            .unwrap();
        let persisted = store.read().unwrap().unwrap();
        assert_eq!(persisted, b"first");
        let endpoint = src.endpoint;
        src = OAuthSource::new(
            AnthropicOAuth::CLIENT_ID.into(),
            String::from_utf8(persisted).unwrap(),
            store.clone(),
        )
        .unwrap();
        src.endpoint = endpoint;
        for _ in 0..2 {
            src.fresh().await.unwrap();
            assert_eq!(store.read().unwrap().unwrap(), b"second");
        }
        let reqs = server.await.unwrap();
        assert_eq!(reqs[1]["refresh_token"], "first");
        assert_eq!(reqs[2]["refresh_token"], "second");
        drop(src);
        store.delete().unwrap();
        assert!(store.read().unwrap().is_none());
    }
}
