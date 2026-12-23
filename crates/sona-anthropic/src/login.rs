//! The stored Claude login: refresh token and last known access expiry.
use crate::{AnthropicClient, AnthropicOAuth, AnthropicSource, RefreshStore};
use serde::{Deserialize, Serialize};
use sona_core::{Error, Result, SecretStore};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    refresh_token: String,
    access_expires_at: Option<u64>,
}

impl Drop for Record {
    fn drop(&mut self) {
        self.refresh_token.zeroize();
    }
}

/// Clones share the store. It stays open as long as a client can still save a rotated token.
#[derive(Clone)]
pub struct AnthropicLogin {
    store: Arc<dyn SecretStore>,
}

impl AnthropicLogin {
    /// Name of the entry in the secure storage.
    pub const SERVICE: &'static str = "sona.anthropic.oauth.v1";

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

    pub fn is_signed_in(&self) -> Result<bool> {
        Ok(self.load()?.is_some())
    }

    /// Expiry of the last issued access token, if known.
    pub fn access_expires_at(&self) -> Result<Option<SystemTime>> {
        Ok(self
            .load()?
            .and_then(|r| r.access_expires_at)
            .and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s))))
    }

    fn source(&self) -> Result<Arc<AnthropicSource>> {
        let record = self.load()?.ok_or(Error::Unauthorized)?;
        AnthropicSource::new(
            AnthropicOAuth::CLIENT_ID.into(),
            record.refresh_token.clone(),
            self.clone(),
        )
        .map(Arc::new)
    }

    pub fn client(&self) -> Result<AnthropicClient> {
        self.source().map(|s| AnthropicClient::with_source(s))
    }

    /// For mobile hosts: renews only on demand.
    pub fn on_demand_client(&self) -> Result<AnthropicClient> {
        self.source()
            .map(|s| AnthropicClient::with_on_demand_source(s))
    }

    pub fn delete(&self) -> Result<()> {
        self.store.delete()
    }
}

impl RefreshStore for AnthropicLogin {
    fn save(&self, refresh: &str) -> Result<()> {
        self.issued(refresh, None, true)
    }
    fn issued(&self, refresh: &str, expiry: Option<SystemTime>, _: bool) -> Result<()> {
        let record = Record {
            refresh_token: refresh.into(),
            access_expires_at: expiry
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs()),
        };
        let bytes = Zeroizing::new(serde_json::to_vec(&record).map_err(|_| Error::Storage)?);
        self.store.write(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_mock::MemoryStore;

    #[test]
    fn login_rotation_expiry_and_delete() {
        let login = AnthropicLogin::new(MemoryStore::default());
        assert!(!login.is_signed_in().unwrap());
        assert!(matches!(login.client(), Err(Error::Unauthorized)));
        login.save("r1").unwrap();
        assert_eq!(login.access_expires_at(), Ok(None));
        let expiry = UNIX_EPOCH + Duration::from_secs(7200);
        login.issued("r2", Some(expiry), false).unwrap();
        assert_eq!(login.load().unwrap().unwrap().refresh_token, "r2");
        assert_eq!(login.access_expires_at(), Ok(Some(expiry)));
        login.delete().unwrap();
        assert!(!login.is_signed_in().unwrap());
    }

    #[test]
    fn an_unreadable_record_counts_as_signed_out() {
        let store = MemoryStore::default();
        store.write(b"{}").unwrap();
        let login = AnthropicLogin::new(store);
        assert!(!login.is_signed_in().unwrap());
        login.save("r1").unwrap();
        assert!(login.is_signed_in().unwrap());
    }
}
