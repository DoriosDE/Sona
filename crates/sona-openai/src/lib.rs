//! OpenAI sign-in with a ChatGPT plan, optional dictation correction and optional
//! experimental live transcription.
#![forbid(unsafe_code)]
// Token handling serves the services. A build without them keeps only sign-in.
#![cfg_attr(not(any(feature = "correction", feature = "stt")), allow(dead_code))]
mod auth;
mod client;
#[cfg(feature = "correction")]
mod correction;
#[cfg(any(feature = "correction", feature = "stt"))]
mod failure;
mod id_token;
mod login;
mod loopback;
mod oauth;
#[cfg(feature = "stt")]
mod stt;
#[cfg(test)]
mod testserver;

pub use auth::{AccessToken, TokenSource};
pub use client::OpenAiClient;
#[cfg(feature = "correction")]
pub use correction::{OpenAiCorrectionReport, OpenAiCorrector, OpenAiModel};
#[cfg(any(feature = "correction", feature = "stt"))]
pub use failure::explain;
pub use login::OpenAiLogin;
pub use oauth::{
    revoke, OpenAiAccount, OpenAiOAuth, OpenAiSignInReport, OpenAiSource, RefreshStore,
    SignInResult, CLIENT_ID,
};
#[cfg(feature = "stt")]
pub use stt::{OpenAiStt, OpenAiSttReport};
