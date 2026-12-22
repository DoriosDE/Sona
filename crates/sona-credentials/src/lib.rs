//! Sign-ins that survive a restart, shared by the CLI and the desktop app. Refresh tokens live in
//! the credential store of the operating system. A locked directory allows one user per profile.
//! Knows no provider: the content of an entry belongs to the provider crate.
#![forbid(unsafe_code)]
mod keychain;

use sona_core::{Error, Result, SecretStore};
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};
use zeroize::Zeroizing;

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

fn create_profile_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(dir)
    }
}

fn check_private(dir: &Path) -> Result<()> {
    let meta = dir.symlink_metadata().map_err(|_| Error::Unauthorized)?;
    if !meta.is_dir() {
        return Err(Error::Unauthorized);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(Error::Unauthorized);
        }
    }
    Ok(())
}

fn lock_dir(dir: &Path) -> Result<File> {
    if !dir.is_absolute() {
        return Err(Error::Protocol);
    }
    check_private(dir)?;
    let lock = private_options()
        .create(true)
        .truncate(false)
        .open(dir.join("oauth.lock"))
        .map_err(|_| Error::Storage)?;
    lock.try_lock().map_err(|_| Error::ProfileBusy)?;
    Ok(lock)
}

/// One entry in the credential store, bound to a profile directory. The directory stays
/// locked until the profile is dropped.
pub struct Profile {
    entry: Box<dyn SecretStore>,
    _lock: File,
}

impl Profile {
    /// Locks first, so nobody else changes the entry while it is in use.
    pub fn open(dir: &Path, service: &str, create: bool) -> Result<Self> {
        if !dir.is_absolute() {
            return Err(Error::Protocol);
        }
        if create && !dir.try_exists().map_err(|_| Error::Storage)? {
            create_profile_dir(dir).map_err(|_| Error::Storage)?;
        }
        let lock = lock_dir(dir)?;
        Ok(Self {
            entry: keychain::open(dir, service)?,
            _lock: lock,
        })
    }
}

impl SecretStore for Profile {
    fn read(&self) -> Result<Option<Vec<u8>>> {
        self.entry.read()
    }
    /// Reads back, so a silently failing store is noticed.
    fn write(&self, data: &[u8]) -> Result<()> {
        self.entry.write(data)?;
        let stored = Zeroizing::new(self.entry.read()?.ok_or(Error::Storage)?);
        if *stored != data {
            return Err(Error::Storage);
        }
        Ok(())
    }
    fn delete(&self) -> Result<()> {
        self.entry.delete()?;
        match self.entry.read()?.map(Zeroizing::new) {
            None => Ok(()),
            Some(_) => Err(Error::Storage),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_mock::MemoryStore;
    use std::path::PathBuf;

    fn fixture(name: &str, entry: impl SecretStore) -> (Profile, PathBuf) {
        let dir = std::env::temp_dir().join(format!("sona-{name}-{}", std::process::id()));
        create_profile_dir(&dir).unwrap();
        let profile = Profile {
            entry: Box::new(entry),
            _lock: lock_dir(&dir).unwrap(),
        };
        (profile, dir)
    }

    #[test]
    fn the_directory_stays_locked_and_holds_no_secret() {
        let (profile, dir) = fixture("lock", MemoryStore::default());
        profile.write(b"secret").unwrap();
        assert_eq!(profile.read(), Ok(Some(b"secret".to_vec())));
        assert!(matches!(lock_dir(&dir), Err(Error::ProfileBusy)));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        profile.delete().unwrap();
        profile.delete().unwrap();
        assert_eq!(profile.read(), Ok(None));
        drop(profile);
        drop(lock_dir(&dir).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_silently_failing_store_is_noticed() {
        struct Stuck;
        impl SecretStore for Stuck {
            fn read(&self) -> Result<Option<Vec<u8>>> {
                Ok(Some(b"old".to_vec()))
            }
            fn write(&self, _: &[u8]) -> Result<()> {
                Ok(())
            }
            fn delete(&self) -> Result<()> {
                Ok(())
            }
        }
        let (profile, dir) = fixture("stuck", Stuck);
        assert_eq!(profile.write(b"new"), Err(Error::Storage));
        assert_eq!(profile.delete(), Err(Error::Storage));
        drop(profile);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_public_directory_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let (profile, dir) = fixture("public", MemoryStore::default());
        drop(profile);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(lock_dir(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
