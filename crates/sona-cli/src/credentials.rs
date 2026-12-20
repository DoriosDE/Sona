//! Optional explicit local broker. No shell, no secrets in argument lists or logs.
use sona_anthropic::{AccessToken, AnthropicClient};
use sona_core::{Error, Result};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{io::AsyncReadExt, process::Command};

const MAX_REPLY: u64 = 16384;

pub fn client(helper: Option<PathBuf>) -> Result<AnthropicClient> {
    let Some(path) = helper else {
        let token = std::env::var("SONA_VOICE_TOKEN").map_err(|_| Error::Unauthorized)?;
        return AnthropicClient::new(&token);
    };
    if !path.is_absolute() || !path.is_file() {
        return Err(Error::Protocol);
    }
    #[cfg(windows)]
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(Error::Protocol);
    }
    Ok(AnthropicClient::with_source(Arc::new(move || {
        request(path.clone())
    })))
}

async fn request(path: PathBuf) -> Result<AccessToken> {
    let mut child = Command::new(path)
        .env_remove("SONA_VOICE_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Error::Worker)?;
    let mut data = Vec::new();
    child
        .stdout
        .take()
        .ok_or(Error::Worker)?
        .take(MAX_REPLY + 1)
        .read_to_end(&mut data)
        .await
        .map_err(|_| Error::Worker)?;
    if data.len() > MAX_REPLY as usize {
        return Err(Error::Protocol);
    }
    let status = child.wait().await.map_err(|_| Error::Worker)?;
    match status.code() {
        Some(0) => decode(&data),
        Some(75) => Err(Error::Transport),
        _ => Err(Error::Unauthorized),
    }
}

fn decode(data: &[u8]) -> Result<AccessToken> {
    let obj: serde_json::Value = serde_json::from_slice(data).map_err(|_| Error::Protocol)?;
    let fields = obj.as_object().ok_or(Error::Protocol)?;
    if fields.len() != 2 {
        return Err(Error::Protocol);
    }
    let t = obj["access_token"].as_str().ok_or(Error::Protocol)?;
    let seconds = obj["expires_at"].as_u64().ok_or(Error::Protocol)?;
    let expiry = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .ok_or(Error::Protocol)?;
    if expiry <= SystemTime::now() {
        return Err(Error::Unauthorized);
    }
    AccessToken::new(t, Some(expiry))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_current_access_token_is_accepted() {
        assert!(decode(br#"{"access_token":"sample","expires_at":4102444800}"#).is_ok());
        assert!(matches!(
            decode(br#"{"access_token":"sample","expires_at":1}"#),
            Err(Error::Unauthorized)
        ));
        assert!(decode(
            br#"{"access_token":"sample","expires_at":4102444800,"refresh_token":"forbidden"}"#
        )
        .is_err());
        assert!(decode(br#"{"access_token":"sample","expires_at":"never"}"#).is_err());
        assert!(decode(b"bad json").is_err());
    }
    #[test]
    fn command_paths_must_be_absolute() {
        assert!(matches!(
            client(Some("relative".into())),
            Err(Error::Protocol)
        ));
    }
}
