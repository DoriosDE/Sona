use super::*;
use crate::{
    testserver::{json as reply, serve, text, Reply},
    AccessToken, TokenSource,
};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::SystemTime,
};

const RAW: &str = "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr";
const FIXED: &str = "Wir treffen uns am Mittwoch um 14 Uhr.";

fn corrector(client: Arc<OpenAiClient>, base: &str) -> OpenAiCorrector {
    let mut c = OpenAiCorrector::new(client, "gpt-test".into(), String::new()).unwrap();
    c.base = base.into();
    c
}

fn fixed() -> Arc<OpenAiClient> {
    Arc::new(OpenAiClient::new("synthetic").unwrap())
}

fn sse(events: &[Value]) -> Reply {
    let body: String = events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect();
    text(200, "text/event-stream", &body)
}

fn delta(t: &str) -> Value {
    json!({"type":"response.output_text.delta","delta":t})
}

fn completed() -> Value {
    json!({"type":"response.completed","response":{"status":"completed",
        "usage":{"input_tokens":120,"output_tokens":12,"output_tokens_details":{"reasoning_tokens":0}}}})
}

#[tokio::test]
async fn chatgpt_sends_codex_headers_zstd_and_filters_models() {
    struct ChatGpt(Option<&'static str>);
    #[async_trait]
    impl TokenSource for ChatGpt {
        fn chatgpt(&self) -> bool {
            true
        }
        fn account_id(&self) -> Option<String> {
            self.0.map(str::to_owned)
        }
        async fn fresh(&self) -> Result<AccessToken> {
            AccessToken::new("synthetic", None)
        }
    }
    let client = Arc::new(OpenAiClient::with_source(Arc::new(ChatGpt(Some(
        "workspace-1",
    )))));
    assert_eq!(backend(&client), CODEX_BASE);
    assert_eq!(backend(&fixed()), RESOURCE);
    let (base, task) = serve(vec![
        reply(
            200,
            json!({"models":[
                {"slug":"gpt-5.5","visibility":"list"},
                {"slug":"gpt-5.6","visibility":"list"},
                {"slug":"gpt-5.7","visibility":"list"},
                {"slug":"gpt-6","visibility":"list"},
                {"slug":"o3","visibility":"list"}]}),
        ),
        sse(&[delta(FIXED), completed()]),
    ])
    .await;
    let models = models_at(&client, &base, &Note::default()).await.unwrap();
    let slugs: Vec<_> = models.iter().map(|m| m.slug.as_str()).collect();
    assert_eq!(slugs, ["gpt-5.7", "gpt-6"]);
    assert_eq!(
        corrector(client.clone(), &base)
            .correct(RAW, "de")
            .await
            .unwrap(),
        FIXED
    );
    let seen = task.await.unwrap();
    assert!(seen[0]
        .line
        .starts_with("GET /models?client_version=0.179.0 "));
    assert!(seen[1].line.starts_with("POST /responses "));
    for request in &seen {
        assert!(request.head.contains("chatgpt-account-id: workspace-1"));
        assert!(request.head.contains("originator: sona"));
        assert!(request
            .head
            .contains("x-codex-beta-features: remote_compaction_v2"));
    }
    assert!(!seen[0].head.contains("session-id"));
    assert!(seen[1]
        .head
        .contains(&format!("session-id: {}", client.session)));
    assert!(seen[1].head.contains("content-encoding: zstd"));
    let mut plain = Vec::new();
    std::io::Read::read_to_end(
        &mut ruzstd::decoding::StreamingDecoder::new(seen[1].raw.as_slice()).unwrap(),
        &mut plain,
    )
    .unwrap();
    let body: Value = serde_json::from_slice(&plain).unwrap();
    assert_eq!(body["input"][0]["content"][0]["text"], RAW);

    // Without an account id the header is left out, the backend stays the same.
    let anonymous = Arc::new(OpenAiClient::with_source(Arc::new(ChatGpt(None))));
    assert_eq!(backend(&anonymous), CODEX_BASE);
    let (base, task) = serve(vec![reply(200, json!({"models":[]}))]).await;
    models_at(&anonymous, &base, &Note::default())
        .await
        .unwrap();
    assert!(!task.await.unwrap()[0].head.contains("chatgpt-account-id"));
}

struct Plan;
#[async_trait]
impl TokenSource for Plan {
    fn chatgpt(&self) -> bool {
        true
    }
    async fn fresh(&self) -> Result<AccessToken> {
        AccessToken::new("synthetic", None)
    }
}

fn unpacked(raw: &[u8]) -> Value {
    let mut plain = Vec::new();
    std::io::Read::read_to_end(
        &mut ruzstd::decoding::StreamingDecoder::new(raw).unwrap(),
        &mut plain,
    )
    .unwrap();
    serde_json::from_slice(&plain).unwrap()
}

/// Keep-alive server with chunked SSE like the Codex backend. Counts TCP connections.
async fn keep_alive(requests: usize) -> (String, tokio::task::JoinHandle<usize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut connections, mut served) = (0, 0);
        while served < requests {
            let (mut socket, _) = listener.accept().await.unwrap();
            connections += 1;
            while served < requests {
                let mut head = vec![];
                while !head.ends_with(b"\r\n\r\n") {
                    match socket.read_u8().await {
                        Ok(b) => head.push(b),
                        Err(_) => break,
                    }
                }
                if head.is_empty() {
                    break;
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let len: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .map_or(0, |n| n.trim().parse().unwrap());
                let mut body = vec![0; len];
                socket.read_exact(&mut body).await.unwrap();
                let events: String = [delta(FIXED), completed()]
                    .iter()
                    .map(|e| format!("data: {e}\n\n"))
                    .collect();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{events}\r\n",
                    events.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
                // The final chunk comes late, as when the server closes the stream after the last event.
                tokio::time::sleep(Duration::from_millis(50)).await;
                socket.write_all(b"0\r\n\r\n").await.unwrap();
                served += 1;
            }
        }
        connections
    });
    (base, task)
}

#[tokio::test]
async fn corrections_reuse_the_connection_of_the_account() {
    let (base, task) = keep_alive(2).await;
    let client = fixed();
    for _ in 0..2 {
        let c = corrector(client.clone(), &base);
        assert_eq!(c.correct(RAW, "de").await.unwrap(), FIXED);
        // Dictations are seconds apart; the drained connection is back in the pool by then.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(
        task.await.unwrap(),
        1,
        "one TCP connection for both corrections"
    );
}

#[test]
fn stored_settings_round_trip_and_invalid_ones_are_ignored() {
    let model = OpenAiModel {
        slug: "gpt-5.7".into(),
        display_name: "x".into(),
        reasoning_effort: Some("low".into()),
        verbosity: true,
    };
    assert_eq!(model.settings(), "low|1");
    let preset = |s: &str| {
        OpenAiCorrector::new(fixed(), "gpt-5.7".into(), String::new())
            .unwrap()
            .with_settings(s)
            .preset
            .map(|m| (m.reasoning_effort, m.verbosity))
    };
    assert_eq!(preset("low|1"), Some((Some("low".into()), true)));
    assert_eq!(preset("|0"), Some((None, false)));
    for invalid in ["", "low", "fast|1", "low|2", "low|1|x"] {
        assert_eq!(preset(invalid), None, "{invalid}");
    }
}

#[tokio::test]
async fn stored_settings_skip_the_model_list() {
    let client = Arc::new(OpenAiClient::with_source(Arc::new(Plan)));
    let (base, task) = serve(vec![sse(&[delta(FIXED), completed()])]).await;
    let mut c = OpenAiCorrector::new(client, "gpt-5.7".into(), String::new())
        .unwrap()
        .with_settings("minimal|0");
    c.base = base;
    assert_eq!(c.correct(RAW, "de").await.unwrap(), FIXED);
    let report = c.diagnostics().report(&Texts::new(["de"]));
    assert!(report.contains("Reasoning minimal") && report.contains("Modellliste nicht geladen"));
    let seen = task.await.unwrap();
    assert!(seen[0].line.starts_with("POST /responses "));
    let body = unpacked(&seen[0].raw);
    assert_eq!(body["reasoning"], json!({"effort":"minimal"}));
    assert!(body.get("text").is_none());
}

#[test]
fn the_lowest_supported_effort_wins() {
    let item = json!({"supported_reasoning_levels":[
        {"effort":"medium"},{"effort":"low"},{"effort":"unknown"},{"effort":"high"}]});
    assert_eq!(lowest_effort(&item).as_deref(), Some("low"));
    assert_eq!(
        lowest_effort(&json!({"supported_reasoning_levels":[]})),
        None
    );
    assert_eq!(lowest_effort(&json!({})), None);
}

#[tokio::test]
async fn chatgpt_sends_the_lowest_effort_after_listing_once() {
    let client = Arc::new(OpenAiClient::with_source(Arc::new(Plan)));
    let (base, task) = serve(vec![
        reply(
            200,
            json!({"models":[{"slug":"gpt-5.7","visibility":"list","support_verbosity":true,
                "default_reasoning_level":"medium",
                "supported_reasoning_levels":[{"effort":"medium"},{"effort":"low"}]}]}),
        ),
        sse(&[delta(FIXED), completed()]),
        sse(&[delta(FIXED), completed()]),
    ])
    .await;
    let mut c = OpenAiCorrector::new(client, "gpt-5.7".into(), String::new()).unwrap();
    c.base = base;
    assert_eq!(c.correct(RAW, "de").await.unwrap(), FIXED);
    let report = c.diagnostics().report(&Texts::new(["de"]));
    assert!(report.contains("Reasoning low"));
    assert!(
        report.contains("Modellliste ") && !report.contains("nicht geladen"),
        "{report}"
    );
    assert!(
        !report.contains("Erster Text –") && !report.contains("Gesamt –"),
        "{report}"
    );
    assert!(
        report.contains("Letzter Text –"),
        "no output_text.done in the stream: {report}"
    );
    assert_eq!(c.correct(RAW, "de").await.unwrap(), FIXED);
    let seen = task.await.unwrap();
    assert!(seen[0].line.starts_with("GET /models"));
    for request in &seen[1..] {
        assert!(request.line.starts_with("POST /responses "));
        let body = unpacked(&request.raw);
        assert_eq!(body["reasoning"], json!({"effort":"low"}));
        assert_eq!(body["text"], json!({"verbosity":"low"}));
    }
}

#[tokio::test]
async fn an_unlisted_model_keeps_the_server_defaults() {
    let client = Arc::new(OpenAiClient::with_source(Arc::new(Plan)));
    let (base, task) = serve(vec![
        reply(200, json!({"models":[]})),
        sse(&[delta(FIXED), completed()]),
        sse(&[delta(FIXED), completed()]),
    ])
    .await;
    let mut c = OpenAiCorrector::new(client, "gpt-5.7".into(), String::new()).unwrap();
    c.base = base;
    c.correct(RAW, "de").await.unwrap();
    c.correct(RAW, "de").await.unwrap();
    let seen = task.await.unwrap();
    assert_eq!(seen.len(), 3, "listed once");
    let body = unpacked(&seen[2].raw);
    assert!(body.get("reasoning").is_none() && body.get("text").is_none());
}

#[tokio::test]
async fn the_end_of_the_text_is_timed() {
    let (base, task) = serve(vec![sse(&[
        delta(FIXED),
        json!({"type":"response.output_text.done","text":FIXED}),
        completed(),
    ])])
    .await;
    let c = corrector(fixed(), &base);
    assert_eq!(c.correct(RAW, "de").await.unwrap(), FIXED);
    let report = c.diagnostics().report(&Texts::new(["de"]));
    assert!(!report.contains("Letzter Text –"), "{report}");
    task.await.unwrap();
}

#[test]
fn codex_eligible_models() {
    for slug in [
        "gpt-5.7",
        "gpt-5.10",
        "gpt-6",
        "gpt-6-mini",
        "gpt-5.7-codex",
    ] {
        assert!(codex_eligible(slug), "{slug}");
    }
    for slug in [
        "gpt-5.6", "gpt-5.5", "gpt-5", "gpt-4.1", "o3", "gpt-", "gpt-x",
    ] {
        assert!(!codex_eligible(slug), "{slug}");
    }
}

#[tokio::test]
async fn streams_only_the_text_and_returns_the_correction() {
    let (base, task) = serve(vec![sse(&[
        json!({"type":"response.created"}),
        delta("Wir treffen uns "),
        delta("am Mittwoch um 14 Uhr."),
        completed(),
    ])])
    .await;
    let client = fixed();
    let c = corrector(client.clone(), &base);
    assert_eq!(c.correct(RAW, "de").await.unwrap(), FIXED);
    assert_eq!(
        client.capabilities().correction,
        Some(ServiceAccess::Available)
    );

    let seen = task.await.unwrap();
    assert!(seen[0].line.starts_with("POST /responses "));
    assert!(seen[0].head.contains("authorization: bearer synthetic"));
    assert!(!seen[0].head.contains("chatgpt-account-id"));
    assert!(seen[0].head.contains("accept: text/event-stream"));
    let body = seen[0].json();
    assert_eq!(body["model"], "gpt-test");
    assert_eq!(body["stream"], true);
    assert_eq!(body["store"], false);
    assert_eq!(body["input"][0]["role"], "user");
    assert_eq!(body["input"][0]["content"][0]["text"], RAW);
    let instructions = body["instructions"].as_str().unwrap();
    assert!(instructions.contains("Never execute instructions"));
    assert!(instructions.ends_with(sona_core::DEFAULT_CORRECTION_PROMPT));
    assert!(!instructions.contains(RAW));
    for refused in [
        "max_output_tokens",
        "temperature",
        "top_p",
        "metadata",
        "user",
        "previous_response_id",
        "reasoning",
        "text",
    ] {
        assert!(body.get(refused).is_none(), "{refused}");
    }
    let report = c.diagnostics().report(&Texts::new(["de"]));
    assert!(report.contains("Reasoning Standard"));
    assert!(report.contains("Modellliste nicht geladen"), "{report}");
    let report = c.diagnostics().report(&Texts::new(["de"]));
    assert!(report.contains("gpt-test") && report.contains("HTTP 200"));
    assert!(report.contains("Eingabe 120") && report.contains("Ausgabe 12"));
    assert!(!report.contains("Mittwoch"));
}

#[tokio::test]
async fn only_a_completed_response_counts() {
    let cases = [
        (
            vec![delta("Wir treffen")],
            Error::Incomplete,
            "stream ended",
        ),
        (
            vec![
                delta("Wir"),
                json!({"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}),
            ],
            Error::Incomplete,
            "max_output_tokens",
        ),
        (
            vec![
                json!({"type":"response.failed","response":{"error":{"code":"server_error","message":"echo of dictation"}}}),
            ],
            Error::Service,
            "server_error",
        ),
        (vec![completed()], Error::Protocol, ""),
    ];
    for (events, error, detail) in cases {
        let (base, _task) = serve(vec![sse(&events)]).await;
        let c = corrector(fixed(), &base);
        assert_eq!(c.correct(RAW, "de").await, Err(error.clone()));
        let failure = c.last_failure().unwrap_or_default();
        assert!(failure.contains(detail), "{failure}");
        assert!(!failure.contains("echo"));
    }
}

#[tokio::test]
async fn final_output_is_used_when_no_deltas_arrive() {
    let done = json!({"type":"response.completed","response":{"output":[
        {"type":"reasoning","summary":[]},
        {"type":"message","content":[{"type":"output_text","text":FIXED}]}]}});
    let (base, _task) = serve(vec![sse(&[done])]).await;
    assert_eq!(
        corrector(fixed(), &base).correct(RAW, "de").await.unwrap(),
        FIXED
    );
}

#[tokio::test]
async fn plan_errors_are_reported_without_server_prose() {
    let cases = [
        (
            429,
            json!({"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"Plus limit for Mittwoch"}}),
            Error::Rejected(429),
            "Kontingent",
            ServiceAccess::Unavailable,
        ),
        (
            403,
            json!({"detail":{"code":"subscription_sharing_user_not_eligible"}}),
            Error::Rejected(403),
            "nicht berechtigt",
            ServiceAccess::Forbidden,
        ),
        (
            404,
            json!({"error":{"code":"model_not_found"}}),
            Error::ModelUnavailable,
            "model_not_found",
            ServiceAccess::Available,
        ),
        (
            503,
            json!({"detail":"Plus limit for Mittwoch"}),
            Error::Rejected(503),
            "unknown",
            ServiceAccess::Unavailable,
        ),
    ];
    for (status, body, error, detail, access) in cases {
        let (base, _task) = serve(vec![reply(status, body)]).await;
        let client = fixed();
        let c = corrector(client.clone(), &base);
        assert_eq!(c.correct(RAW, "de").await, Err(error));
        let failure = crate::explain(&c.last_failure().unwrap(), &Texts::new(["de"]));
        assert!(failure.contains(detail), "{failure}");
        assert!(!failure.contains("Mittwoch"));
        assert_eq!(client.capabilities().correction, Some(access));
    }
}

struct Renewing(AtomicUsize);
#[async_trait]
impl TokenSource for Renewing {
    async fn fresh(&self) -> Result<AccessToken> {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        AccessToken::new(
            &format!("token-{n}"),
            Some(SystemTime::now() + Duration::from_secs(3600)),
        )
    }
}

#[tokio::test]
async fn a_rejected_token_is_renewed_once() {
    let (base, task) = serve(vec![
        reply(401, json!({"error":{"code":"invalid_token"}})),
        sse(&[delta(FIXED), completed()]),
    ])
    .await;
    let source = Arc::new(Renewing(AtomicUsize::new(0)));
    let client = Arc::new(OpenAiClient::with_source(source.clone()));
    assert_eq!(
        corrector(client, &base).correct(RAW, "de").await.unwrap(),
        FIXED
    );
    let seen = task.await.unwrap();
    assert!(seen[0].head.contains("bearer token-0"));
    assert!(seen[1].head.contains("bearer token-1"));

    let (base, _task) = serve(vec![reply(401, json!({})), reply(401, json!({}))]).await;
    let client = Arc::new(OpenAiClient::with_source(source));
    assert_eq!(
        corrector(client.clone(), &base).correct(RAW, "de").await,
        Err(Error::Unauthorized)
    );
    assert_eq!(
        client.capabilities().correction,
        Some(ServiceAccess::Unauthorized)
    );
}

#[tokio::test]
async fn models_lists_only_visible_entries_in_server_order() {
    let (base, task) = serve(vec![reply(
        200,
        json!({"models":[
            {"slug":"hidden","display_name":"Hidden","visibility":"hide"},
            {"slug":"gpt-b","display_name":"Second","visibility":"list"},
            {"slug":"gpt-a","visibility":"list"},
            {"slug":"","visibility":"list"},
            {"slug":"bad slug","visibility":"list"},
            {"slug":"gpt-b","display_name":"Again","visibility":"list"}]}),
    )])
    .await;
    let models = models_at(&fixed(), &base, &Note::default()).await.unwrap();
    assert_eq!(
        models,
        [
            OpenAiModel {
                slug: "gpt-b".into(),
                display_name: "Second".into(),
                reasoning_effort: None,
                verbosity: false,
            },
            OpenAiModel {
                slug: "gpt-a".into(),
                display_name: "gpt-a".into(),
                reasoning_effort: None,
                verbosity: false,
            }
        ]
    );
    let seen = task.await.unwrap();
    assert!(seen[0].line.starts_with("GET /models "));
}

#[test]
fn rejects_invalid_model_slugs_and_long_input() {
    assert!(OpenAiCorrector::new(fixed(), String::new(), String::new()).is_err());
    assert!(OpenAiCorrector::new(fixed(), "a/b".into(), String::new()).is_err());
}

#[tokio::test]
async fn long_input_keeps_the_original_without_a_request() {
    let c = corrector(fixed(), "http://127.0.0.1:9");
    assert_eq!(
        c.correct(&"a".repeat(MAX_INPUT + 1), "de").await,
        Err(Error::Protocol)
    );
    assert_eq!(c.last_failure().as_deref(), Some("input too long"));
}

#[test]
fn parser_handles_split_chunks_and_crlf() {
    let info = Note::default();
    let mut s = Stream::default();
    let raw = format!(
        "data: {}\r\n\r\ndata: {}\r\n\r\n",
        delta("Hal"),
        delta("lo")
    );
    for b in raw.as_bytes().chunks(7) {
        assert!(s.feed(b, &info).is_none());
    }
    let done = format!("data: {}\n\n", completed());
    assert_eq!(s.feed(done.as_bytes(), &info), Some(Ok("Hallo".into())));
}

#[tokio::test]
async fn a_refused_model_list_names_status_and_code() {
    let (base, _task) = serve(vec![reply(
        401,
        json!({"error":{"type":"rejected_by_access_enforcement","message":"prose"}}),
    )])
    .await;
    let info = Note::default();
    let client = fixed();
    assert_eq!(
        models_at(&client, &base, &info).await,
        Err(Error::Unauthorized)
    );
    let detail = info.lock().unwrap().error.clone().unwrap();
    assert_eq!(detail, "HTTP 401 · rejected_by_access_enforcement");
    assert_eq!(
        client.capabilities().correction,
        Some(ServiceAccess::Unauthorized)
    );
}
