//! Sign-ins that survive a restart, shared by the CLI and the desktop app. Refresh tokens live in
//! the credential store of the operating system. A locked directory allows one user per profile.
#![forbid(unsafe_code)]
pub mod anthropic;
mod keychain;
pub mod openai;

use sona_core::{Error, Result};
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};

/// Per-profile secure storage implemented by the platform. Android hosts can
/// wrap a Keystore-backed encrypted blob here. Never log the payload.
/// read returns None only for a missing entry. delete must be idempotent.
pub trait SecureStorage: Send + Sync + 'static {
    fn read(&self) -> Result<Option<Vec<u8>>>;
    fn write(&self, payload: &[u8]) -> Result<()>;
    fn delete(&self) -> Result<()>;
}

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

fn check(path: &Path, directory: bool) -> Result<()> {
    let meta = path.symlink_metadata().map_err(|_| Error::Unauthorized)?;
    if !(if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }) {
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
    check(dir, true)?;
    let lock = private_options()
        .create(true)
        .truncate(false)
        .open(dir.join("oauth.lock"))
        .map_err(|_| Error::Storage)?;
    lock.try_lock().map_err(|_| Error::ProfileBusy)?;
    Ok(lock)
}

/// Locks the profile first, so nobody else changes the entry while it is in use.
fn open_profile(dir: &Path, service: &str, create: bool) -> Result<(Box<dyn SecureStorage>, File)> {
    if !dir.is_absolute() {
        return Err(Error::Protocol);
    }
    if create && !dir.try_exists().map_err(|_| Error::Storage)? {
        create_profile_dir(dir).map_err(|_| Error::Storage)?;
    }
    let lock = lock_dir(dir)?;
    Ok((keychain::open(dir, service)?, lock))
}

/// Writes and reads back, so a silently failing store is noticed.
fn write_verified(storage: &dyn SecureStorage, record: &impl serde::Serialize) -> Result<()> {
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(record).map_err(|_| Error::Storage)?);
    storage.write(&bytes)?;
    let stored = zeroize::Zeroizing::new(storage.read()?.ok_or(Error::Storage)?);
    if *stored != *bytes {
        return Err(Error::Storage);
    }
    Ok(())
}

#[cfg(test)]
mod memory {
    use super::{Result, SecureStorage};
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Memory(Mutex<Option<Vec<u8>>>);
    impl SecureStorage for Memory {
        fn read(&self) -> Result<Option<Vec<u8>>> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&self, data: &[u8]) -> Result<()> {
            self.0.lock().unwrap().replace(data.to_vec());
            Ok(())
        }
        fn delete(&self) -> Result<()> {
            self.0.lock().unwrap().take();
            Ok(())
        }
    }
}
