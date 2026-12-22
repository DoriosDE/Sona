//! Shared Anthropic login, optional experimental speech recognition and dictation correction.
#![forbid(unsafe_code)]
mod auth;
mod client;
#[cfg(feature = "correction")]
mod correction;
#[cfg(feature = "stt")]
mod diagnostics;
mod login;
mod oauth;
#[cfg(feature = "stt")]
mod stt;

pub use auth::{AccessToken, TokenSource};
pub use client::AnthropicClient;
#[cfg(feature = "correction")]
pub use correction::{AnthropicCorrectionReport, AnthropicCorrector};
#[cfg(feature = "stt")]
pub use diagnostics::AnthropicDiagnostics;
pub use login::AnthropicLogin;
pub use oauth::{AnthropicOAuth, AnthropicSource, RefreshStore};
#[cfg(feature = "stt")]
pub use stt::AnthropicStt;
