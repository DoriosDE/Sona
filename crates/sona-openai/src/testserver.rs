//! Minimal HTTP/1.1 server for tests. Answers requests in order and records them.
#![allow(dead_code)]
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
};

pub struct Seen {
    /// Request line, e.g. `POST /api/accounts/oauth/token HTTP/1.1`.
    pub line: String,
    /// Header block in lower case.
    pub head: String,
    pub body: String,
    /// The body as sent, e.g. zstd-compressed.
    pub raw: Vec<u8>,
}

impl Seen {
    pub fn form(&self, key: &str) -> Option<String> {
        reqwest::Url::parse(&format!("http://x/?{}", self.body))
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
}

pub fn json(status: u16, body: serde_json::Value) -> Reply {
    Reply {
        status,
        content_type: "application/json",
        body: body.to_string(),
    }
}

pub fn text(status: u16, content_type: &'static str, body: &str) -> Reply {
    Reply {
        status,
        content_type,
        body: body.into(),
    }
}

pub async fn serve(replies: Vec<Reply>) -> (String, JoinHandle<Vec<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut seen = vec![];
        for reply in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![];
            while !buf.ends_with(b"\r\n\r\n") {
                buf.push(socket.read_u8().await.unwrap());
            }
            let raw = String::from_utf8(buf).unwrap();
            let (line, head) = raw.split_once("\r\n").unwrap();
            let head = head.to_lowercase();
            let len = head
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map(|n| n.trim().parse().unwrap())
                .unwrap_or(0);
            let mut data = vec![0; len];
            socket.read_exact(&mut data).await.unwrap();
            seen.push(Seen {
                line: line.to_owned(),
                head,
                body: String::from_utf8_lossy(&data).into_owned(),
                raw: data,
            });
            let response = format!(
                "HTTP/1.1 {} mock\r\nConnection: close\r\nx-request-id: req_test\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n{}",
                reply.status,
                reply.content_type,
                reply.body.len(),
                reply.body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        }
        seen
    });
    (base, task)
}
