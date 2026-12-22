//! Dialogs for the Claude login. The profile itself belongs to sona-credentials.
use sona_anthropic::AnthropicOAuth;
use sona_core::{Error, Result};
use sona_credentials::anthropic::Profile;
use std::path::PathBuf;
use zeroize::Zeroizing;

pub async fn manage(mode: &str, dir: PathBuf) -> Result<()> {
    let profile = Profile::open(dir, true)?;
    match mode {
        "status" => {
            println!("{}", profile.status()?);
            return Ok(());
        }
        "migrate" => {
            profile.migrate()?;
            println!("Verified secure storage. Legacy file removed.");
            return Ok(());
        }
        "logout" => {
            profile.logout()?;
            println!("Local login removed. No remote revocation.");
            return Ok(());
        }
        "login" => (),
        _ => return Err(Error::Protocol),
    }
    profile.reject_legacy()?;
    if profile.is_signed_in()? {
        eprintln!("Successful login replaces the stored grant.");
    }
    let store = profile.into_store(AnthropicOAuth::CLIENT_ID.into());
    let login = AnthropicOAuth::start()?;
    eprintln!(
        "Sona uses the Claude Code client ID. Only continue with authorization from Anthropic.
Sona stores the refresh token in the system credential store.
Open this link in your browser and sign in to Claude:
{}",
        login.authorization_url()
    );
    let code = Zeroizing::new(
        rpassword::prompt_password("Paste the authorization code here (hidden): ")
            .map_err(|_| Error::Worker)?,
    );
    login.finish(&code, &store).await?;
    eprintln!("Sona login saved. Voice access has not been tested.");
    Ok(())
}
