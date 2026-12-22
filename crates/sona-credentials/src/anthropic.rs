//! The Claude login. One profile lock across login, exchange, migration and logout.
use crate::{check, open_profile, SecureStorage};
use serde::{Deserialize, Serialize};
use sona_anthropic::{AnthropicClient, AnthropicSource, RefreshStore};
use sona_core::{Error, Result};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    client_id: String,
    refresh_token: String,
    #[serde(default)]
    access_expires_at: Option<i64>,
}
impl Drop for Record {
    fn drop(&mut self) {
        self.refresh_token.zeroize();
    }
}

impl Record {
    fn decode(bytes: &[u8]) -> Result<Self> {
        let r: Self = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
        for v in [&r.client_id, &r.refresh_token] {
            if v.is_empty() || v.len() > 16384 || !v.bytes().all(|c| c.is_ascii_graphic()) {
                return Err(Error::Storage);
            }
        }
        Ok(r)
    }
}

pub struct Profile {
    dir: PathBuf,
    storage: Box<dyn SecureStorage>,
    _lock: File,
}
pub struct Store {
    profile: Profile,
    client_id: String,
}

impl Profile {
    pub fn open(dir: PathBuf, create: bool) -> Result<Self> {
        let (storage, lock) = open_profile(&dir, "sona.anthropic.oauth.v1", create)?;
        Ok(Self {
            dir,
            storage,
            _lock: lock,
        })
    }
    pub fn is_signed_in(&self) -> Result<bool> {
        Ok(self.load()?.is_some())
    }
    /// Fails while a plaintext file of an older Sona still has to be migrated.
    pub fn reject_legacy(&self) -> Result<()> {
        match self.legacy()? {
            Some(_) => Err(Error::LegacyGrant),
            None => Ok(()),
        }
    }
    /// Saves the grants of a client. Keeps the profile locked.
    pub fn into_store(self, client_id: String) -> Store {
        Store {
            profile: self,
            client_id,
        }
    }
    fn legacy(&self) -> Result<Option<PathBuf>> {
        let path = self.dir.join("oauth.json");
        match path.symlink_metadata() {
            Ok(_) => {
                check(&path, false)?;
                Ok(Some(path))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Err(Error::Storage),
        }
    }
    fn load(&self) -> Result<Option<Record>> {
        self.storage
            .read()?
            .map(|bytes| Record::decode(&Zeroizing::new(bytes)))
            .transpose()
    }
    fn commit(&self, record: &Record) -> Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(record).map_err(|_| Error::Storage)?);
        self.storage.write(&bytes)?;
        let stored = Zeroizing::new(self.storage.read()?.ok_or(Error::Storage)?);
        if *stored != *bytes {
            return Err(Error::Storage);
        }
        Ok(())
    }
    fn read_legacy(&self, path: &Path) -> Result<Record> {
        let mut bytes = Zeroizing::new(Vec::new());
        File::open(path)
            .and_then(|f| f.take(65537).read_to_end(&mut bytes))
            .map_err(|_| Error::Storage)?;
        if bytes.len() > 65536 {
            return Err(Error::Storage);
        }
        let mut old = Record::decode(&bytes)?;
        old.access_expires_at = None;
        Ok(old)
    }
    pub fn migrate(&self) -> Result<()> {
        let path = self.legacy()?.ok_or(Error::Unauthorized)?;
        let old = self.read_legacy(&path)?;
        if let Some(current) = self.load()? {
            if current.client_id != old.client_id || current.refresh_token != old.refresh_token {
                return Err(Error::Conflict);
            }
        } else {
            self.commit(&old)?;
        }
        fs::remove_file(path).map_err(|_| Error::Storage)
    }
    pub fn logout(&self) -> Result<()> {
        let legacy = self.legacy()?;
        if let Some(path) = &legacy {
            self.read_legacy(path)?;
        }
        self.storage.delete()?;
        if let Some(data) = self.storage.read()? {
            drop(Zeroizing::new(data));
            return Err(Error::Storage);
        }
        if let Some(path) = legacy {
            fs::remove_file(path).map_err(|_| Error::Storage)?;
        }
        Ok(())
    }
    pub fn status(&self) -> Result<String> {
        let mut s = match self.load()? {
            None => "No stored login.".to_string(),
            Some(r) => {
                let expiry = r
                    .access_expires_at
                    .and_then(|ts| time::OffsetDateTime::from_unix_timestamp(ts).ok());
                let when = expiry
                    .and_then(|t| {
                        t.format(&time::format_description::well_known::Rfc3339)
                            .ok()
                    })
                    .unwrap_or("unknown".into());
                format!("Refresh token stored. Last access token expiry (UTC): {when}. Remote validity not checked.")
            }
        };
        if self.legacy()?.is_some() {
            s.push_str(" Plaintext oauth.json present. Run migrate or logout.");
        }
        Ok(s)
    }
}

impl RefreshStore for Store {
    fn save(&self, refresh: &str) -> Result<()> {
        self.issued(refresh, None, true)
    }
    fn issued(&self, refresh: &str, expiry: Option<SystemTime>, _: bool) -> Result<()> {
        self.profile.commit(&Record {
            client_id: self.client_id.clone(),
            refresh_token: refresh.into(),
            access_expires_at: expiry
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| d.as_secs().try_into().ok()),
        })
    }
}

pub fn client(dir: PathBuf) -> Result<AnthropicClient> {
    let profile = Profile::open(dir, false)?;
    profile.reject_legacy()?;
    let mut record = profile.load()?.ok_or(Error::Unauthorized)?;
    let store = profile.into_store(record.client_id.clone());
    Ok(AnthropicClient::with_source(Arc::new(
        AnthropicSource::new(
            record.client_id.clone(),
            std::mem::take(&mut record.refresh_token),
            store,
        )?,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_profile_dir, lock_dir, memory::Memory, private_options};
    use std::{io::Write, time::Duration};

    fn fixture(name: &str, storage: impl SecureStorage) -> Profile {
        let dir = std::env::temp_dir().join(format!("sona-{name}-{}", std::process::id()));
        create_profile_dir(&dir).unwrap();
        let lock = lock_dir(&dir).unwrap();
        Profile {
            dir,
            storage: Box::new(storage),
            _lock: lock,
        }
    }
    fn legacy(profile: &Profile) -> PathBuf {
        let path = profile.dir.join("oauth.json");
        private_options()
            .create_new(true)
            .open(&path)
            .unwrap()
            .write_all(br#"{"client_id":"test-client","refresh_token":"private-placeholder"}"#)
            .unwrap();
        path
    }
    fn cleanup(p: Profile) {
        let dir = p.dir.clone();
        drop(p);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrate_rotate_redact_and_logout() {
        let p = fixture("rotate", Memory::default());
        let path = legacy(&p);
        assert!(p.status().unwrap().contains("migrate"));
        p.migrate().unwrap();
        assert!(!path.exists());
        assert_eq!(
            p.load().unwrap().unwrap().refresh_token,
            "private-placeholder"
        );
        assert!(matches!(lock_dir(&p.dir), Err(Error::ProfileBusy)));
        let store = Store {
            profile: p,
            client_id: "test-client".into(),
        };
        store
            .issued(
                "secret-replacement",
                Some(UNIX_EPOCH + Duration::from_secs(3600)),
                true,
            )
            .unwrap();
        store
            .issued(
                "secret-replacement",
                Some(UNIX_EPOCH + Duration::from_secs(7200)),
                false,
            )
            .unwrap();
        let p = store.profile;
        let message = p.status().unwrap();
        assert!(message.contains("1970-01-01T02:00:00Z"));
        assert!(!message.contains("secret-replacement") && !message.contains("test-client"));
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&p.dir).unwrap().count(), 1);
        p.logout().unwrap();
        p.logout().unwrap();
        assert!(p.load().unwrap().is_none());
        cleanup(p);
    }

    #[test]
    fn migration_keeps_original_if_verification_fails() {
        struct Lost;
        impl SecureStorage for Lost {
            fn read(&self) -> Result<Option<Vec<u8>>> {
                Ok(None)
            }
            fn write(&self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn delete(&self) -> Result<()> {
                Err(Error::Storage)
            }
        }
        let p = fixture("verify", Lost);
        let path = legacy(&p);
        assert_eq!(p.migrate(), Err(Error::Storage));
        assert_eq!(p.logout(), Err(Error::Storage));
        assert!(path.exists());
        cleanup(p);
    }
    #[test]
    fn migration_conflict_never_overwrites_either_copy() {
        let p = fixture("conflict", Memory::default());
        p.commit(&Record {
            client_id: "test-client".into(),
            refresh_token: "other".into(),
            access_expires_at: None,
        })
        .unwrap();
        let path = legacy(&p);
        assert_eq!(p.migrate(), Err(Error::Conflict));
        assert!(path.exists());
        assert_eq!(p.load().unwrap().unwrap().refresh_token, "other");
        p.logout().unwrap();
        assert!(!path.exists());
        cleanup(p);
    }
    #[test]
    fn malformed_file_is_never_deleted() {
        let p = fixture("bad", Memory::default());
        let path = legacy(&p);
        fs::write(&path, b"unrelated file").unwrap();
        assert!(p.migrate().is_err());
        assert!(p.logout().is_err());
        assert!(path.exists());
        cleanup(p);
    }
    #[cfg(unix)]
    #[test]
    fn reject_public_or_symlinked_legacy_file() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let p = fixture("perms", Memory::default());
        let path = legacy(&p);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(p.migrate().is_err());
        fs::remove_file(&path).unwrap();
        symlink(p.dir.join("oauth.lock"), &path).unwrap();
        assert!(p.migrate().is_err());
        cleanup(p);
    }
}
