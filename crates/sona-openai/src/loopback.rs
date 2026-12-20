//! One-shot listener on 127.0.0.1 that receives the browser redirect after sign-in.
//! Works on desktop and inside an Android app process alike.
use sona_core::{Error, Result};
use std::{collections::HashMap, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

pub(crate) const CALLBACK_PATH: &str = "/auth/callback";
const MAX_HEAD: usize = 8 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);

const DONE: &str = "Sona ist angemeldet. Du kannst dieses Fenster schließen.";
const STOPPED: &str =
    "Die Anmeldung wurde nicht abgeschlossen. Du kannst dieses Fenster schließen.";

pub(crate) struct Loopback {
    listener: TcpListener,
    port: u16,
}

impl Loopback {
    pub(crate) async fn bind() -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| Error::Transport)?;
        let port = listener.local_addr().map_err(|_| Error::Transport)?.port();
        Ok(Self { listener, port })
    }

    /// OpenAI requires 127.0.0.1, not localhost. Only the port may change between sign-ins.
    pub(crate) fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}{CALLBACK_PATH}", self.port)
    }

    /// Waits for the callback that carries `state`. Any other request is answered and ignored,
    /// so a stray or forged request cannot end the sign-in.
    pub(crate) async fn wait(&self, state: &str) -> Result<HashMap<String, String>> {
        loop {
            let (mut socket, _) = self.listener.accept().await.map_err(|_| Error::Transport)?;
            let Ok(Some(head)) = timeout(READ_TIMEOUT, read_head(&mut socket)).await else {
                continue;
            };
            match parse(&head, self.port) {
                Some(query) if query.get("state").map(String::as_str) == Some(state) => {
                    let page = if query.contains_key("error") {
                        STOPPED
                    } else {
                        DONE
                    };
                    respond(&mut socket, 200, page).await;
                    return Ok(query);
                }
                Some(_) => respond(&mut socket, 400, STOPPED).await,
                None => respond(&mut socket, 404, "").await,
            }
        }
    }
}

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

/// Accepts only `GET /auth/callback?…` addressed to this exact host and port.
/// Duplicate query keys are rejected.
fn parse(head: &str, port: u16) -> Option<HashMap<String, String>> {
    let mut lines = head.split("\r\n");
    let mut request = lines.next()?.split(' ');
    let (method, target) = (request.next()?, request.next()?);
    if method != "GET" || !request.next()?.starts_with("HTTP/1.") {
        return None;
    }
    let hosts: Vec<&str> = lines
        .filter_map(|l| l.split_once(':'))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim())
        .collect();
    if hosts != [format!("127.0.0.1:{port}").as_str()] {
        return None;
    }
    let url = reqwest::Url::parse(&format!("http://127.0.0.1:{port}{target}")).ok()?;
    if url.path() != CALLBACK_PATH {
        return None;
    }
    let mut query = HashMap::new();
    for (key, value) in url.query_pairs() {
        if query.insert(key.into_owned(), value.into_owned()).is_some() {
            return None;
        }
    }
    Some(query)
}

async fn respond(socket: &mut TcpStream, status: u16, text: &str) {
    let body = if text.is_empty() {
        String::new()
    } else {
        format!(
            "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Sona</title><p style=\"font:18px sans-serif;margin:2em\">{text}</p>"
        )
    };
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

    async fn get(port: u16, target: &str, host: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn ignores_foreign_requests_until_the_matching_state_arrives() {
        let lb = Loopback::bind().await.unwrap();
        let port = lb.port;
        assert_eq!(
            lb.redirect_uri(),
            format!("http://127.0.0.1:{port}/auth/callback")
        );
        let host = format!("127.0.0.1:{port}");
        let browser = tokio::spawn(async move {
            assert!(get(port, "/favicon.ico", &host)
                .await
                .starts_with("HTTP/1.1 404"));
            assert!(get(port, "/auth/callback?code=x&state=evil", &host)
                .await
                .starts_with("HTTP/1.1 400"));
            assert!(get(port, "/auth/callback?code=x&state=s1", "evil.example")
                .await
                .starts_with("HTTP/1.1 404"));
            assert!(get(port, "/auth/callback?code=x&state=s1&state=s1", &host)
                .await
                .starts_with("HTTP/1.1 404"));
            get(
                port,
                "/auth/callback?code=a%2Bb&state=s1&client_id=oaiapp_1",
                &host,
            )
            .await
        });
        let query = lb.wait("s1").await.unwrap();
        assert_eq!(query["code"], "a+b");
        assert_eq!(query["client_id"], "oaiapp_1");
        let page = browser.await.unwrap();
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("angemeldet"));
    }
}
