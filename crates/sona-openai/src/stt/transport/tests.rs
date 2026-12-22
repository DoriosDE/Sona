use super::*;
use crate::{AccessToken, OpenAiClient, TokenSource};
use sona_core::{async_trait, Session, Transcriber};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use tokio::{io::DuplexStream, task::JoinHandle};
use tokio_tungstenite::{accept_async, client_async, tungstenite::http::Response};

struct Loopback(Mutex<Option<DuplexStream>>, Arc<OpenAiStt>);
#[async_trait]
impl Transcriber for Loopback {
    fn id(&self) -> &'static str {
        "loopback"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        let stream = self.0.lock().unwrap().take().unwrap();
        let (mut ws, _) = client_async("ws://localhost/", stream).await.unwrap();
        self.1.begin(&mut ws, io.language()).await?;
        self.1.exchange(ws, io).await
    }
}

type Peer = WebSocketStream<DuplexStream>;

async fn read(ws: &mut Peer) -> Value {
    let msg = ws.next().await.unwrap().unwrap();
    serde_json::from_str(msg.to_text().unwrap()).unwrap()
}

async fn write(ws: &mut Peer, event: Value) {
    ws.send(Message::text(event.to_string())).await.unwrap();
}

fn stt() -> Arc<OpenAiStt> {
    let client = OpenAiClient::new("token").unwrap();
    Arc::new(OpenAiStt::with_client(Arc::new(client)))
}

/// A session that already sent one frame of audio.
async fn setup() -> (Session, Peer, Arc<OpenAiStt>) {
    let (near, far) = tokio::io::duplex(256 * 1024);
    let stt = stt();
    let provider = Loopback(Mutex::new(Some(near)), stt.clone());
    let session = Session::start(Arc::new(provider), "de").unwrap();
    session.push(&[0; 320]).await.unwrap();
    let mut ws = accept_async(far).await.unwrap();
    let update = read(&mut ws).await;
    assert_eq!(update["type"], "session.update");
    let input = &update["session"]["audio"]["input"];
    assert_eq!(update["session"]["type"], "transcription");
    assert_eq!(input["transcription"]["model"], "gpt-live-transcribe");
    assert_eq!(input["transcription"]["languages"], json!(["de"]));
    assert_eq!(input["turn_detection"], Value::Null);
    write(&mut ws, json!({"type": "session.created"})).await;
    write(&mut ws, json!({"type": "session.updated"})).await;
    let audio = read(&mut ws).await;
    assert_eq!(audio["type"], "input_audio_buffer.append");
    let bytes = STANDARD.decode(audio["audio"].as_str().unwrap()).unwrap();
    // 320 samples in, 479 out: the last one waits for its successor.
    assert_eq!(bytes.len(), 479 * 2);
    (session, ws, stt)
}

async fn stop(session: Session, ws: &mut Peer) -> JoinHandle<Result<String>> {
    let task = tokio::spawn(session.finish());
    assert_eq!(read(ws).await["type"], "input_audio_buffer.commit");
    task
}

fn delta(id: &str, text: &str) -> Value {
    json!({"type": "conversation.item.input_audio_transcription.delta", "item_id": id, "delta": text})
}

fn completed(id: &str, text: &str) -> Value {
    json!({"type": "conversation.item.input_audio_transcription.completed", "item_id": id, "transcript": text})
}

fn committed(id: &str) -> Value {
    json!({"type": "input_audio_buffer.committed", "item_id": id})
}

#[tokio::test(start_paused = true)]
async fn previews_while_speaking_and_returns_the_final_text() {
    let (session, mut ws, stt) = setup().await;
    let mut updates = session.updates();
    write(&mut ws, delta("a", "Hallo")).await;
    write(&mut ws, delta("a", " Wetl")).await;
    while updates.latest().pending != "Hallo Wetl" {
        updates.next().await.unwrap();
    }
    assert_eq!(updates.latest().committed, "");
    let task = stop(session, &mut ws).await;
    write(&mut ws, committed("a")).await;
    write(&mut ws, completed("a", "Hallo Welt.")).await;
    assert_eq!(task.await.unwrap().unwrap(), "Hallo Welt.");
    let report = stt.report();
    assert_eq!(report.live_texts, 2);
    assert!(report.finish.is_some() && report.failure.is_none());
}

#[tokio::test(start_paused = true)]
async fn keeps_the_spoken_order_of_items() {
    let (session, mut ws, _) = setup().await;
    write(&mut ws, committed("a")).await;
    let task = stop(session, &mut ws).await;
    write(&mut ws, committed("b")).await;
    write(&mut ws, completed("b", "zwei")).await;
    write(&mut ws, completed("a", "eins")).await;
    assert_eq!(task.await.unwrap().unwrap(), "eins zwei");
}

#[tokio::test(start_paused = true)]
async fn silence_and_too_short_audio_end_without_text() {
    let (session, mut ws, _) = setup().await;
    let task = stop(session, &mut ws).await;
    write(&mut ws, committed("a")).await;
    write(&mut ws, completed("a", "")).await;
    assert_eq!(task.await.unwrap(), Err(Error::NoSpeech));

    let (session, mut ws, _) = setup().await;
    let task = stop(session, &mut ws).await;
    let error = json!({"type": "error", "error": {"code": "input_audio_buffer_commit_empty"}});
    write(&mut ws, error).await;
    assert_eq!(task.await.unwrap(), Err(Error::NoSpeech));
}

#[tokio::test(start_paused = true)]
async fn never_promotes_unconfirmed_text() {
    let (session, mut ws, _) = setup().await;
    write(&mut ws, delta("a", "Hallo")).await;
    let task = stop(session, &mut ws).await;
    assert_eq!(task.await.unwrap(), Err(Error::Timeout));

    let (session, mut ws, _) = setup().await;
    write(&mut ws, delta("a", "Hallo")).await;
    let task = stop(session, &mut ws).await;
    ws.close(None).await.unwrap();
    assert_eq!(task.await.unwrap(), Err(Error::Transport));
}

#[tokio::test(start_paused = true)]
async fn server_errors_keep_only_their_code() {
    let failed = "conversation.item.input_audio_transcription.failed";
    for kind in ["error", failed] {
        let (session, mut ws, stt) = setup().await;
        let error = json!({"code": "rate_limit_exceeded", "message": "private information"});
        write(&mut ws, json!({"type": kind, "error": error})).await;
        assert_eq!(session.finish().await, Err(Error::Service));
        assert_eq!(stt.report().failure.as_deref(), Some("rate_limit_exceeded"));
        assert!(!stt.report().to_string().contains("private"));
    }
}

struct Source(AtomicUsize);
#[async_trait]
impl TokenSource for Source {
    fn account_id(&self) -> Option<String> {
        Some("workspace-1".into())
    }
    async fn fresh(&self) -> Result<AccessToken> {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        AccessToken::new(&format!("t{n}"), None)
    }
}

#[tokio::test]
async fn the_upgrade_renews_a_rejected_token_once() {
    let source = Arc::new(Source(AtomicUsize::new(0)));
    let client = Arc::new(OpenAiClient::with_source(source));
    let stt = OpenAiStt::with_client(client);
    let seen = Mutex::new(Vec::new());
    let result: Result<()> = stt
        .handshake(|req| {
            assert_eq!(req.uri(), ENDPOINT);
            assert_eq!(req.headers()["chatgpt-account-id"], "workspace-1");
            let token = req.headers()[header::AUTHORIZATION].clone();
            seen.lock().unwrap().push(token);
            async { Err(Error::Unauthorized) }
        })
        .await;
    assert_eq!(result, Err(Error::Unauthorized));
    assert_eq!(*seen.lock().unwrap(), ["Bearer t0", "Bearer t1"]);
}

#[tokio::test]
async fn a_token_rejected_after_the_upgrade_is_renewed_too() {
    let source = Arc::new(Source(AtomicUsize::new(0)));
    let stt = OpenAiStt::with_client(Arc::new(OpenAiClient::with_source(source)));
    let stt = &stt;
    let result = stt
        .handshake(|req| async move {
            let (near, far) = tokio::io::duplex(64 * 1024);
            let valid = req.headers()[header::AUTHORIZATION] == "Bearer t1";
            let server = async {
                let mut ws = accept_async(far).await.unwrap();
                let error = json!({"code": "invalid_jwt", "message": "private"});
                let reply = if valid {
                    json!({"type": "session.updated"})
                } else {
                    json!({"type": "error", "error": error})
                };
                write(&mut ws, reply).await;
                ws
            };
            let client = client_async("ws://localhost/", near);
            let (_server, client) = tokio::join!(server, client);
            stt.begin(&mut client.unwrap().0, "de").await
        })
        .await;
    assert_eq!(result, Ok(()));
}

#[test]
fn a_refused_upgrade_reports_status_and_code() {
    let stt = stt();
    let body = br#"{"error":{"code":"insufficient_quota","message":"private"}}"#;
    let response = Response::builder()
        .status(429)
        .body(Some(body.to_vec()))
        .unwrap();
    let error = stt.refused(WsError::Http(response.into()));
    assert_eq!(error, Error::Rejected(429));
    let failure = stt.report().failure.unwrap();
    assert_eq!(failure, "HTTP 429 · insufficient_quota");
}
