//! Server events of a transcription session.
use crate::failure::error_code;
use serde_json::Value;
use sona_core::{Error, Result, Stream};

/// One committed stretch of audio. Results of different items may arrive out of order.
struct Item {
    id: String,
    text: String,
    done: bool,
}

#[derive(Default)]
pub(super) struct Transcript {
    items: Vec<Item>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Update {
    /// The server accepted a stretch of audio.
    Committed,
    /// The final commit found no new audio.
    Empty,
    Text,
    Other,
}

/// True once the server accepted the session settings. A rejected token arrives here,
/// the upgrade itself succeeds with any token.
pub(super) fn opened(text: &str, failure: &mut Option<String>) -> Result<bool> {
    let event: Value = serde_json::from_str(text).map_err(|_| Error::Protocol)?;
    match event["type"].as_str().ok_or(Error::Protocol)? {
        "session.updated" => Ok(true),
        "error" => {
            let code = error_code(&event).unwrap_or("unknown");
            *failure = Some(code.to_owned());
            Err(match code {
                "invalid_jwt" | "invalid_api_key" | "token_expired" => Error::Unauthorized,
                _ => Error::Service,
            })
        }
        _ => Ok(false),
    }
}

impl Transcript {
    pub(super) fn settled(&self) -> bool {
        self.items.is_empty()
    }

    /// `failure` receives the server's error code, never its message.
    pub(super) fn apply(
        &mut self,
        io: &Stream,
        text: &str,
        failure: &mut Option<String>,
    ) -> Result<Update> {
        let event: Value = serde_json::from_str(text).map_err(|_| Error::Protocol)?;
        let field = |name: &str| event[name].as_str().ok_or(Error::Protocol);
        match field("type")? {
            "input_audio_buffer.committed" => {
                self.item(field("item_id")?);
                Ok(Update::Committed)
            }
            "conversation.item.input_audio_transcription.delta" => {
                let delta = event["delta"].as_str().unwrap_or_default();
                self.item(field("item_id")?).text.push_str(delta);
                self.show(io);
                Ok(Update::Text)
            }
            "conversation.item.input_audio_transcription.completed" => {
                let transcript = field("transcript")?.to_owned();
                let item = self.item(field("item_id")?);
                item.text = transcript;
                item.done = true;
                self.show(io);
                Ok(Update::Text)
            }
            "error" | "conversation.item.input_audio_transcription.failed" => {
                let code = error_code(&event).unwrap_or("unknown");
                if code == "input_audio_buffer_commit_empty" {
                    return Ok(Update::Empty);
                }
                *failure = Some(code.to_owned());
                Err(Error::Service)
            }
            _ => Ok(Update::Other),
        }
    }

    fn item(&mut self, id: &str) -> &mut Item {
        let at = self.items.iter().position(|i| i.id == id);
        let at = at.unwrap_or_else(|| {
            self.items.push(Item {
                id: id.to_owned(),
                text: String::new(),
                done: false,
            });
            self.items.len() - 1
        });
        &mut self.items[at]
    }

    /// Commit finished items from the front, show the rest as preview.
    fn show(&mut self, io: &Stream) {
        while self.items.first().is_some_and(|i| i.done) {
            io.partial(&self.items.remove(0).text);
            io.commit();
        }
        let rest: Vec<&str> = self.items.iter().map(|i| i.text.as_str()).collect();
        io.partial(&rest.join(" "));
    }
}
