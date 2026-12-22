//! No mock or plaintext backend is selected on unsupported platforms.
use sona_anthropic::SecureStorage;
use sona_core::{Error, Result};
use std::path::Path;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod native {
    use super::*;
    use keyring::{Entry, Error as KeyError};
    use ring::digest::{digest, SHA256};

    struct Native(Entry);

    pub fn open(dir: &Path) -> Result<Box<dyn SecureStorage>> {
        open_service(dir, "sona.anthropic.oauth.v1")
    }

    /// One credential entry per service and profile directory.
    pub fn open_service(dir: &Path, service: &str) -> Result<Box<dyn SecureStorage>> {
        let path = dir.canonicalize().map_err(|_| Error::Storage)?;
        let id = digest(&SHA256, path.as_os_str().as_encoded_bytes());
        let account: String = id.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let entry = Entry::new(service, &account).map_err(|_| Error::Storage)?;
        Ok(Box::new(Native(entry)))
    }

    impl SecureStorage for Native {
        fn read(&self) -> Result<Option<Vec<u8>>> {
            match self.0.get_secret() {
                Ok(bytes) => Ok(Some(bytes)),
                Err(KeyError::NoEntry) => Ok(None),
                Err(_) => Err(Error::Storage),
            }
        }
        fn write(&self, data: &[u8]) -> Result<()> {
            self.0.set_secret(data).map_err(|_| Error::Storage)
        }
        fn delete(&self) -> Result<()> {
            match self.0.delete_credential() {
                Ok(()) | Err(KeyError::NoEntry) => Ok(()),
                Err(_) => Err(Error::Storage),
            }
        }
    }
}
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub use native::{open, open_service};
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn open(_: &Path) -> Result<Box<dyn SecureStorage>> {
    Err(Error::Storage)
}
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn open_service(_: &Path, _: &str) -> Result<Box<dyn SecureStorage>> {
    Err(Error::Storage)
}
