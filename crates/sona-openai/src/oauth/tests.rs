use super::*;
use crate::{
    id_token::testkey,
    testserver::{json as reply, serve, text, Seen},
};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::{io::AsyncReadExt, io::AsyncWriteExt, net::TcpStream};

#[derive(Default, Clone)]
struct Saved(Arc<StdMutex<Vec<String>>>);
impl RefreshStore for Saved {
    fn save(&self, t: &str) -> Result<()> {
        self.0.lock().unwrap().push(t.to_owned());
        Ok(())
    }
}
impl Saved {
    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

const HOST: &str = "urn:uuid:3f2504e0-4f89-41d3-9a0c-0305e82c3301";

fn query(url: &str) -> std::collections::HashMap<String, String> {
    reqwest::Url::parse(url)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

/// Plays the browser: follows the redirect to the loopback listener.
async fn redirect(redirect_uri: &str, params: &str) -> String {
    let url = reqwest::Url::parse(redirect_uri).unwrap();
    let host = format!("127.0.0.1:{}", url.port().unwrap());
    let mut s = TcpStream::connect(&host).await.unwrap();
    s.write_all(
        format!(
            "GET {}?{params} HTTP/1.1\r\nHost: {host}\r\n\r\n",
            url.path()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    out
}

fn grant(client: &str, nonce: &str, sub: &str, scope: &str) -> Value {
    json!({"access_token":"at-1","refresh_token":"rt-1","expires_in":3600,"token_type":"Bearer",
        "scope": scope, "id_token": testkey::sign(&testkey::claims(client, nonce, sub))})
}

thread_local! {
    static LAST: std::cell::RefCell<Option<SignInReport>> = const { std::cell::RefCell::new(None) };
}

fn last_failure() -> String {
    LAST.with(|l| l.borrow().as_ref().and_then(SignInReport::last_failure))
        .unwrap_or_default()
}

const FULL: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[tokio::test]
async fn first_sign_in_registers_redeems_and_saves_the_refresh_token() {
    let oauth = OpenAiOAuth::start_at("https://auth.openai.com", HOST, None)
        .await
        .unwrap();
    let url = oauth.authorization_url();
    assert!(url.starts_with("https://auth.openai.com/api/accounts/authorize?"));
    let q = query(&url);
    assert_eq!(q["client_id"], "dynamic_agent_client");
    assert_eq!(q["agent_name_hint"], "Sona");
    assert_eq!(q["ext_agent_host_id"], HOST);
    assert_eq!(q["scope"], FULL);
    assert_eq!(q["resource"], "https://api.openai.com/v1");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["response_type"], "code");
    assert!(
        q["redirect_uri"].starts_with("http://127.0.0.1:")
            && q["redirect_uri"].ends_with("/auth/callback")
    );

    // Point the issuer at a mock for the code exchange.
    let (mock, task) = serve(vec![
        reply(200, grant("oaiapp_new", &q["nonce"], "user-1", FULL)),
        reply(200, testkey::jwks()),
    ])
    .await;
    let mut oauth = oauth;
    oauth.issuer = mock;
    let store = Saved::default();
    let browser = tokio::spawn({
        let (uri, state) = (q["redirect_uri"].clone(), q["state"].clone());
        async move {
            redirect(
                &uri,
                &format!("code=c-1&state={state}&client_id=oaiapp_new"),
            )
            .await
        }
    });
    let (account, source) = oauth.finish(store.clone()).await.unwrap();
    assert!(browser.await.unwrap().contains("angemeldet"));
    assert_eq!(
        account,
        OpenAiAccount {
            client_id: "oaiapp_new".into(),
            subject: "user-1".into()
        }
    );
    assert_eq!(store.all(), ["rt-1"]);
    let seen: Vec<Seen> = task.await.unwrap();
    assert!(seen[0].line.starts_with("POST /api/accounts/oauth/token "));
    assert_eq!(seen[0].form("grant_type").unwrap(), "authorization_code");
    assert_eq!(seen[0].form("client_id").unwrap(), "oaiapp_new");
    assert_eq!(seen[0].form("code").unwrap(), "c-1");
    assert_eq!(seen[0].form("redirect_uri").unwrap(), q["redirect_uri"]);
    assert_eq!(
        seen[0].form("resource").unwrap(),
        "https://api.openai.com/v1"
    );
    let verifier = seen[0].form("code_verifier").unwrap();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes())),
        q["code_challenge"]
    );
    assert!(seen[1].line.starts_with("GET /.well-known/jwks.json "));
    // The first access token is handed out without another request.
    let token = source.fresh().await.unwrap();
    assert!(token.usable());
    assert_eq!(
        OpenAiAccount::from_json(&account.to_json()).unwrap(),
        account
    );
}

async fn signed_in_flow(
    previous: Option<OpenAiAccount>,
    callback: &str,
    replies: impl FnOnce(&str) -> Vec<crate::testserver::Reply>,
) -> (
    Result<(OpenAiAccount, OpenAiSource)>,
    Saved,
    Vec<Seen>,
    String,
) {
    let mut oauth = OpenAiOAuth::start_at("http://unused", HOST, previous)
        .await
        .unwrap();
    let url = oauth.authorization_url();
    let q = query(&url);
    let (mock, task) = serve(replies(&q["nonce"])).await;
    oauth.issuer = mock;
    let store = Saved::default();
    LAST.with(|l| *l.borrow_mut() = Some(oauth.diagnostics()));
    let browser = tokio::spawn({
        let (uri, params) = (
            q["redirect_uri"].clone(),
            format!("{callback}&state={}", q["state"]),
        );
        async move { redirect(&uri, &params).await }
    });
    let result = oauth.finish(store.clone()).await;
    browser.await.unwrap();
    let seen = task.await.unwrap();
    (result, store, seen, url)
}

#[tokio::test]
async fn missing_plan_scope_is_refused_without_saving_anything() {
    let (result, store, _, _) = signed_in_flow(None, "code=c&client_id=oaiapp_1", |nonce| {
        vec![reply(
            200,
            grant(
                "oaiapp_1",
                nonce,
                "u",
                "openid profile email offline_access",
            ),
        )]
    })
    .await;
    assert_eq!(result.err(), Some(Error::Rejected(403)));
    assert_eq!(last_failure(), "token · plan scope missing");
    assert!(store.all().is_empty());
}

#[tokio::test]
async fn returning_sign_in_reuses_the_client_and_must_be_the_same_account() {
    let saved = OpenAiAccount {
        client_id: "oaiapp_saved".into(),
        subject: "user-1".into(),
    };
    let (result, store, _, url) = signed_in_flow(Some(saved.clone()), "code=c", |nonce| {
        vec![
            reply(200, grant("oaiapp_saved", nonce, "user-2", FULL)),
            reply(200, testkey::jwks()),
        ]
    })
    .await;
    let q = query(&url);
    assert_eq!(q["client_id"], "oaiapp_saved");
    assert!(!q.contains_key("agent_name_hint"));
    assert_eq!(result.err(), Some(Error::Conflict));
    assert!(store.all().is_empty());

    let (result, _, _, _) = signed_in_flow(
        Some(saved.clone()),
        "code=c&client_id=oaiapp_other",
        |_| vec![],
    )
    .await;
    assert_eq!(result.err(), Some(Error::Conflict));

    let (result, _, _, _) = signed_in_flow(Some(saved), "code=c", |nonce| {
        vec![
            reply(200, grant("oaiapp_saved", nonce, "user-1", FULL)),
            reply(200, testkey::jwks()),
        ]
    })
    .await;
    assert_eq!(result.unwrap().0.subject, "user-1");
}

#[tokio::test]
async fn denied_or_forged_callbacks_do_not_sign_in() {
    let (result, _, seen, _) = signed_in_flow(None, "error=access_denied", |_| vec![]).await;
    assert_eq!(result.err(), Some(Error::Unauthorized));
    assert_eq!(last_failure(), "callback · error=access_denied");
    assert!(seen.is_empty());

    let (result, _, _, _) =
        signed_in_flow(None, "code=c&client_id=dynamic_agent_client", |_| vec![]).await;
    assert_eq!(result.err(), Some(Error::Protocol));

    // A token signed for another nonce is rejected.
    let (result, store, _, _) = signed_in_flow(None, "code=c&client_id=oaiapp_1", |_| {
        vec![
            reply(200, grant("oaiapp_1", "other-nonce", "u", FULL)),
            reply(200, testkey::jwks()),
        ]
    })
    .await;
    assert_eq!(result.err(), Some(Error::Unauthorized));
    assert_eq!(last_failure(), "id_token nonce");
    assert!(store.all().is_empty());

    let (result, _, _, _) = signed_in_flow(None, "code=c&client_id=oaiapp_1", |_| {
        vec![reply(
            400,
            json!({"error":"invalid_grant","error_description":"code was echoed"}),
        )]
    })
    .await;
    assert_eq!(result.err(), Some(Error::Unauthorized));
    let failure = last_failure();
    assert!(
        failure.starts_with("token · HTTP 400 · invalid_grant · code was echoed · ")
            && failure.ends_with(" ms"),
        "{failure}"
    );
}

#[tokio::test]
async fn refresh_rotates_and_saves_each_replacement() {
    let account = OpenAiAccount {
        client_id: "oaiapp_1".into(),
        subject: "u".into(),
    };
    let (base, task) = serve(vec![
        reply(
            200,
            json!({"access_token":"a2","refresh_token":"r2","expires_in":3600}),
        ),
        reply(200, json!({"access_token":"a3","expires_in":3600})),
        reply(400, json!({"error":"refresh_token_reused"})),
        reply(503, json!({"detail":"busy"})),
    ])
    .await;
    let store = Saved::default();
    let source = OpenAiSource::at(&base, &account, "r1".into(), store.clone()).unwrap();
    source.fresh().await.unwrap();
    source.fresh().await.unwrap();
    assert_eq!(source.fresh().await.err(), Some(Error::Unauthorized));
    assert_eq!(source.fresh().await.err(), Some(Error::Rejected(503)));
    assert_eq!(store.all(), ["r2"]);
    let seen = task.await.unwrap();
    assert_eq!(seen[0].form("refresh_token").unwrap(), "r1");
    assert_eq!(seen[0].form("client_id").unwrap(), "oaiapp_1");
    assert_eq!(seen[0].form("grant_type").unwrap(), "refresh_token");
    assert_eq!(
        seen[0].form("resource").unwrap(),
        "https://api.openai.com/v1"
    );
    assert_eq!(seen[0].form("scope"), None);
    assert_eq!(seen[1].form("refresh_token").unwrap(), "r2");
}

#[tokio::test]
async fn revocation_retries_server_errors_and_accepts_an_empty_200() {
    let account = OpenAiAccount {
        client_id: "oaiapp_1".into(),
        subject: "u".into(),
    };
    let (base, task) = serve(vec![
        text(503, "text/plain", ""),
        text(200, "text/plain", ""),
    ])
    .await;
    revoke_at(&base, &account, "r1", Duration::ZERO)
        .await
        .unwrap();
    let seen = task.await.unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].line.starts_with("POST /api/accounts/oauth/revoke "));
    assert_eq!(seen[1].form("token").unwrap(), "r1");
    assert_eq!(seen[1].form("token_type_hint").unwrap(), "refresh_token");
    assert_eq!(seen[1].form("client_id").unwrap(), "oaiapp_1");

    let (base, _task) = serve(vec![text(400, "text/plain", "")]).await;
    assert_eq!(
        revoke_at(&base, &account, "r1", Duration::ZERO).await,
        Err(Error::Rejected(400))
    );
}

#[test]
fn host_ids_and_client_ids_are_checked() {
    let id = new_host_id().unwrap();
    assert!(valid_host(&id), "{id}");
    assert_ne!(id, new_host_id().unwrap());
    assert!(!valid_host("3f2504e0-4f89-41d3-9a0c-0305e82c3301"));
    assert!(!valid_host("urn:uuid:not-a-uuid"));
    assert!(valid_host("did:key:z6Mk"));
    assert!(!valid_client("dynamic_agent_client"));
    assert!(!valid_client("a b"));
    assert!(valid_client("oaiapp_abc-1.2"));
}

#[tokio::test]
async fn a_failed_exchange_keeps_the_issued_client_for_the_retry() {
    let (result, _, _, _) = signed_in_flow(None, "code=c&client_id=oaiapp_new", |_| {
        vec![reply(400, json!({"error":"invalid_grant"}))]
    })
    .await;
    assert_eq!(result.err(), Some(Error::Unauthorized));
    let issued = LAST.with(|l| l.borrow().as_ref().and_then(SignInReport::issued_client));
    assert_eq!(issued.as_deref(), Some("oaiapp_new"));

    // The retry reuses the registration, without a name hint and without a subject check.
    let pending = OpenAiAccount::from_json(r#"{"client_id":"oaiapp_new","subject":""}"#).unwrap();
    let (result, _, _, url) = signed_in_flow(Some(pending), "code=c2", |nonce| {
        vec![
            reply(200, grant("oaiapp_new", nonce, "user-9", FULL)),
            reply(200, testkey::jwks()),
        ]
    })
    .await;
    let q = query(&url);
    assert_eq!(q["client_id"], "oaiapp_new");
    assert!(!q.contains_key("agent_name_hint"));
    assert_eq!(result.unwrap().0.subject, "user-9");
}
