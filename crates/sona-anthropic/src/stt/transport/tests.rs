use super::*;
use crate::TokenSource;
use sona_core::{async_trait, Session, Transcriber};
use std::sync::{Arc, Mutex};
use tokio::io::DuplexStream;
use tokio_tungstenite::{accept_async, client_async};

struct Loopback(Mutex<Option<DuplexStream>>, Arc<AnthropicDiagnostics>);
#[async_trait]
impl Transcriber for Loopback {
    fn id(&self) -> &'static str {
        "fixture"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        let wire = self.0.lock().unwrap().take().unwrap();
        let (client, _) = client_async("ws://localhost/test", wire).await.unwrap();
        exchange(client, io, Some(&self.1)).await
    }
}
type Peer = WebSocketStream<DuplexStream>;
async fn read(ws: &mut Peer) -> Message {
    timeout(Duration::from_secs(2), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}
async fn setup() -> (Session, Peer) {
    setup_trace(Arc::default()).await
}
async fn setup_trace(trace: Arc<AnthropicDiagnostics>) -> (Session, Peer) {
    let (a, b) = tokio::io::duplex(128 * 1024);
    let s = Session::start(Arc::new(Loopback(Mutex::new(Some(a)), trace)), "de-DE").unwrap();
    let mut ws = accept_async(b).await.unwrap();
    assert_eq!(read(&mut ws).await, Message::text(KEEP));
    assert_eq!(read(&mut ws).await, Message::binary(vec![0; 16000]));
    s.push(&[1, -1, 513]).await.unwrap();
    assert_eq!(
        read(&mut ws).await,
        Message::binary(vec![1, 0, 255, 255, 1, 2])
    );
    (s, ws)
}
async fn flush(s: Session, ws: &mut Peer) -> tokio::task::JoinHandle<Result<String>> {
    let result = tokio::spawn(s.finish());
    assert_eq!(read(ws).await, Message::binary(vec![0; 16000]));
    assert_eq!(read(ws).await, Message::text(FLUSH));
    result
}
const END: &str = r#"{"type":"TranscriptEndpoint"}"#;
#[tokio::test(start_paused = true)]
async fn live_correction_pause_and_late_last_word() {
    let (s, mut ws) = setup().await;
    let mut ui = s.updates();
    ws.send(Message::text(
        r#"{"type":"TranscriptInterim","data":"Hal"}"#,
    ))
    .await
    .unwrap();
    assert_eq!(ui.next().await.unwrap().pending, "Hal");
    ws.send(Message::text(r#"{"type":"TranscriptText","data":"Hallo"}"#))
        .await
        .unwrap();
    assert_eq!(ui.next().await.unwrap().pending, "Hallo");
    ws.send(Message::text(END)).await.unwrap();
    assert_eq!(ui.next().await.unwrap().committed, "Hallo");
    // A natural pause must not close the stream.
    s.push(&[7]).await.unwrap();
    assert_eq!(read(&mut ws).await, Message::binary(vec![7, 0]));
    let done = flush(s, &mut ws).await;
    ws.send(Message::text(END)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    ws.send(Message::text(r#"{"type":"TranscriptText","data":"Welt!"}"#))
        .await
        .unwrap();
    ws.send(Message::text(END)).await.unwrap();
    assert_eq!(done.await.unwrap().unwrap(), "Hallo Welt!");
}
#[tokio::test(start_paused = true)]
async fn speech_from_before_the_connection_gets_time_to_settle() {
    let (s, mut ws) = setup().await;
    for _ in 0..100 {
        s.push(&[0; 320]).await.unwrap();
        read(&mut ws).await;
    }
    let done = flush(s, &mut ws).await;
    for text in ["Hallo", "Welt!"] {
        // Longer than the usual grace period after a confirmed phrase.
        tokio::time::sleep(Duration::from_millis(900)).await;
        let event = format!(r#"{{"type":"TranscriptText","data":"{text}"}}"#);
        ws.send(Message::text(event)).await.unwrap();
        ws.send(Message::text(END)).await.unwrap();
    }
    assert_eq!(done.await.unwrap().unwrap(), "Hallo Welt!");
}
#[test]
fn backlog_shrinks_while_the_session_runs() {
    let second = Duration::from_secs(1);
    assert_eq!(backlog(3 * SAMPLE_RATE, second), second);
    assert_eq!(backlog(6 * SAMPLE_RATE, 4 * second), Duration::ZERO);
}
#[tokio::test(start_paused = true)]
async fn never_promote_unconfirmed_text() {
    let (s, mut ws) = setup().await;
    let done = flush(s, &mut ws).await;
    ws.send(Message::text(
        r#"{"type":"TranscriptInterim","data":"Entwurf"}"#,
    ))
    .await
    .unwrap();
    assert_eq!(done.await.unwrap(), Err(Error::Incomplete));
}
#[tokio::test(start_paused = true)]
async fn silence_ends_without_fabricated_text() {
    let (s, mut ws) = setup().await;
    assert_eq!(flush(s, &mut ws).await.await.unwrap(), Err(Error::NoSpeech));
}
#[tokio::test(start_paused = true)]
async fn keepalive_while_listening() {
    let (s, mut ws) = setup().await;
    tokio::time::advance(Duration::from_secs(8)).await;
    assert_eq!(read(&mut ws).await, Message::text(KEEP));
    s.cancel().await;
}
#[tokio::test]
async fn errors_are_sanitized() {
    for (wire, expected) in [
        ("invalid", Error::Protocol),
        (
            r#"{"type":"TranscriptError","description":"private information"}"#,
            Error::Service,
        ),
        (
            r#"{"type":"error","message":"private information"}"#,
            Error::Service,
        ),
    ] {
        let (s, mut ws) = setup().await;
        ws.send(Message::text(wire)).await.unwrap();
        assert_eq!(s.finish().await, Err(expected));
    }
}
#[tokio::test]
async fn disconnect_is_not_success() {
    let (s, ws) = setup().await;
    drop(ws);
    assert_eq!(s.finish().await, Err(Error::Transport));
}
#[test]
fn validate_and_redact() {
    assert!(AnthropicStt::new("x\ny").is_err());
    let t = AccessToken::new("fake-test-secret", None).unwrap();
    assert!(matches!(
        AnthropicStt::request("zz", &t),
        Err(Error::Language)
    ));
    let req = AnthropicStt::request("de", &t).unwrap();
    let query = req.uri().query().unwrap();
    assert!(query.contains("use_conversation_engine=true"));
    assert!(query.contains("stt_provider=deepgram-nova3"));
    assert_eq!(req.uri().scheme_str(), Some("wss"));
    assert_eq!(req.uri().host(), Some("api.anthropic.com"));
    assert!(req.uri().query().unwrap().contains("language=de"));
    assert!(!format!("{req:?}").contains("fake-test-secret"));
    // Building the TLS config must not panic due to a missing crypto backend.
    assert!(tls().is_ok());
}

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::SystemTime,
};
#[derive(Default)]
struct Source(AtomicUsize);
#[async_trait]
impl TokenSource for Source {
    async fn fresh(&self) -> Result<AccessToken> {
        let index = self.0.fetch_add(1, Ordering::SeqCst);
        tokio::task::yield_now().await;
        let lifetime = if index == 0 { 1200 } else { 3600 };
        AccessToken::new(
            &format!("test-{index}"),
            Some(SystemTime::now() + Duration::from_secs(lifetime)),
        )
    }
}
#[tokio::test(start_paused = true)]
async fn expiring_token_refresh_is_shared() {
    let source = Arc::new(Source::default());
    let p = AnthropicStt::with_source(source.clone());
    let open = |_: Request| async { Ok(()) };
    p.handshake("de", open).await.unwrap();
    tokio::time::advance(Duration::from_secs(601)).await;
    let (a, b) = tokio::join!(p.handshake("de", open), p.handshake("de", open));
    a.unwrap();
    b.unwrap();
    assert_eq!(source.0.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn unauthorized_retries_only_once() {
    let source = Arc::new(Source::default());
    let p = AnthropicStt::with_source(source.clone());
    let res: Result<()> = p
        .handshake("de", |_| async { Err(Error::Unauthorized) })
        .await;
    assert_eq!(res, Err(Error::Unauthorized));
    assert_eq!(source.0.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn retry_uses_fresh_value_and_403_does_not_retry() {
    let source = Arc::new(Source::default());
    let p = AnthropicStt::with_source(source.clone());
    let attempt = |r: Request| async move {
        match r.headers()[header::AUTHORIZATION].to_str().unwrap() {
            "Bearer test-0" => Err(Error::Unauthorized),
            "Bearer test-1" => Ok(()),
            _ => panic!("unexpected credential generation"),
        }
    };
    p.handshake("de", attempt).await.unwrap();
    let res: Result<()> = p
        .handshake("de", |_| async { Err(Error::Rejected(403)) })
        .await;
    assert_eq!(res, Err(Error::Rejected(403)));
    assert_eq!(source.0.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn expired_static_token_never_connects() {
    let p = AnthropicStt::with_token(
        AccessToken::new("expired", Some(SystemTime::UNIX_EPOCH)).unwrap(),
    );
    assert_eq!(
        p.handshake("de", |_| async { Ok(()) }).await,
        Err(Error::Unauthorized)
    );
}

#[tokio::test]
async fn simultaneous_401s_share_one_new_token() {
    struct Stable(AtomicUsize);
    #[async_trait]
    impl TokenSource for Stable {
        async fn fresh(&self) -> Result<AccessToken> {
            let n = self.0.fetch_add(1, Ordering::SeqCst);
            AccessToken::new(&format!("generation-{n}"), None)
        }
    }
    let source = Arc::new(Stable(AtomicUsize::new(0)));
    let p = AnthropicStt::with_source(source.clone());
    let barrier = tokio::sync::Barrier::new(2);
    let attempt = |r: Request| {
        let barrier = &barrier;
        async move {
            if r.headers()[header::AUTHORIZATION] == "Bearer generation-0" {
                barrier.wait().await;
                Err(Error::Unauthorized)
            } else {
                Ok(())
            }
        }
    };
    let (a, b) = tokio::join!(p.handshake("de", attempt), p.handshake("en", attempt));
    a.unwrap();
    b.unwrap();
    assert_eq!(source.0.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn static_401_never_replays() {
    let p = AnthropicStt::new("test-only").unwrap();
    let mut calls = 0;
    let r: Result<()> = p
        .handshake("de", |_| {
            calls += 1;
            async { Err(Error::Unauthorized) }
        })
        .await;
    assert_eq!(r, Err(Error::Unauthorized));
    assert_eq!(calls, 1);
}

#[tokio::test(start_paused = true)]
async fn diagnostics_separate_drafts_and_final_without_content() {
    let trace = Arc::new(AnthropicDiagnostics::default());
    let (session, mut ws) = setup_trace(trace.clone()).await;
    let mut ui = session.updates();
    ws.send(Message::text(r#"{"type":"secret-label","data":"private"}"#))
        .await
        .unwrap();
    ws.send(Message::text(
        r#"{"type":"TranscriptInterim","data":"private"}"#,
    ))
    .await
    .unwrap();
    assert_eq!(ui.next().await.unwrap().pending, "private");
    let done = flush(session, &mut ws).await;
    ws.send(Message::text(
        r#"{"type":"TranscriptText","data":"corrected"}"#,
    ))
    .await
    .unwrap();
    ws.send(Message::text(END)).await.unwrap();
    assert_eq!(done.await.unwrap().unwrap(), "corrected");
    let report = trace.report(&sona_texts::Texts::new(["de"]));
    let (before, after) = report.split_once("Ab Aufnahmeende").unwrap();
    assert!(before.contains("TranscriptInterim × 1") && before.contains("Sonstige × 1"));
    assert!(after.contains("TranscriptText × 1") && after.contains("TranscriptEndpoint × 1"));
    for secret in ["secret-label", "private", "corrected"] {
        assert!(!report.contains(secret));
    }
}

#[test]
fn system_locale_selects_only_supported_language_in_request() {
    let token = AccessToken::new("test", None).unwrap();
    for (tag, expected) in [
        ("de-AT", "de"),
        ("de_CH", "de"),
        ("FR-ca", "fr"),
        ("pt-BR", "pt"),
        ("ja-JP", "ja"),
        ("nb-NO", "no"),
        ("in-ID", "id"),
        ("en-US", "en"),
        ("und", "en"),
        ("", "en"),
        ("zz-ZZ", "en"),
        ("de&extra=x", "en"),
    ] {
        let lang = AnthropicStt::dictation_language(tag);
        let req = AnthropicStt::request(lang, &token).unwrap();
        assert_eq!(
            req.uri().query().unwrap().split('&').next().unwrap(),
            format!("language={expected}")
        );
    }
    for code in LANGS {
        assert_eq!(AnthropicStt::dictation_language(code), code);
    }
}

#[tokio::test]
async fn invalid_language_never_starts_login_or_opens_a_socket() {
    let source = Arc::new(Source(AtomicUsize::new(0)));
    let p = AnthropicStt::with_source(source.clone());
    assert_eq!(p.id(), "anthropic-voice");
    let result = p.handshake("zz", |_| async { Ok(()) }).await;
    assert_eq!(result, Err(Error::Language));
    assert_eq!(source.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn service_access_tracks_upgrade_results_without_invalidating_login() {
    let p = AnthropicStt::new("synthetic").unwrap();
    let access = || p.client.capabilities().stt.unwrap();
    assert_eq!(access(), ServiceAccess::Unknown);
    p.prepare().await.unwrap();
    assert_eq!(access(), ServiceAccess::Unknown);
    for (error, expected) in [
        (Error::Rejected(403), ServiceAccess::Forbidden),
        (Error::Transport, ServiceAccess::Unavailable),
    ] {
        let result: Result<()> = p.handshake("de", |_| async { Err(error.clone()) }).await;
        assert_eq!(result, Err(error));
        assert_eq!(access(), expected);
        assert_eq!(*p.auth_status().borrow(), sona_core::AuthStatus::Ready);
    }
    p.handshake("de", |_| async { Ok(()) }).await.unwrap();
    assert_eq!(access(), ServiceAccess::Available);
    let result: Result<()> = p
        .handshake("de", |_| async { Err(Error::Unauthorized) })
        .await;
    assert_eq!(result, Err(Error::Unauthorized));
    assert_eq!(access(), ServiceAccess::Unauthorized);
}
