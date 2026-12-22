//! The ChatGPT login: account id and refresh token.
use crate::{open_profile, SecureStorage};
use serde::{Deserialize, Serialize};
use sona_core::{Error, Result};
use sona_openai::{OpenAiAccount, OpenAiClient, OpenAiSource, RefreshStore};
use std::{fs::File, path::Path, sync::Arc};
use zeroize::Zeroize;

const SERVICE: &str = "sona.openai.oauth.v1";

/// What the profile keeps: the ChatGPT account id and the refresh token.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

impl Drop for Record {
    fn drop(&mut self) {
        if let Some(t) = &mut self.refresh_token {
            t.zeroize();
        }
    }
}

impl Record {
    fn account(&self) -> OpenAiAccount {
        OpenAiAccount {
            account_id: self.account_id.clone(),
        }
    }
}

/// The credential store of one profile directory, shared with the refresh-token saver.
/// The profile stays locked as long as a client can still save a rotated token.
#[derive(Clone)]
pub struct Store {
    storage: Arc<dyn SecureStorage>,
    _lock: Arc<File>,
}

impl Store {
    /// A record of an older Sona (dynamic registration) counts as signed out.
    fn load(&self) -> Result<Option<Record>> {
        let Some(bytes) = self.storage.read()? else {
            return Ok(None);
        };
        let bytes = zeroize::Zeroizing::new(bytes);
        Ok(serde_json::from_slice(&bytes).ok())
    }

    /// Writes and reads back, so a silently failing store is noticed.
    fn commit(&self, record: &Record) -> Result<()> {
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(record).map_err(|_| Error::Storage)?);
        self.storage.write(&bytes)?;
        let stored = zeroize::Zeroizing::new(self.storage.read()?.ok_or(Error::Storage)?);
        if *stored != *bytes {
            return Err(Error::Storage);
        }
        Ok(())
    }
}

impl RefreshStore for Store {
    /// A rotated refresh token for the stored login.
    fn save(&self, refresh: &str) -> Result<()> {
        let mut record = self.load()?.ok_or(Error::Storage)?;
        record.refresh_token.zeroize();
        record.refresh_token = Some(refresh.to_owned());
        self.commit(&record)
    }

    /// A new login, or a refresh that returned another account id.
    fn save_login(&self, account: &OpenAiAccount, refresh: &str) -> Result<()> {
        self.commit(&Record {
            account_id: account.account_id.clone(),
            refresh_token: Some(refresh.to_owned()),
        })
    }
}

pub struct Profile {
    store: Store,
}

impl Profile {
    pub fn open(dir: &Path, create: bool) -> Result<Self> {
        let (storage, lock) = open_profile(dir, SERVICE, create)?;
        let store = Store {
            storage: Arc::from(storage),
            _lock: Arc::new(lock),
        };
        Ok(Self { store })
    }

    pub fn load(&self) -> Result<Option<Record>> {
        self.store.load()
    }

    /// Saves a new login and later refresh tokens.
    pub fn store(&self) -> Store {
        self.store.clone()
    }

    pub fn delete(&self) -> Result<()> {
        self.store.storage.delete()
    }

    pub fn client(&self) -> Result<OpenAiClient> {
        let record = self.store.load()?.ok_or(Error::Unauthorized)?;
        let refresh = record.refresh_token.clone().ok_or(Error::Unauthorized)?;
        let source = OpenAiSource::new(&record.account(), refresh, self.store.clone())?;
        Ok(OpenAiClient::with_source(Arc::new(source)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_profile_dir, lock_dir, memory::Memory};
    use std::path::PathBuf;

    fn fixture(name: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("sona-openai-{name}-{}", std::process::id()));
        create_profile_dir(&dir).unwrap();
        let lock = lock_dir(&dir).unwrap();
        let store = Store {
            storage: Arc::new(Memory::default()),
            _lock: Arc::new(lock),
        };
        (store, dir)
    }
    fn cleanup(store: Store, dir: PathBuf) {
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn login_and_rotation_keep_the_account_id() {
        let (store, dir) = fixture("rotation");
        assert!(store.save("r0").is_err(), "no login yet");
        let account = OpenAiAccount {
            account_id: Some("acc-1".into()),
        };
        store.save_login(&account, "r1").unwrap();
        store.save("r2").unwrap();
        let r = store.load().unwrap().unwrap();
        assert_eq!(r.refresh_token.as_deref(), Some("r2"));
        assert_eq!(r.account(), account);

        let moved = OpenAiAccount {
            account_id: Some("acc-2".into()),
        };
        store.save_login(&moved, "r3").unwrap();
        assert_eq!(store.load().unwrap().unwrap().account(), moved);
        cleanup(store, dir);
    }

    #[test]
    fn records_of_the_registered_login_count_as_signed_out() {
        let (store, dir) = fixture("registered");
        store
            .storage
            .write(br#"{"host_id":"h","client_id":"oaiapp_1","subject":"u","refresh_token":"r"}"#)
            .unwrap();
        assert!(store.load().unwrap().is_none());
        assert!(store.save("r2").is_err());
        cleanup(store, dir);
    }

    #[test]
    fn a_client_keeps_the_profile_locked() {
        let (store, dir) = fixture("lock");
        store.save_login(&OpenAiAccount::default(), "r1").unwrap();
        let profile = Profile { store };
        let client = profile.client().unwrap();
        drop(profile);
        assert!(matches!(lock_dir(&dir), Err(Error::ProfileBusy)));
        drop(client);
        assert!(lock_dir(&dir).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
