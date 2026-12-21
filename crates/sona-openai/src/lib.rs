//! OpenAI sign-in with a ChatGPT plan and optional dictation correction.
//! Text only: the plan flow does not accept audio.
#![forbid(unsafe_code)]
// Token handling serves the correction module. A build without it keeps only sign-in.
#![cfg_attr(not(feature = "correction"), allow(dead_code))]
mod auth;
mod capabilities;
mod client;
#[cfg(feature = "correction")]
mod correction;
mod id_token;
mod loopback;
mod oauth;
#[cfg(test)]
mod testserver;

pub use auth::{AccessToken, AuthStatus, TokenSource};
pub use capabilities::OpenAiCapabilities;
pub use client::OpenAiClient;
#[cfg(feature = "correction")]
pub use correction::{CorrectionReport, OpenAiCorrector, OpenAiModel};
pub use oauth::{
    revoke, OpenAiAccount, OpenAiOAuth, OpenAiSource, RefreshStore,
    SignInReport, Step, CLIENT_ID,
};
