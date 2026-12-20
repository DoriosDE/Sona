//! Per-account access snapshots. Reading these never starts a network request.
use sona_core::ServiceAccess;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnthropicCapabilities {
    /// None means STT was omitted from this build.
    pub stt: Option<ServiceAccess>,
    /// None means correction was omitted from this build.
    pub correction: Option<ServiceAccess>,
}
