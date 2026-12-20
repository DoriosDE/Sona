//! Shared Anthropic login and optional experimental speech recognition.
#![forbid(unsafe_code)]
mod auth;
mod capabilities;
mod client;
#[cfg(feature = "stt")]
mod diagnostics;
mod oauth;
#[cfg(feature = "stt")]
mod stt;

pub use auth::{AccessToken, AuthStatus, TokenSource};
pub use capabilities::AnthropicCapabilities;
pub use client::AnthropicClient;
#[cfg(feature = "stt")]
pub use diagnostics::AnthropicDiagnostics;
pub use oauth::{AnthropicOAuth, OAuthSource, RefreshStore, SecureStorage};
#[cfg(feature = "stt")]
pub use stt::AnthropicStt;
