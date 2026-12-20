//! Shared Anthropic login, optional experimental speech recognition and dictation correction.
#![forbid(unsafe_code)]
mod auth;
mod capabilities;
mod client;
#[cfg(feature = "correction")]
mod correction;
#[cfg(feature = "stt")]
mod diagnostics;
mod oauth;
#[cfg(feature = "stt")]
mod stt;

pub use auth::{AccessToken, AuthStatus, TokenSource};
pub use capabilities::AnthropicCapabilities;
pub use client::AnthropicClient;
#[cfg(feature = "correction")]
pub use correction::{AnthropicCorrector, AnthropicModel, Effort};
#[cfg(feature = "stt")]
pub use diagnostics::AnthropicDiagnostics;
pub use oauth::{AnthropicOAuth, OAuthSource, RefreshStore, SecureStorage};
#[cfg(feature = "stt")]
pub use stt::AnthropicStt;
