use super::{
    audio::Resampler,
    events::{opened, Transcript, Update},
    OpenAiStt,
};
use crate::{auth::Token, failure::error_detail, oauth::USER_AGENT};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sona_core::{Error, Result, ServiceAccess, Stream};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::{sleep_until, timeout, Duration, Instant},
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

const ENDPOINT: &str = "wss://api.openai.com/v1/realtime?intent=transcription";
/// Streams text while the user speaks. Never replaced by another model.
const MODEL: &str = "gpt-live-transcribe";
const MAX_MESSAGE: usize = 256 * 1024;
const OPEN_TIMEOUT: Duration = Duration::from_secs(12);
/// Below the 20 seconds the core allows for finishing.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(15);

impl OpenAiStt {
    pub(super) async fn stream(&self, io: &mut Stream) -> Result<()> {
        let start = Instant::now();
        let language = io.language().to_owned();
        let language = language.as_str();
        // Retry only until the session is accepted. Never replay speech after a connection loss.
        let opening = self.handshake(|req| async move {
            let config = WebSocketConfig::default()
                .max_message_size(Some(MAX_MESSAGE))
                .max_frame_size(Some(MAX_MESSAGE));
            let (mut ws, _) = connect_async_tls_with_config(req, Some(config), true, Some(tls()?))
                .await
                .map_err(|e| self.refused(e))?;
            self.begin(&mut ws, language).await?;
            Ok(ws)
        });
        let result = timeout(OPEN_TIMEOUT, opening)
            .await
            .unwrap_or(Err(Error::Timeout));
        self.client.record_stt(match &result {
            Ok(_) => ServiceAccess::Available,
            Err(Error::Unauthorized) => ServiceAccess::Unauthorized,
            Err(Error::Rejected(403)) => ServiceAccess::Forbidden,
            Err(_) => ServiceAccess::Unavailable,
        });
        let ws = result?;
        self.note(|r| {
            r.ready = Some(start.elapsed());
            r.failure = None;
        });
        self.exchange(ws, io).await
    }

    async fn handshake<T, F, Fut>(&self, mut open: F) -> Result<T>
    where
        F: FnMut(Request) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let auth = &self.client.auth;
        let token = auth.acquire(None).await?;
        match open(self.request(&token)?).await {
            Err(Error::Unauthorized) if auth.can_renew() => {
                let fresh = auth.acquire(Some(&token)).await?;
                let retry = open(self.request(&fresh)?).await;
                if matches!(retry, Err(Error::Unauthorized)) {
                    auth.denied().await;
                }
                retry
            }
            Err(Error::Unauthorized) => {
                auth.denied().await;
                Err(Error::Unauthorized)
            }
            other => other,
        }
    }

    fn request(&self, token: &Token) -> Result<Request> {
        let mut req = ENDPOINT
            .into_client_request()
            .map_err(|_| Error::Protocol)?;
        let headers = req.headers_mut();
        headers.insert(header::AUTHORIZATION, token.header.clone());
        headers.insert(header::USER_AGENT, HeaderValue::from_static(USER_AGENT));
        if let Some(id) = self.client.auth.account_id() {
            let id = HeaderValue::from_str(&id).map_err(|_| Error::Protocol)?;
            headers.insert("chatgpt-account-id", id);
        }
        Ok(req)
    }

    fn refused(&self, e: WsError) -> Error {
        let WsError::Http(response) = e else {
            return Error::Transport;
        };
        let status = response.status().as_u16();
        let body = response.body().as_deref().unwrap_or_default();
        self.note(|r| r.failure = Some(error_detail(status, body)));
        match status {
            401 => Error::Unauthorized,
            code => Error::Rejected(code),
        }
    }

    /// Apply the settings and wait until the server accepts them.
    async fn begin<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        ws: &mut WebSocketStream<S>,
        language: &str,
    ) -> Result<()> {
        send(ws, settings(language)).await?;
        loop {
            match ws.next().await.transpose().map_err(|_| Error::Transport)? {
                Some(Message::Text(text)) => {
                    let mut failure = None;
                    let result = opened(&text, &mut failure);
                    if failure.is_some() {
                        self.note(|r| r.failure = failure);
                    }
                    if result? {
                        return Ok(());
                    }
                }
                Some(Message::Ping(_)) => ws.flush().await.map_err(|_| Error::Transport)?,
                Some(Message::Close(_)) | None => return Err(Error::Transport),
                _ => {}
            }
        }
    }

    /// Keep reading while sending. The whole recording is one item, committed at the end.
    async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        mut ws: WebSocketStream<S>,
        io: &mut Stream,
    ) -> Result<()> {
        let ready = Instant::now();
        io.ready();
        let mut transcript = Transcript::default();
        let mut resampler = Resampler::default();
        let mut stopped: Option<Instant> = None;
        let mut had_audio = false;
        // The final commit was answered, no further item can follow.
        let mut closed = false;
        let mut deadline = ready;
        while !(closed && transcript.settled()) {
            tokio::select! {
                frame = io.recv(), if stopped.is_none() => match frame {
                    Some(samples) => {
                        had_audio = true;
                        let audio = STANDARD.encode(resampler.encode(&samples));
                        let append = json!({"type": "input_audio_buffer.append", "audio": audio});
                        send(&mut ws, append).await?;
                    }
                    None => {
                        if !had_audio {
                            return Err(Error::EmptyAudio);
                        }
                        send(&mut ws, json!({"type": "input_audio_buffer.commit"})).await?;
                        let now = Instant::now();
                        stopped = Some(now);
                        deadline = now + DRAIN_TIMEOUT;
                    }
                },
                _ = sleep_until(deadline), if stopped.is_some() => {
                    return Err(Error::Timeout);
                }
                msg = ws.next() => match msg.transpose().map_err(|_| Error::Transport)? {
                    Some(Message::Text(text)) => {
                        let mut failure = None;
                        let update = transcript.apply(io, &text, &mut failure);
                        if failure.is_some() {
                            self.note(|r| r.failure = failure);
                        }
                        match update? {
                            Update::Committed | Update::Empty => closed |= stopped.is_some(),
                            Update::Text => self.note(|r| {
                                r.first_text = r.first_text.or(Some(ready.elapsed()));
                                r.live_texts += u32::from(stopped.is_none());
                            }),
                            Update::Other => {}
                        }
                    }
                    Some(Message::Ping(_)) => ws.flush().await.map_err(|_| Error::Transport)?,
                    Some(Message::Close(_)) | None => return Err(Error::Transport),
                    _ => {}
                }
            }
        }
        self.note(|r| r.finish = stopped.map(|t| t.elapsed()));
        let _ = timeout(Duration::from_millis(300), ws.close(None)).await;
        Ok(())
    }
}

/// The model does not support voice activity detection, Sona commits the audio itself.
fn settings(language: &str) -> Value {
    json!({
        "type": "session.update",
        "session": {
            "type": "transcription",
            "audio": {"input": {
                "format": {"type": "audio/pcm", "rate": 24000},
                "transcription": {"model": MODEL, "languages": [language]},
                "turn_detection": null,
            }},
        },
    })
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

async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    ws: &mut WebSocketStream<S>,
    event: Value,
) -> Result<()> {
    timeout(
        Duration::from_secs(4),
        ws.send(Message::text(event.to_string())),
    )
    .await
    .map_err(|_| Error::Timeout)?
    .map_err(|_| Error::Transport)
}

#[cfg(test)]
mod tests;
