use crate::Result;

/// One entry in the secure storage of the platform. The provider owns the content,
/// the host owns the place. Never log the payload.
/// read returns None only for a missing entry. delete must be idempotent.
pub trait SecretStore: Send + Sync + 'static {
    fn read(&self) -> Result<Option<Vec<u8>>>;
    fn write(&self, data: &[u8]) -> Result<()>;
    fn delete(&self) -> Result<()>;
}
