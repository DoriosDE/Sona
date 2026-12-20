//! Shared Anthropic login and optional experimental speech recognition.
#![forbid(unsafe_code)]
mod auth;
mod client;
mod diagnostics;
mod oauth;
mod stt;

pub use auth::{AccessToken, AuthStatus, TokenSource};
pub use client::AnthropicClient;
pub use diagnostics::AnthropicDiagnostics;
pub use oauth::{AnthropicOAuth, OAuthSource, RefreshStore, SecureStorage};
pub use stt::AnthropicStt;
