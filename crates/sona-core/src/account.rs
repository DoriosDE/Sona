//! Account state that every cloud provider reports the same way.

/// Last observed access to one service. A login alone does not grant access.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServiceAccess {
    #[default]
    Unknown,
    Available,
    Unauthorized,
    Forbidden,
    Unavailable,
}

/// Per-account access snapshot. Reading it never starts a network request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// None means live transcription was omitted from this build.
    pub stt: Option<ServiceAccess>,
    /// None means correction was omitted from this build.
    pub correction: Option<ServiceAccess>,
}

/// Only a state signal is exposed to the UI. Never includes the credential.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthStatus {
    Idle,
    /// Not every provider reports a running refresh.
    Refreshing,
    Ready,
    Retrying,
    SignInRequired,
}
