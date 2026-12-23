//! The stored ChatGPT login: account id and refresh token.
use crate::{revoke, OpenAiAccount, OpenAiClient, OpenAiSource, RefreshStore};
use serde::{Deserialize, Serialize};
use sona_core::{Error, Result, SecretStore};
use std::sync::Arc;
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account_id: Option<String>,
    refresh_token: String,
}

impl Drop for Record {
    fn drop(&mut self) {
        self.refresh_token.zeroize();
    }
}

impl Record {
    fn account(&self) -> OpenAiAccount {
        OpenAiAccount {
            account_id: self.account_id.clone(),
        }
    }
}

/// Clones share the store. It stays open as long as a client can still save a rotated token.
#[derive(Clone)]
pub struct OpenAiLogin {
    store: Arc<dyn SecretStore>,
}

impl OpenAiLogin {
    /// Name of the entry in the secure storage.
    pub const SERVICE: &'static str = "sona.openai.oauth.v1";

    pub fn new(store: impl SecretStore) -> Self {
        Self {
            store: Arc::new(store),
        }
    }

    /// An unreadable record counts as signed out, so a new login can replace it.
    fn load(&self) -> Result<Option<Record>> {
        let bytes = self.store.read()?.map(Zeroizing::new);
        Ok(bytes.and_then(|b| serde_json::from_slice(&b).ok()))
    }

    /// The signed-in account, or None without a login.
    pub fn account(&self) -> Result<Option<OpenAiAccount>> {
        Ok(self.load()?.map(|r| r.account()))
    }

    pub fn client(&self) -> Result<OpenAiClient> {
        let record = self.load()?.ok_or(Error::Unauthorized)?;
        let source = OpenAiSource::new(
            &record.account(),
            record.refresh_token.clone(),
            self.clone(),
        )?;
        Ok(OpenAiClient::with_source(Arc::new(source)))
    }

    /// Revokes at OpenAI and always removes the local login, even an unreadable one. The inner
    /// result is the revocation, None means that no usable login was stored.
    pub async fn sign_out(&self) -> Result<Option<Result<()>>> {
        let revoked = match self.load() {
            Ok(Some(record)) => Some(revoke(&record.refresh_token).await),
            _ => None,
        };
        self.store.delete()?;
        Ok(revoked)
    }
}

impl RefreshStore for OpenAiLogin {
    /// A rotated refresh token for the stored login.
    fn save(&self, refresh: &str) -> Result<()> {
        let account = self.account()?.ok_or(Error::Storage)?;
        self.save_login(&account, refresh)
    }

    /// A new login, or a refresh that returned another account id.
    fn save_login(&self, account: &OpenAiAccount, refresh: &str) -> Result<()> {
        let record = Record {
            account_id: account.account_id.clone(),
            refresh_token: refresh.to_owned(),
        };
        let bytes = Zeroizing::new(serde_json::to_vec(&record).map_err(|_| Error::Storage)?);
        self.store.write(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_mock::MemoryStore;

    fn account(id: &str) -> OpenAiAccount {
        OpenAiAccount {
            account_id: Some(id.into()),
        }
    }

    #[test]
    fn login_and_rotation_keep_the_account_id() {
        let login = OpenAiLogin::new(MemoryStore::default());
        assert!(login.save("r0").is_err(), "no login yet");
        login.save_login(&account("acc-1"), "r1").unwrap();
        login.save("r2").unwrap();
        assert_eq!(login.load().unwrap().unwrap().refresh_token, "r2");
        assert_eq!(login.account(), Ok(Some(account("acc-1"))));
        login.save_login(&account("acc-2"), "r3").unwrap();
        assert_eq!(login.account(), Ok(Some(account("acc-2"))));
    }

    #[tokio::test]
    async fn sign_out_deletes_an_entry_that_cannot_be_read() {
        struct Broken(MemoryStore);
        impl SecretStore for Broken {
            fn read(&self) -> Result<Option<Vec<u8>>> {
                Err(Error::Storage)
            }
            fn write(&self, data: &[u8]) -> Result<()> {
                self.0.write(data)
            }
            fn delete(&self) -> Result<()> {
                self.0.delete()
            }
        }
        let store = MemoryStore::default();
        store.write(b"sealed with a lost key").unwrap();
        let login = OpenAiLogin::new(Broken(store.clone()));
        assert_eq!(login.account(), Err(Error::Storage));
        assert_eq!(login.sign_out().await, Ok(None));
        assert_eq!(store.read(), Ok(None));
    }

    #[tokio::test]
    async fn an_unreadable_record_counts_as_signed_out() {
        let store = MemoryStore::default();
        store.write(b"{}").unwrap();
        let login = OpenAiLogin::new(store.clone());
        assert_eq!(login.account(), Ok(None));
        assert!(matches!(login.client(), Err(Error::Unauthorized)));
        assert_eq!(login.sign_out().await, Ok(None));
        assert_eq!(store.read(), Ok(None));
    }
}
