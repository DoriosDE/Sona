use super::*;
use crate::testserver::{json as reply, serve, Seen};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::{io::AsyncReadExt, io::AsyncWriteExt, net::TcpStream};

/// Records every save: `refresh` or `login <account_id|-> <refresh>`.
#[derive(Default, Clone)]
struct Saved(Arc<StdMutex<Vec<String>>>);

impl RefreshStore for Saved {
    fn save(&self, refresh_token: &str) -> Result<()> {
        self.0.lock().unwrap().push(refresh_token.to_owned());
        Ok(())
    }

    fn save_login(&self, account: &OpenAiAccount, refresh_token: &str) -> Result<()> {
        let id = account.account_id.as_deref().unwrap_or("-");
        self.0
            .lock()
            .unwrap()
            .push(format!("login {id} {refresh_token}"));
        Ok(())
    }
}

impl Saved {
    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// Unsigned JWT with the given claims; only the payload is decoded.
fn jwt(claims: Value) -> String {
    format!("e30.{}.sig", URL_SAFE_NO_PAD.encode(claims.to_string()))
}

fn tokens(id_token: Value, access: Value) -> Value {
    json!({
        "id_token": jwt(id_token),
        "access_token": jwt(access),
        "refresh_token": "refresh-1",
        "expires_in": 600,
    })
}

/// Plays the browser: sends one request to the loopback listener.
async fn browser(redirect_uri: &str, target: &str) -> String {
    let port = reqwest::Url::parse(redirect_uri).unwrap().port().unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(format!("GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut page = String::new();
    s.read_to_string(&mut page).await.unwrap();
    page
}

async fn sign_in(base: &str) -> OpenAiOAuth {
    OpenAiOAuth::start_at(base, Loopback::open(0, 0).await)
        .await
        .unwrap()
}

fn query(url: &str) -> Vec<(String, String)> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

#[tokio::test]
async fn authorization_url_has_the_fixed_parameters() {
    let oauth = sign_in(ISSUER).await;
    let url = oauth.authorization_url();
    let redirect = oauth.loopback.redirect_uri();
    assert!(redirect.starts_with("http://localhost:") && redirect.ends_with("/auth/callback"));
    let q = query(&url);
    let keys: Vec<_> = q.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        keys,
        [
            "response_type",
            "client_id",
            "redirect_uri",
            "scope",
            "code_challenge",
            "code_challenge_method",
            "id_token_add_organizations",
            "codex_cli_simplified_flow",
            "state",
            "originator",
        ]
    );
    let value = |k: &str| q.iter().find(|(key, _)| key == k).unwrap().1.clone();
    assert!(url.starts_with("https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_EMoamEEZ73f0CkXaXp7hrann&redirect_uri=http%3A%2F%2Flocalhost%3A"));
    assert!(url.contains("&scope=openid+profile+email+offline_access&"));
    assert!(url.ends_with("&originator=sona"));
    assert_eq!(value("redirect_uri"), redirect);
    assert_eq!(value("code_challenge_method"), "S256");
    assert_eq!(value("id_token_add_organizations"), "true");
    assert_eq!(value("codex_cli_simplified_flow"), "true");
    assert_eq!(value("state").len(), 43);
    // PKCE: 43 unreserved characters, challenge = base64url(SHA-256(verifier)).
    assert_eq!(oauth.verifier.len(), 43);
    assert!(oauth.verifier.bytes().all(|b| PKCE_CHARS.contains(&b)));
    let digest = digest::digest(&digest::SHA256, oauth.verifier.as_bytes());
    assert_eq!(
        value("code_challenge"),
        URL_SAFE_NO_PAD.encode(digest.as_ref())
    );
}

#[tokio::test]
async fn browser_sign_in_exchanges_the_code_and_saves_the_login() {
    let (base, task) = serve(vec![reply(
        200,
        tokens(
            json!({"https://api.openai.com/auth": {"chatgpt_account_id": "acc-1"}}),
            json!({}),
        ),
    )])
    .await;
    let oauth = sign_in(&base).await;
    let redirect = oauth.loopback.redirect_uri();
    let state = oauth.state.clone();
    let verifier = oauth.verifier.to_string();
    let store = Saved::default();
    let finish = tokio::spawn(oauth.finish(store.clone()));
    assert!(browser(&redirect, "/").await.starts_with("HTTP/1.1 404"));
    assert!(browser(&redirect, "/cancel")
        .await
        .starts_with("HTTP/1.1 404"));
    let page = browser(&redirect, &format!("/auth/callback?code=abc&state={state}")).await;
    assert!(page.starts_with("HTTP/1.1 200"));
    let (account, source) = finish.await.unwrap().ok().unwrap();
    assert_eq!(account.account_id.as_deref(), Some("acc-1"));
    assert!(source.chatgpt());
    assert_eq!(source.account_id().as_deref(), Some("acc-1"));
    assert_eq!(store.all(), ["login acc-1 refresh-1"]);
    let access = tokens(json!({}), json!({}))["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        source.fresh().await.unwrap().header,
        format!("Bearer {access}")
    );

    let seen: Vec<Seen> = task.await.unwrap();
    assert!(seen[0].line.starts_with("POST /oauth/token "));
    assert!(seen[0]
        .head
        .contains(&format!("user-agent: sona/{}", env!("CARGO_PKG_VERSION"))));
    let order: Vec<_> = query(&format!("http://x/?{}", seen[0].body))
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        order,
        [
            "grant_type",
            "code",
            "redirect_uri",
            "client_id",
            "code_verifier"
        ]
    );
    assert_eq!(seen[0].form("grant_type").unwrap(), "authorization_code");
    assert_eq!(seen[0].form("code").unwrap(), "abc");
    assert_eq!(seen[0].form("redirect_uri").unwrap(), redirect);
    assert_eq!(seen[0].form("client_id").unwrap(), CLIENT_ID);
    assert_eq!(seen[0].form("code_verifier").unwrap(), verifier);
}

#[tokio::test]
async fn callback_errors_end_the_sign_in() {
    for (target, expected) in [
        ("/auth/callback?code=abc&state=wrong", "Invalid OAuth state"),
        ("/auth/callback?state=STATE", "Missing authorization code"),
        (
            "/auth/callback?error=access_denied&error_description=User+cancelled",
            "User cancelled",
        ),
        ("/auth/callback?error=access_denied", "access_denied"),
    ] {
        let oauth = sign_in("http://127.0.0.1:9").await;
        let redirect = oauth.loopback.redirect_uri();
        let target = target.replace("STATE", &oauth.state);
        let report = oauth.diagnostics();
        let finish = tokio::spawn(oauth.finish(Saved::default()));
        let page = browser(&redirect, &target).await;
        assert!(page.starts_with("HTTP/1.1 400"), "{target}: {page}");
        assert!(finish.await.unwrap().is_err());
        let failure = report.last_failure().unwrap();
        assert!(failure.contains(expected), "{target}: {failure}");
    }
}

#[tokio::test]
async fn account_id_falls_back_to_organizations_and_the_access_token() {
    let org = tokens(json!({"organizations": [{"id": "org-1"}]}), json!({}));
    assert_eq!(account_id(&org).as_deref(), Some("org-1"));
    let access = tokens(json!({}), json!({"chatgpt_account_id": "acc-2"}));
    assert_eq!(account_id(&access).as_deref(), Some("acc-2"));
    assert_eq!(account_id(&tokens(json!({}), json!({}))), None);
}

#[tokio::test]
async fn sign_in_without_account_id_still_succeeds() {
    let (base, _task) = serve(vec![reply(200, tokens(json!({}), json!({})))]).await;
    let oauth = sign_in(&base).await;
    let redirect = oauth.loopback.redirect_uri();
    let state = oauth.state.clone();
    let store = Saved::default();
    let finish = tokio::spawn(oauth.finish(store.clone()));
    browser(&redirect, &format!("/auth/callback?code=abc&state={state}")).await;
    let (account, source) = finish.await.unwrap().ok().unwrap();
    assert_eq!(account.account_id, None);
    assert!(source.chatgpt());
    assert_eq!(store.all(), ["login - refresh-1"]);
}

#[tokio::test]
async fn token_error_reports_status_code_and_description() {
    let (base, _task) = serve(vec![reply(
        400,
        json!({"error": "invalid_grant", "error_description": "Code expired"}),
    )])
    .await;
    let oauth = sign_in(&base).await;
    let redirect = oauth.loopback.redirect_uri();
    let state = oauth.state.clone();
    let report = oauth.diagnostics();
    let finish = tokio::spawn(oauth.finish(Saved::default()));
    browser(&redirect, &format!("/auth/callback?code=abc&state={state}")).await;
    assert_eq!(finish.await.unwrap().err(), Some(Error::Unauthorized));
    assert_eq!(
        report.last_failure().unwrap(),
        "token · HTTP 400 · invalid_grant · Code expired"
    );
}

#[tokio::test]
async fn refresh_sends_no_scope_and_keeps_or_updates_the_account_id() {
    let (base, task) = serve(vec![
        // No account id in the new tokens: the old one stays, only the token is saved.
        reply(
            200,
            json!({"access_token": "a1", "refresh_token": "refresh-2"}),
        ),
        // A new account id: saved together with the token.
        reply(
            200,
            json!({"access_token": jwt(json!({"chatgpt_account_id": "acc-new"})),
                   "refresh_token": "refresh-3", "expires_in": 60}),
        ),
    ])
    .await;
    let store = Saved::default();
    let account = OpenAiAccount {
        account_id: Some("acc-old".into()),
    };
    let source = OpenAiSource::at(&base, &account, "refresh-1".into(), store.clone()).unwrap();
    let first = source.fresh().await.unwrap();
    assert_eq!(first.header, "Bearer a1");
    assert_eq!(source.account_id().as_deref(), Some("acc-old"));
    source.fresh().await.unwrap();
    assert_eq!(source.account_id().as_deref(), Some("acc-new"));
    assert_eq!(store.all(), ["refresh-2", "login acc-new refresh-3"]);

    let seen = task.await.unwrap();
    for (request, refresh) in seen.iter().zip(["refresh-1", "refresh-2"]) {
        assert!(request.line.starts_with("POST /oauth/token "));
        let keys: Vec<_> = query(&format!("http://x/?{}", request.body))
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(keys, ["grant_type", "refresh_token", "client_id"]);
        assert_eq!(request.form("refresh_token").unwrap(), refresh);
    }
}

#[test]
fn account_json_round_trips_and_rejects_old_registrations() {
    for account in [
        OpenAiAccount::default(),
        OpenAiAccount {
            account_id: Some("acc-1".into()),
        },
    ] {
        assert_eq!(
            OpenAiAccount::from_json(&account.to_json()).unwrap(),
            account
        );
    }
    let old = r#"{"client_id":"app_x","subject":"user-1"}"#;
    assert_eq!(
        OpenAiAccount::from_json(old).unwrap_err(),
        Error::Unauthorized
    );
    assert_eq!(OpenAiAccount::from_json("{").unwrap_err(), Error::Storage);
}
