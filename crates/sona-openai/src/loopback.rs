//! Callback server for the browser sign-in: port 1455, else 1457,
//! redirect to `http://localhost:<port>/auth/callback`. Listens on 127.0.0.1, which
//! works on desktop and inside an Android app process alike.
use crate::oauth::{plain, SignInResult};
use sona_core::Error;
use sona_texts::Texts;
use std::{collections::HashMap, io::ErrorKind, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::timeout,
};

pub(crate) const CALLBACK_PATH: &str = "/auth/callback";
const CALLBACK_PORT: u16 = 1455;
const FALLBACK_PORT: u16 = 1457;
const BIND_ATTEMPTS: u32 = 10;
const BIND_RETRY_DELAY: Duration = Duration::from_millis(200);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_HEAD: usize = 8 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 32;

/// What the browser shows after the redirect.
pub(crate) struct Page {
    done: String,
    failed: String,
}

impl Page {
    pub(crate) fn new(texts: &Texts) -> Arc<Self> {
        Arc::new(Self {
            done: texts.get("browser.done").to_owned(),
            failed: texts.get("browser.failed").to_owned(),
        })
    }
}

pub(crate) struct Loopback {
    listener: TcpListener,
    port: u16,
}

type Outcome = std::result::Result<String, (Error, String)>;

impl Loopback {
    pub(crate) async fn codex() -> SignInResult<Self> {
        Self::open(CALLBACK_PORT, FALLBACK_PORT).await
    }

    /// On a busy primary port ask a running sign-in there to stop
    /// (`GET /cancel`), then retry it, then fall back. Other bind errors fail at once.
    pub(crate) async fn open(primary: u16, fallback: u16) -> SignInResult<Self> {
        let busy = |_| {
            (
                Error::Transport,
                format!(
                    "OpenAI browser login needs local port {primary} or {fallback}, but both are already in use. Stop the processes using those ports, then try again."
                ),
            )
        };
        match bind(primary).await {
            Ok(lb) => return Ok(lb),
            Err(Bind::InUse) => {}
            Err(Bind::Other) => return Err(bind_failed(primary)),
        }
        cancel(primary).await;
        tokio::time::sleep(BIND_RETRY_DELAY).await;
        match bind_with_retry(primary, BIND_ATTEMPTS - 1).await {
            Ok(lb) => return Ok(lb),
            Err(Bind::InUse) => {}
            Err(Bind::Other) => return Err(bind_failed(primary)),
        }
        match bind_with_retry(fallback, BIND_ATTEMPTS).await {
            Ok(lb) => Ok(lb),
            Err(Bind::InUse) => Err(busy(())),
            Err(Bind::Other) => Err(bind_failed(fallback)),
        }
    }

    pub(crate) fn redirect_uri(&self) -> String {
        format!("http://localhost:{}{CALLBACK_PATH}", self.port)
    }

    /// Waits for the first request on `/auth/callback` and returns its code. An error,
    /// a missing code or a different state ends the sign-in.
    /// Other paths get 404. Connections are served concurrently: browsers often open
    /// idle speculative connections first, and one of those must not hold up the redirect.
    pub(crate) async fn wait(&self, state: &str, page: &Arc<Page>) -> SignInResult<String> {
        let (found, mut result) = mpsc::channel::<Outcome>(1);
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let (socket, _) = accepted
                        .map_err(|_| (Error::Transport, "callback · accept".to_owned()))?;
                    if tasks.len() >= MAX_CONNECTIONS {
                        continue;
                    }
                    tasks.spawn(serve(socket, state.to_owned(), page.clone(), found.clone()));
                }
                Some(outcome) = result.recv() => return outcome,
                Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
            }
        }
    }
}

enum Bind {
    InUse,
    Other,
}

fn bind_failed(port: u16) -> (Error, String) {
    (
        Error::Transport,
        format!("callback · port {port} not available"),
    )
}

async fn bind(port: u16) -> std::result::Result<Loopback, Bind> {
    match TcpListener::bind(("127.0.0.1", port)).await {
        Ok(listener) => {
            let port = listener.local_addr().map_err(|_| Bind::Other)?.port();
            Ok(Loopback { listener, port })
        }
        Err(e) if e.kind() == ErrorKind::AddrInUse => Err(Bind::InUse),
        Err(_) => Err(Bind::Other),
    }
}

async fn bind_with_retry(port: u16, attempts: u32) -> std::result::Result<Loopback, Bind> {
    let mut left = attempts;
    loop {
        match bind(port).await {
            Err(Bind::InUse) if left > 1 => {
                left -= 1;
                tokio::time::sleep(BIND_RETRY_DELAY).await;
            }
            result => return result,
        }
    }
}

/// `GET http://localhost:<port>/cancel` with a two-second limit. The result is ignored.
async fn cancel(port: u16) {
    if let Ok(http) = reqwest::Client::builder()
        .timeout(CANCEL_TIMEOUT)
        .user_agent(crate::oauth::USER_AGENT)
        .build()
    {
        let _ = http
            .get(format!("http://localhost:{port}/cancel"))
            .send()
            .await;
    }
}

async fn serve(
    mut socket: TcpStream,
    state: String,
    page: Arc<Page>,
    found: mpsc::Sender<Outcome>,
) {
    let Ok(Some(head)) = timeout(READ_TIMEOUT, read_head(&mut socket)).await else {
        return;
    };
    let Some((path, query)) = parse(&head) else {
        respond(&mut socket, 400, "Bad request").await;
        return;
    };
    if path != CALLBACK_PATH {
        respond(&mut socket, 404, "Not found").await;
        return;
    }
    let error = query
        .get("error_description")
        .or_else(|| query.get("error"))
        .filter(|e| !e.is_empty());
    let outcome = if let Some(error) = error {
        Err((Error::Unauthorized, format!("callback · {}", plain(error))))
    } else {
        match query.get("code").filter(|c| !c.is_empty()) {
            None => Err((
                Error::Protocol,
                "callback · Missing authorization code".into(),
            )),
            Some(_) if query.get(STATE) != Some(&state) => {
                Err((Error::Protocol, "callback · Invalid OAuth state".into()))
            }
            Some(code) => Ok(code.clone()),
        }
    };
    let (status, text) = if outcome.is_ok() {
        (200, &page.done)
    } else {
        (400, &page.failed)
    };
    respond(&mut socket, status, text).await;
    let _ = found.try_send(outcome);
}

const STATE: &str = "state";

async fn read_head(socket: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 || buf.len() + n > MAX_HEAD {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8(buf).ok()
}

/// Path and query of the request line. The first value of a
/// repeated key counts.
fn parse(head: &str) -> Option<(String, HashMap<String, String>)> {
    let target = head.split("\r\n").next()?.split(' ').nth(1)?;
    let url = reqwest::Url::parse("http://localhost")
        .ok()?
        .join(target)
        .ok()?;
    let mut query = HashMap::new();
    for (key, value) in url.query_pairs() {
        query
            .entry(key.into_owned())
            .or_insert_with(|| value.into_owned());
    }
    Some((url.path().to_owned(), query))
}

async fn respond(socket: &mut TcpStream, status: u16, text: &str) {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Sona</title><p style=\"font:18px sans-serif;margin:2em\">{text}</p>"
    );
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
    let _ = socket.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(port: u16, target: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(format!("GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    async fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    async fn ephemeral() -> Loopback {
        bind(0).await.ok().unwrap()
    }

    #[tokio::test]
    async fn other_paths_get_404_and_the_callback_returns_the_code() {
        let lb = ephemeral().await;
        let port = lb.port;
        assert_eq!(
            lb.redirect_uri(),
            format!("http://localhost:{port}/auth/callback")
        );
        let browser = tokio::spawn(async move {
            assert!(get(port, "/favicon.ico").await.starts_with("HTTP/1.1 404"));
            assert!(get(port, "/cancel").await.starts_with("HTTP/1.1 404"));
            get(port, "/auth/callback?code=a%2Bb&state=s1&state=other").await
        });
        assert_eq!(
            lb.wait("s1", &Page::new(&Texts::new(["de"])))
                .await
                .unwrap(),
            "a+b"
        );
        let page = browser.await.unwrap();
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("angemeldet"));
    }

    #[tokio::test]
    async fn a_wrong_state_a_missing_code_or_an_error_ends_the_sign_in() {
        for (target, expected) in [
            ("/auth/callback?code=x&state=evil", "Invalid OAuth state"),
            ("/auth/callback?state=s", "Missing authorization code"),
            (
                "/auth/callback?error=access_denied&error_description=User%20cancelled",
                "User cancelled",
            ),
            ("/auth/callback?error=access_denied", "access_denied"),
        ] {
            let lb = ephemeral().await;
            let port = lb.port;
            let browser = tokio::spawn(async move { get(port, target).await });
            let (_, detail) = lb
                .wait("s", &Page::new(&Texts::new(["de"])))
                .await
                .unwrap_err();
            assert!(detail.contains(expected), "{detail}");
            assert!(browser.await.unwrap().starts_with("HTTP/1.1 400"));
        }
    }

    #[tokio::test]
    async fn an_idle_preconnect_does_not_delay_the_redirect() {
        let lb = ephemeral().await;
        let port = lb.port;
        let browser = tokio::spawn(async move {
            let _idle = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let page = get(port, "/auth/callback?code=c&state=s2").await;
            drop(_idle);
            page
        });
        let code = tokio::time::timeout(
            Duration::from_secs(2),
            lb.wait("s2", &Page::new(&Texts::new(["de"]))),
        )
        .await
        .expect("an idle connection must not block the callback")
        .unwrap();
        assert_eq!(code, "c");
        assert!(browser.await.unwrap().starts_with("HTTP/1.1 200"));
    }

    #[tokio::test]
    async fn a_busy_primary_port_is_cancelled_and_then_the_fallback_is_used() {
        let held = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let primary = held.local_addr().unwrap().port();
        let cancels = tokio::spawn(async move {
            let (mut s, _) = held.accept().await.unwrap();
            let mut buf = [0u8; 256];
            let n = s.read(&mut buf).await.unwrap();
            let line = String::from_utf8_lossy(&buf[..n]).into_owned();
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            (line, held)
        });
        let fallback = free_port().await;
        let lb = Loopback::open(primary, fallback).await.unwrap();
        assert_eq!(lb.port, fallback);
        let (line, _held) = cancels.await.unwrap();
        assert!(line.starts_with("GET /cancel HTTP/1.1"), "{line}");
    }

    #[tokio::test]
    async fn both_ports_busy_reports_both_ports() {
        let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (pa, pb) = (
            a.local_addr().unwrap().port(),
            b.local_addr().unwrap().port(),
        );
        let (_, detail) = Loopback::open(pa, pb).await.err().unwrap();
        assert!(detail.starts_with(&format!(
            "OpenAI browser login needs local port {pa} or {pb}, but both are already in use."
        )));
    }
}
