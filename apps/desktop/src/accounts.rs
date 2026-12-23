//! The only owner of the sign-ins. A profile stays locked while it is open, so speech, correction and
//! the settings window all get the account from here.
use sona_anthropic::{AnthropicClient, AnthropicLogin, AnthropicOAuth};
use sona_core::{Error, Result, SecretStore};
use sona_credentials::Profile;
use sona_openai::{OpenAiClient, OpenAiLogin, OpenAiOAuth};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct Tickets {
    last: u64,
    /// Ticket of the stored sign-in, or of the sign-out that removed it.
    current: u64,
}

struct Vault {
    store: Box<dyn SecretStore>,
    tickets: Mutex<Tickets>,
}

impl Vault {
    fn new(store: impl SecretStore) -> Arc<Self> {
        Arc::new(Self {
            store: Box::new(store),
            tickets: Mutex::default(),
        })
    }

    fn tickets(&self) -> MutexGuard<'_, Tickets> {
        self.tickets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For the stored sign-in.
    fn current(self: &Arc<Self>) -> Access {
        let ticket = self.tickets().current;
        self.access(ticket)
    }

    /// For a new sign-in. The stored one stays valid until the new one is written.
    fn sign_in(self: &Arc<Self>) -> Access {
        let mut tickets = self.tickets();
        tickets.last += 1;
        self.access(tickets.last)
    }

    /// For a sign-out. Everybody else loses write access at once.
    fn sign_out(self: &Arc<Self>) -> Access {
        let mut tickets = self.tickets();
        tickets.last += 1;
        tickets.current = tickets.last;
        self.access(tickets.last)
    }

    fn access(self: &Arc<Self>, ticket: u64) -> Access {
        Access {
            vault: self.clone(),
            ticket,
        }
    }
}

/// Refuses to write once a newer sign-in or sign-out exists. Otherwise a late token refresh could
/// bring back an account that the user has left.
struct Access {
    vault: Arc<Vault>,
    ticket: u64,
}

impl Access {
    fn change(&self, change: impl FnOnce(&dyn SecretStore) -> Result<()>) -> Result<()> {
        let mut tickets = self.vault.tickets();
        if self.ticket < tickets.current {
            return Err(Error::Unauthorized);
        }
        change(self.vault.store.as_ref())?;
        tickets.current = self.ticket;
        Ok(())
    }
}

impl SecretStore for Access {
    fn read(&self) -> Result<Option<Vec<u8>>> {
        self.vault.store.read()
    }
    fn write(&self, data: &[u8]) -> Result<()> {
        self.change(|store| store.write(data))
    }
    fn delete(&self) -> Result<()> {
        self.change(|store| store.delete())
    }
}

struct Open<C> {
    vault: Option<Arc<Vault>>,
    /// Shared, because two clients would spend the same refresh token.
    client: Option<(u64, Arc<C>)>,
}

struct Account<C> {
    dir: PathBuf,
    service: &'static str,
    open: tokio::sync::Mutex<Open<C>>,
}

impl<C> Account<C> {
    fn new(dir: PathBuf, service: &'static str) -> Self {
        Self {
            dir,
            service,
            open: tokio::sync::Mutex::new(Open {
                vault: None,
                client: None,
            }),
        }
    }

    /// Opens the profile on first use. A failure is not kept, so the next call tries again.
    fn vault(&self, open: &mut Open<C>) -> Result<Arc<Vault>> {
        if let Some(vault) = &open.vault {
            return Ok(vault.clone());
        }
        let vault = Vault::new(Profile::open(&self.dir, self.service, true)?);
        open.vault = Some(vault.clone());
        Ok(vault)
    }

    async fn client(&self, create: impl FnOnce(Access) -> Result<C>) -> Result<Arc<C>> {
        let mut open = self.open.lock().await;
        let access = self.vault(&mut open)?.current();
        let ticket = access.ticket;
        if let Some((_, client)) = open.client.as_ref().filter(|(t, _)| *t == ticket) {
            return Ok(client.clone());
        }
        open.client = None;
        let client = Arc::new(create(access)?);
        open.client = Some((ticket, client.clone()));
        Ok(client)
    }

    /// Does not keep the account locked, because the user may take minutes in the browser.
    async fn sign_in(&self) -> Result<Access> {
        Ok(self.vault(&mut *self.open.lock().await)?.sign_in())
    }

    /// The guard keeps others from reading the sign-in until it is deleted.
    async fn sign_out(&self) -> Result<(Access, tokio::sync::MutexGuard<'_, Open<C>>)> {
        let mut open = self.open.lock().await;
        let access = self.vault(&mut open)?.sign_out();
        open.client = None;
        Ok((access, open))
    }
}

pub struct Accounts {
    openai: Account<OpenAiClient>,
    anthropic: Account<AnthropicClient>,
}

impl Accounts {
    /// `dir` must exist. It holds one directory per account.
    pub fn new(dir: &Path) -> Self {
        Self {
            openai: Account::new(dir.join("openai"), OpenAiLogin::SERVICE),
            anthropic: Account::new(dir.join("anthropic"), AnthropicLogin::SERVICE),
        }
    }

    pub async fn openai(&self) -> Result<Arc<OpenAiClient>> {
        self.openai
            .client(|access| OpenAiLogin::new(access).client())
            .await
    }

    pub async fn anthropic(&self) -> Result<Arc<AnthropicClient>> {
        self.anthropic
            .client(|access| AnthropicLogin::new(access).client())
            .await
    }
}

impl Accounts {
    /// Waits for the browser. Dropping the future cancels the sign-in and keeps the old account.
    pub async fn sign_in_openai(&self, oauth: OpenAiOAuth) -> Result<()> {
        let access = self.openai.sign_in().await?;
        oauth.finish(OpenAiLogin::new(access)).await.map(drop)
    }

    /// `code` is what the browser shows after the sign-in.
    pub async fn sign_in_anthropic(&self, oauth: AnthropicOAuth, code: &str) -> Result<()> {
        let access = self.anthropic.sign_in().await?;
        oauth
            .finish(code, &AnthropicLogin::new(access))
            .await
            .map(drop)
    }

    /// The inner result is the revocation at OpenAI, see `OpenAiLogin::sign_out`.
    pub async fn sign_out_openai(&self) -> Result<Option<Result<()>>> {
        let (access, _open) = self.openai.sign_out().await?;
        OpenAiLogin::new(access).sign_out().await
    }

    pub async fn sign_out_anthropic(&self) -> Result<()> {
        let (access, _open) = self.anthropic.sign_out().await?;
        AnthropicLogin::new(access).delete()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use sona_anthropic::RefreshStore;
    use sona_mock::MemoryStore;

    pub fn accounts() -> Accounts {
        let accounts = Accounts::new(Path::new("unused"));
        accounts.openai.open.try_lock().unwrap().vault = Some(Vault::new(MemoryStore::default()));
        accounts.anthropic.open.try_lock().unwrap().vault =
            Some(Vault::new(MemoryStore::default()));
        accounts
    }

    async fn stored(accounts: &Accounts) -> Option<Vec<u8>> {
        let open = accounts.anthropic.open.lock().await;
        open.vault.as_ref().unwrap().store.read().unwrap()
    }

    pub async fn sign_in_anthropic(accounts: &Accounts) {
        let access = accounts.anthropic.sign_in().await.unwrap();
        AnthropicLogin::new(access).save("r1").unwrap();
    }

    #[tokio::test]
    async fn speech_and_correction_share_one_client() {
        let accounts = accounts();
        assert!(matches!(
            accounts.anthropic().await,
            Err(Error::Unauthorized)
        ));
        let login = AnthropicLogin::new(accounts.anthropic.sign_in().await.unwrap());
        login.save("r1").unwrap();
        let first = accounts.anthropic().await.unwrap();
        login.save("r2").unwrap();
        assert!(Arc::ptr_eq(&first, &accounts.anthropic().await.unwrap()));
    }

    #[tokio::test]
    async fn a_new_sign_in_replaces_the_old_one_only_when_it_succeeds() {
        let accounts = accounts();
        let old = AnthropicLogin::new(accounts.anthropic.sign_in().await.unwrap());
        old.save("old").unwrap();
        let first = accounts.anthropic().await.unwrap();

        let new = AnthropicLogin::new(accounts.anthropic.sign_in().await.unwrap());
        old.save("old, rotated").unwrap();
        assert!(Arc::ptr_eq(&first, &accounts.anthropic().await.unwrap()));

        new.save("new").unwrap();
        let written = stored(&accounts).await;
        assert_eq!(old.save("late"), Err(Error::Unauthorized));
        assert_eq!(stored(&accounts).await, written);
        assert!(!Arc::ptr_eq(&first, &accounts.anthropic().await.unwrap()));
    }

    #[tokio::test]
    async fn nothing_brings_an_account_back_after_the_sign_out() {
        let accounts = accounts();
        let old = AnthropicLogin::new(accounts.anthropic.sign_in().await.unwrap());
        old.save("old").unwrap();
        let pending = AnthropicLogin::new(accounts.anthropic.sign_in().await.unwrap());

        accounts.sign_out_anthropic().await.unwrap();
        assert_eq!(old.save("late"), Err(Error::Unauthorized));
        assert_eq!(pending.save("late"), Err(Error::Unauthorized));
        assert_eq!(stored(&accounts).await, None);
        assert!(matches!(
            accounts.anthropic().await,
            Err(Error::Unauthorized)
        ));

        let again = AnthropicLogin::new(accounts.anthropic.sign_in().await.unwrap());
        again.save("again").unwrap();
        assert!(accounts.anthropic().await.is_ok());
    }

    #[tokio::test]
    async fn signing_out_without_a_sign_in_is_no_error() {
        let accounts = accounts();
        assert_eq!(accounts.sign_out_openai().await, Ok(None));
        assert_eq!(accounts.sign_out_anthropic().await, Ok(()));
    }
}
