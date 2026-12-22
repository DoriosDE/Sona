//! JNI entry points for the explicit cloud mode. Never expose a credential to the UI.
use super::{call, Engine};
use jni::{
    objects::{GlobalRef, JByteArray, JObject, JString, JValue},
    sys::jstring,
    JNIEnv, JavaVM,
};
use sona_anthropic::{AnthropicClient, AnthropicOAuth, AnthropicStt, OAuthSource, RefreshStore};
use sona_core::{Error, Result};
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

/// Java holds the Keystore key. A refresh may execute on a Tokio worker.
struct Rotation {
    vm: JavaVM,
    target: GlobalRef,
}
impl RefreshStore for Rotation {
    fn save(&self, token: &str) -> Result<()> {
        self.issued(token, None, true)
    }
    fn issued(&self, token: &str, expires: Option<SystemTime>, _: bool) -> Result<()> {
        let expiry = expires
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|_| Error::Storage)?;
        let saved = env.with_local_frame(4, |env| -> jni::errors::Result<bool> {
            let secret = env.byte_array_from_slice(token.as_bytes())?;
            env.call_method(
                &self.target,
                "save",
                "([BJ)Z",
                &[JValue::Object(&secret), JValue::Long(expiry)],
            )?
            .z()
        });
        if !matches!(saved, Ok(true)) {
            let _ = env.exception_clear();
            return Err(Error::Storage);
        }
        Ok(())
    }
}

impl Engine {
    fn voice(&self) -> Result<Arc<AnthropicStt>> {
        self.cloud.clone().ok_or(Error::Unauthorized)
    }
    /// One account serves speech recognition and correction independently.
    fn sign_in(&mut self, client: AnthropicClient) {
        let client = Arc::new(client);
        self.cloud = Some(Arc::new(AnthropicStt::with_client(client.clone())));
        self.account = Some(client);
    }
    pub(crate) fn sign_out(&mut self) {
        self.cancel_correction();
        self.login = None;
        self.trace = None;
        self.cloud = None;
        self.account = None;
        self.last_corrector = None;
    }
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_configure(
    env: JNIEnv,
    _: JObject,
    client: JString,
    bytes: JByteArray,
    target: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.active.is_some() || engine.correcting.is_some() {
            return Err(Error::Busy);
        }
        let client: String = env.get_string(&client).map_err(|_| Error::Protocol)?.into();
        let token = Zeroizing::new(env.convert_byte_array(&bytes).map_err(|_| Error::Storage)?);
        if token.len() > 16384 || token.is_empty() || !token.iter().all(u8::is_ascii_graphic) {
            return Err(Error::Unauthorized);
        }
        let value = std::str::from_utf8(&token).map_err(|_| Error::Unauthorized)?;
        let account = if client.is_empty() {
            AnthropicClient::new(value)?
        } else {
            if target.is_null() {
                return Err(Error::Storage);
            }
            let store = Rotation {
                vm: env.get_java_vm().map_err(|_| Error::Storage)?,
                target: env.new_global_ref(target).map_err(|_| Error::Storage)?,
            };
            let source = OAuthSource::new(client, value.to_owned(), store)?;
            AnthropicClient::with_on_demand_source(Arc::new(source))
        };
        engine.sign_in(account);
        Ok(String::new())
    })
}

/// Renews an expired token before the user starts. Returns at once, sends no audio.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_cloudWarmUp(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        if let Some(account) = &engine.account {
            let _guard = engine.rt.enter();
            account.warm_up();
        }
        Ok(String::new())
    })
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_cloudStart(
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
        engine.trace = None;
        let voice = engine.voice()?;
        if diagnostic == 0 {
            engine.begin(voice, lang)?;
            return Ok(lang.into());
        }
        let trace = Arc::new(sona_anthropic::AnthropicDiagnostics::default());
        engine.begin(voice.observed(trace.clone()), lang)?;
        engine.trace = Some(trace);
        Ok(lang.into())
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_takeReport(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        Ok(engine.trace.take().map(|d| d.report()).unwrap_or_default())
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_ready(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| engine.ready())
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_forget(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        engine.sign_out();
        Ok(String::new())
    })
}

// Host-only callback contract test. No test hooks in Android builds.
#[cfg(all(debug_assertions, not(target_os = "android")))]
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Probe_rotate(env: JNIEnv, target: JObject) -> jstring {
    call(env, |engine, env| {
        let store = Rotation {
            vm: env.get_java_vm().map_err(|_| Error::Storage)?,
            target: env.new_global_ref(target).map_err(|_| Error::Storage)?,
        };
        engine
            .rt
            .block_on(engine.rt.spawn(async move {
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
    fn expire_login(&mut self) {
        if self
            .login
            .as_ref()
            .is_some_and(|(_, time)| time.elapsed() >= std::time::Duration::from_secs(600))
        {
            self.login = None;
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_loginStart(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        let login = AnthropicOAuth::start()?;
        let url = login.authorization_url();
        engine.login = Some((login, std::time::Instant::now()));
        Ok(url)
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_loginClient(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        engine.expire_login();
        Ok(if engine.login.is_some() {
            AnthropicOAuth::CLIENT_ID.into()
        } else {
            String::new()
        })
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_loginCancel(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        engine.login = None;
        Ok(String::new())
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_loginFinish(
    env: JNIEnv,
    _: JObject,
    bytes: JByteArray,
    target: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.active.is_some() {
            return Err(Error::Busy);
        }
        engine.expire_login();
        let (login, _) = engine.login.take().ok_or(Error::Unauthorized)?;
        if target.is_null() {
            return Err(Error::Storage);
        }
        let raw = Zeroizing::new(env.convert_byte_array(&bytes).map_err(|_| Error::Storage)?);
        if raw.len() > 16428 {
            return Err(Error::Unauthorized);
        }
        let code = std::str::from_utf8(&raw).map_err(|_| Error::Unauthorized)?;
        let store = Rotation {
            vm: env.get_java_vm().map_err(|_| Error::Storage)?,
            target: env.new_global_ref(target).map_err(|_| Error::Storage)?,
        };
        let source = engine.rt.block_on(login.finish_source(code, store))?;
        engine.sign_in(AnthropicClient::with_on_demand_source(Arc::new(source)));
        Ok(String::new())
    })
}
