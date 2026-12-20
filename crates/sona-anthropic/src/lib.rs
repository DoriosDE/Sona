//! Experimental client for a private, versionless voice service.
//! The caller supplies a bearer, OAuth grant or custom token source.
#![forbid(unsafe_code)]
mod auth;
mod client;
pub use client::AnthropicClient;
mod diagnostics;
pub use diagnostics::Diagnostics;
use diagnostics::Event;
mod oauth;
pub use auth::{AccessToken, AuthStatus, TokenSource};
use futures_util::{SinkExt, StreamExt};
pub use oauth::{OAuthLogin, OAuthSource, RefreshStore, SecureStorage};
use sona_core::{async_trait, Error, Provider, Result, Stream, SAMPLE_RATE};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::{interval_at, timeout, Duration, Instant, MissedTickBehavior},
};
use tokio_tungstenite::{
    connect_async_tls_with_config,
    tungstenite::{
        client::IntoClientRequest,
        handshake::client::Request,
        http::{header, HeaderValue},
        protocol::WebSocketConfig,
        Error as WsError, Message,
    },
    Connector, WebSocketStream,
};

const ENDPOINT: &str = "wss://api.anthropic.com/api/ws/speech_to_text/voice_stream";
const KEEP: &str = r#"{"type":"KeepAlive"}"#;
const FLUSH: &str = r#"{"type":"CloseStream"}"#;
const PADDING: usize = SAMPLE_RATE; // 0.5 s * 2 bytes/sample
const LANGS: [&str; 20] = [
    "cs", "da", "de", "el", "en", "es", "fr", "hi", "id", "it", "ja", "ko", "nl", "no", "pl", "pt",
    "ru", "sv", "tr", "uk",
];

pub struct AnthropicVoice {
    client: std::sync::Arc<AnthropicClient>,
}
impl AnthropicVoice {
    pub fn with_client(client: std::sync::Arc<AnthropicClient>) -> Self {
        Self { client }
    }

    pub fn new(value: &str) -> Result<Self> {
        Ok(Self::with_client(AnthropicClient::new(value)?.into()))
    }

    pub fn with_token(token: AccessToken) -> Self {
        Self::with_client(AnthropicClient::with_token(token).into())
    }

    pub fn with_source(source: std::sync::Arc<dyn TokenSource>) -> Self {
        Self::with_client(AnthropicClient::with_source(source).into())
    }

    pub fn with_on_demand_source(source: std::sync::Arc<dyn TokenSource>) -> Self {
        Self::with_client(AnthropicClient::with_on_demand_source(source).into())
    }

    pub fn auth_status(&self) -> tokio::sync::watch::Receiver<AuthStatus> {
        self.client.auth_status()
    }

    pub async fn prepare(&self) -> Result<()> {
        self.client.prepare().await
    }

    async fn handshake<T, F, Fut>(&self, lang: &str, mut open: F) -> Result<T>
    where
        F: FnMut(Request) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        if !LANGS.contains(&lang) {
            return Err(Error::Language);
        }
        let token = self.client.auth.acquire(None).await?;
        match open(Self::request(lang, &token)?).await {
            Err(Error::Unauthorized) if self.client.auth.renewable() => {
                let fresh = self.client.auth.acquire(Some(token)).await?;
                let retry = open(Self::request(lang, &fresh)?).await;
                if matches!(retry, Err(Error::Unauthorized)) {
                    self.client.auth.denied(fresh).await;
                }
                retry
            }
            Err(Error::Unauthorized) => {
                self.client.auth.denied(token).await;
                Err(Error::Unauthorized)
            }
            result => result,
        }
    }

    /// Resolve the primary system locale for dictation. Never send region or extensions.
    pub fn dictation_language(tag: &str) -> &'static str {
        let base = tag
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let code = match base.as_str() {
            "in" => "id",
            "nb" | "nn" => "no",
            code => code,
        };
        LANGS
            .iter()
            .copied()
            .find(|&lang| lang == code)
            .unwrap_or("en")
    }

    fn request(lang: &str, token: &AccessToken) -> Result<Request> {
        if !LANGS.contains(&lang) {
            return Err(Error::Language);
        }
        let url=format!("{ENDPOINT}?language={lang}&encoding=linear16&channels=1&sample_rate={SAMPLE_RATE}&endpointing_ms=300&utterance_end_ms=1000&use_conversation_engine=true&stt_provider=deepgram-nova3");
        let mut req = url.into_client_request().map_err(|_| Error::Protocol)?;
        req.headers_mut()
            .insert(header::AUTHORIZATION, token.header.clone());
        req.headers_mut().insert(
            header::USER_AGENT,
            HeaderValue::from_static(concat!("Sona/", env!("CARGO_PKG_VERSION"))),
        );
        Ok(req)
    }
}
#[async_trait]
impl Provider for AnthropicVoice {
    fn id(&self) -> &'static str {
        "anthropic-voice"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        self.stream(io, None).await
    }
}
impl AnthropicVoice {
    async fn stream(&self, io: &mut Stream, trace: Option<&Diagnostics>) -> Result<()> {
        // Retry only the upgrade. Never replay speech after a connection loss.
        let opening = self.handshake(io.language(), |req| async move {
            let config = WebSocketConfig::default()
                .max_message_size(Some(65536))
                .max_frame_size(Some(65536));
            connect_async_tls_with_config(req, Some(config), true, Some(tls()?))
                .await
                .map(|(socket, _)| socket)
                .map_err(map_error)
        });
        let socket = timeout(Duration::from_secs(12), opening)
            .await
            .map_err(|_| Error::Timeout)??;
        exchange(socket, io, trace).await
    }
}

// Select the TLS backend per connection, independent of other app dependencies.
fn tls() -> Result<Connector> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // ring is portable to our Android targets. rustls 0.23.48 marks its lack of hybrid PQ groups.
    #[allow(deprecated)]
    let config = rustls::ClientConfig::builder_with_provider(
        rustls::crypto::ring::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .map_err(|_| Error::Transport)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Connector::Rustls(config.into()))
}

fn map_error(e: WsError) -> Error {
    match e {
        WsError::Http(r) => match r.status().as_u16() {
            401 => Error::Unauthorized,
            n => Error::Rejected(n),
        },
        _ => Error::Transport,
    }
}

async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    ws: &mut WebSocketStream<S>,
    msg: Message,
) -> Result<()> {
    timeout(Duration::from_secs(4), ws.send(msg))
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(map_error)
}

enum Update {
    Interim,
    Endpoint,
    Other,
}
fn apply(io: &Stream, text: &str, trace: Option<&Diagnostics>) -> Result<Update> {
    let obj: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::Protocol)?;
    let kind = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or(Error::Protocol)?;
    if let Some(d) = trace {
        d.record(match kind {
            "TranscriptInterim" => Event::Interim,
            "TranscriptText" => Event::Text,
            "TranscriptEndpoint" => Event::Endpoint,
            "TranscriptError" | "error" => Event::Error,
            _ => Event::Other,
        });
    }
    match kind {
        "TranscriptText" | "TranscriptInterim" => {
            let value = obj
                .get("data")
                .and_then(|v| v.as_str())
                .ok_or(Error::Protocol)?;
            if !value.trim().is_empty() {
                io.partial(value)
            }
            Ok(Update::Interim)
        }
        "TranscriptEndpoint" => {
            io.commit();
            Ok(Update::Endpoint)
        }
        "TranscriptError" | "error" => Err(Error::Service),
        _ => Ok(Update::Other),
    }
}

/// Keep reading while sending. A pause commits one segment, never the whole session.
/// After the end marker allow delayed corrections, with a fixed upper time bound.
async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    mut ws: WebSocketStream<S>,
    io: &mut Stream,
    trace: Option<&Diagnostics>,
) -> Result<()> {
    send(&mut ws, Message::text(KEEP)).await?;
    send(&mut ws, Message::binary(vec![0; PADDING])).await?;
    if let Some(d) = trace {
        d.ready();
    }
    io.ready();
    let period = Duration::from_secs(8);
    let mut keep = interval_at(Instant::now() + period, period);
    keep.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut draining = false;
    let mut had_audio = false;
    let mut end = Instant::now();
    let mut until = end;
    loop {
        tokio::select! {
            _=keep.tick(), if !draining => send(&mut ws,Message::text(KEEP)).await?,
            frame=io.recv(), if !draining => match frame {
                Some(samples)=>{
                    had_audio=true;
                    let bytes:Vec<u8>=samples.into_iter().flat_map(i16::to_le_bytes).collect();
                    send(&mut ws,Message::binary(bytes)).await?;
                }
                None=>{
                    if let Some(d)=trace{d.stop();}
                    if !had_audio{return Err(Error::EmptyAudio)}
                    send(&mut ws,Message::binary(vec![0;PADDING])).await?;
                    send(&mut ws,Message::text(FLUSH)).await?;
                    draining=true;
                    let now=Instant::now();
                    end=now+Duration::from_secs(5);
                    until=now+Duration::from_millis(1500);
                }
            },
            _=tokio::time::sleep_until(until), if draining => break,
            msg=ws.next()=>match msg.transpose().map_err(map_error)? {
                Some(Message::Text(text))=>{
                    let update=apply(io,&text,trace)?;
                    if draining {
                        until=match update {
                            Update::Endpoint=>end.min(Instant::now()+Duration::from_millis(350)),
                            Update::Interim=>end,
                            Update::Other=>until
                        }
                    }
                }
                Some(Message::Binary(_))=>{if let Some(d)=trace{d.record(Event::Binary);}}
                Some(Message::Close(frame)) if draining && frame.as_ref().is_none_or(|f|u16::from(f.code)==1000)=>break,
                Some(Message::Close(_))|None=>return Err(Error::Transport),
                Some(Message::Ping(_))=>{ws.flush().await.map_err(map_error)?;}
                _=>{}
            }
        }
    }
    let _ = timeout(Duration::from_millis(300), ws.close(None)).await;
    Ok(())
}

#[cfg(test)]
mod tests;
