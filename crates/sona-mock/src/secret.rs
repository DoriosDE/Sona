use sona_core::{Result, SecretStore};
use std::sync::{Arc, Mutex};

/// Keeps the entry in memory. Clones share it.
#[derive(Clone, Default)]
pub struct MemoryStore(Arc<Mutex<Option<Vec<u8>>>>);

impl SecretStore for MemoryStore {
    fn read(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn write(&self, data: &[u8]) -> Result<()> {
        *self.0.lock().unwrap() = Some(data.to_vec());
        Ok(())
    }
    fn delete(&self) -> Result<()> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}
