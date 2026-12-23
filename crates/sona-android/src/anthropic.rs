//! JNI entry points for Anthropic: sign-in and experimental live transcription.
//! Never expose a credential to the UI.
use super::{call, store::JavaStore, Engine};
use jni::{
    objects::{JByteArray, JObject, JString},
    sys::jstring,
    JNIEnv,
};
use sona_anthropic::{AnthropicClient, AnthropicLogin, AnthropicOAuth, AnthropicStt};
use sona_core::{Error, Result};
use std::{sync::Arc, time::UNIX_EPOCH};
use zeroize::Zeroizing;

fn stored(env: &mut JNIEnv, store: JObject) -> Result<AnthropicLogin> {
    JavaStore::new(env, store).map(AnthropicLogin::new)
}

impl Engine {
    fn anthropic_voice(&self) -> Result<Arc<AnthropicStt>> {
        self.anthropic_voice.clone().ok_or(Error::Unauthorized)
    }
    /// One account serves speech recognition and correction independently.
    fn anthropic_sign_in(&mut self, client: AnthropicClient) {
        let client = Arc::new(client);
        self.anthropic_voice = Some(Arc::new(AnthropicStt::with_client(client.clone())));
        self.anthropic = Some(client);
    }
    pub(crate) fn anthropic_sign_out(&mut self) {
        self.cancel_correction();
        self.anthropic_login = None;
        self.anthropic_trace = None;
        self.anthropic_voice = None;
        self.anthropic = None;
        self.last_corrector = None;
    }
}

/// Uses the saved sign-in unless it is already in use. Tokens renew on demand.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicRestore(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.anthropic.is_none() {
            let client = stored(env, store)?.on_demand_client()?;
            engine.anthropic_sign_in(client);
        }
        Ok(String::new())
    })
}

/// Empty without a sign-in, else the last known expiry in Unix seconds or 0.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicStatus(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |_, env| {
        let login = stored(env, store)?;
        if !login.is_signed_in()? {
            return Ok(String::new());
        }
        let expiry = login
            .access_expires_at()?
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        Ok(expiry.map_or(0, |d| d.as_secs()).to_string())
    })
}

/// Renews an expired token before the user starts. Returns at once, sends no audio.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicWarmUp(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        if let Some(account) = &engine.anthropic {
            let _guard = engine.rt.enter();
            account.warm_up();
        }
        Ok(String::new())
    })
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicStart(
    env: JNIEnv,
    _: JObject,
    diagnostic: jni::sys::jboolean,
    locale: JString,
) -> jstring {
    call(env, |engine, env| {
        let tag: String = env.get_string(&locale).map_err(|_| Error::Language)?.into();
        let lang = AnthropicStt::dictation_language(&tag);
        if engine.active.is_some() {
            return Err(Error::Busy);
        }
        engine.anthropic_trace = None;
        let voice = engine.anthropic_voice()?;
        if diagnostic == 0 {
            engine.begin(voice, lang)?;
            return Ok(lang.into());
        }
        let trace = Arc::new(sona_anthropic::AnthropicDiagnostics::default());
        engine.begin(voice.observed(trace.clone()), lang)?;
        engine.anthropic_trace = Some(trace);
        Ok(lang.into())
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicReport(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        Ok(engine
            .anthropic_trace
            .take()
            .map(|d| d.report(&super::texts()))
            .unwrap_or_default())
    })
}
/// Forgets the account and deletes the saved sign-in. Anthropic offers no revocation.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicSignOut(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |engine, env| {
        engine.anthropic_sign_out();
        stored(env, store)?.delete()?;
        Ok(String::new())
    })
}

// Host-only store contract test: a rotation arrives on a Tokio worker. No test hooks in Android builds.
#[cfg(all(debug_assertions, not(target_os = "android")))]
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Probe_rotate(env: JNIEnv, target: JObject) -> jstring {
    call(env, |engine, env| {
        let store = stored(env, target)?;
        engine
            .rt
            .block_on(engine.rt.spawn(async move {
                use sona_anthropic::RefreshStore;
                store.issued(
                    "synthetic-rotation",
                    Some(UNIX_EPOCH + std::time::Duration::from_secs(123)),
                    true,
                )
            }))
            .map_err(|_| Error::Worker)??;
        Ok(String::new())
    })
}

impl Engine {
    fn expire_anthropic_login(&mut self) {
        if self
            .anthropic_login
            .as_ref()
            .is_some_and(|(_, time)| time.elapsed() >= std::time::Duration::from_secs(600))
        {
            self.anthropic_login = None;
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicLoginStart(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |engine, _| {
        let login = AnthropicOAuth::start()?;
        let url = login.authorization_url();
        engine.anthropic_login = Some((login, std::time::Instant::now()));
        Ok(url)
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicLoginPending(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |engine, _| {
        engine.expire_anthropic_login();
        Ok(if engine.anthropic_login.is_some() {
            "pending".into()
        } else {
            String::new()
        })
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicLoginCancel(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |engine, _| {
        engine.anthropic_login = None;
        Ok(String::new())
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_anthropicLoginFinish(
    env: JNIEnv,
    _: JObject,
    bytes: JByteArray,
    store: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.active.is_some() {
            return Err(Error::Busy);
        }
        engine.expire_anthropic_login();
        let (login, _) = engine.anthropic_login.take().ok_or(Error::Unauthorized)?;
        let raw = Zeroizing::new(env.convert_byte_array(&bytes).map_err(|_| Error::Storage)?);
        if raw.len() > 16428 {
            return Err(Error::Unauthorized);
        }
        let code = std::str::from_utf8(&raw).map_err(|_| Error::Unauthorized)?;
        let store = stored(env, store)?;
        let source = engine.rt.block_on(login.finish_source(code, store))?;
        engine.anthropic_sign_in(AnthropicClient::with_on_demand_source(Arc::new(source)));
        Ok(String::new())
    })
}
