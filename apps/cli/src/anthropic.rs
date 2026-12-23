//! Dialogs for the Claude login. The stored login itself belongs to sona-anthropic.
use sona_anthropic::{AnthropicClient, AnthropicLogin, AnthropicOAuth};
use sona_core::{Error, Result};
use sona_credentials::Profile;
use std::path::Path;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use zeroize::Zeroizing;

fn open(dir: &Path, create: bool) -> Result<AnthropicLogin> {
    Profile::open(dir, AnthropicLogin::SERVICE, create).map(AnthropicLogin::new)
}

pub fn client(dir: &Path) -> Result<AnthropicClient> {
    open(dir, false)?.client()
}

pub async fn manage(mode: &str, dir: &Path) -> Result<()> {
    let login = open(dir, true)?;
    match mode {
        "status" => {
            if login.is_signed_in()? {
                let expiry = login
                    .access_expires_at()?
                    .and_then(|t| OffsetDateTime::from(t).format(&Rfc3339).ok())
                    .unwrap_or("unknown".into());
                println!("Refresh token stored. Last access token expiry (UTC): {expiry}. Remote validity not checked.");
            } else {
                println!("No stored login.");
            }
            return Ok(());
        }
        "logout" => {
            login.delete()?;
            println!("Local login removed. No remote revocation.");
            return Ok(());
        }
        "login" => {}
        _ => return Err(Error::Protocol),
    }
    if login.is_signed_in()? {
        eprintln!("Successful login replaces the stored grant.");
    }
    let oauth = AnthropicOAuth::start()?;
    eprintln!(
        "Sona uses the Claude Code client ID. Only continue with authorization from Anthropic.
Sona stores the refresh token in the system credential store.
Open this link in your browser and sign in to Claude:
{}",
        oauth.authorization_url()
    );
    let code = Zeroizing::new(
        rpassword::prompt_password("Paste the authorization code here (hidden): ")
            .map_err(|_| Error::Worker)?,
    );
    oauth.finish(&code, &login).await?;
    eprintln!("Sona login saved. Voice access has not been tested.");
    Ok(())
}
