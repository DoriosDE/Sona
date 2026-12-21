//! JNI entry points for OpenAI over the user's ChatGPT plan. Text correction only.
//! Sign-in waits for the browser on 127.0.0.1 inside the app process. Kotlin polls the
//! result, so the serial worker that the keyboard shares is never blocked.
use super::{call, Engine};
use jni::{
    objects::{GlobalRef, JByteArray, JObject, JString, JValue},
    sys::{jboolean, jstring},
    JNIEnv, JavaVM,
};
use sona_core::{Error, Result};
use sona_openai::{
    revoke, OpenAiAccount, OpenAiClient, OpenAiCorrector, OpenAiOAuth, OpenAiSource,
    RefreshStore,
};
use std::{sync::Arc, time::Duration};
use zeroize::Zeroizing;

/// The browser has five minutes. Afterwards the listener closes.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const MODELS_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type Login = tokio::task::JoinHandle<Result<(OpenAiAccount, OpenAiSource)>>;

/// Java holds the Keystore key. Called on a Tokio worker for every new refresh token.
struct Rotation {
    vm: JavaVM,
    target: GlobalRef,
}

impl RefreshStore for Rotation {
    fn save(&self, token: &str) -> Result<()> {
        self.write("", token)
    }

    fn save_login(&self, account: &OpenAiAccount, token: &str) -> Result<()> {
        self.write(&account.to_json(), token)
    }
}

impl Rotation {
    fn write(&self, account: &str, token: &str) -> Result<()> {
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|_| Error::Storage)?;
        let saved = env.with_local_frame(4, |env| -> jni::errors::Result<bool> {
            let secret = env.byte_array_from_slice(token.as_bytes())?;
            let account = env.new_string(account)?;
            env.call_method(
                &self.target,
                "save",
                "(Ljava/lang/String;[B)Z",
                &[JValue::Object(&account), JValue::Object(&secret)],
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

fn rotation(env: &mut JNIEnv, target: JObject) -> Result<Rotation> {
    if target.is_null() {
        return Err(Error::Storage);
    }
    Ok(Rotation {
        vm: env.get_java_vm().map_err(|_| Error::Storage)?,
        target: env.new_global_ref(target).map_err(|_| Error::Storage)?,
    })
}

fn string(env: &mut JNIEnv, value: &JString) -> Result<String> {
    Ok(env.get_string(value).map_err(|_| Error::Protocol)?.into())
}

impl Engine {
    pub(crate) fn openai(&self) -> Result<Arc<OpenAiClient>> {
        self.openai.clone().ok_or(Error::Unauthorized)
    }

    pub(crate) fn openai_sign_out(&mut self) {
        if let Some(login) = self.openai_login.take() {
            login.abort();
        }
        self.cancel_correction();
        self.openai = None;
        self.last_corrector = None;
    }

    fn openai_poll(&mut self) -> Result<String> {
        let task = self.openai_login.as_ref().ok_or(Error::Closed)?;
        if !task.is_finished() {
            return Ok(String::new());
        }
        let task = self.openai_login.take().ok_or(Error::Closed)?;
        let (account, source) = self.rt.block_on(task).map_err(|_| Error::Cancelled)??;
        self.openai = Some(Arc::new(OpenAiClient::with_source(Arc::new(source))));
        Ok(account.to_json())
    }
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiHostId(env: JNIEnv, _: JObject) -> jstring {
    // The sign-in has no installation id. Kept for the Kotlin side.
    call(env, |_, _| Ok(String::new()))
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiCodexAvailable(
    _: JNIEnv,
    _: JObject,
) -> jboolean {
    true.into()
}

/// Returns the authorization URL and starts waiting for the browser in the background.
/// Codex browser sign-in. `host_id`, `previous` and `codex` are ignored.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiLoginStart(
    env: JNIEnv,
    _: JObject,
    host_id: JString,
    previous: JString,
    target: JObject,
    codex: jboolean,
) -> jstring {
    call(env, |engine, env| {
        if let Some(old) = engine.openai_login.take() {
            old.abort();
        }
        let _ = (host_id, previous, codex);
        let store = rotation(env, target)?;
        let oauth = match engine.rt.block_on(OpenAiOAuth::start()) {
            Ok(oauth) => oauth,
            Err((error, detail)) => {
                engine.openai_failure = Some(detail);
                return Err(error);
            }
        };
        let url = oauth.authorization_url();
        engine.openai_failure = None;
        engine.openai_report = Some(oauth.diagnostics());
        engine.openai_login = Some(engine.rt.spawn(async move {
            tokio::time::timeout(SIGN_IN_TIMEOUT, oauth.finish(store))
                .await
                .map_err(|_| Error::Timeout)?
        }));
        Ok(url)
    })
}

/// Empty while waiting, then the account JSON exactly once. The refresh token was
/// already handed to the store. Errors are thrown with the reason.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiLoginPoll(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| engine.openai_poll())
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiLoginCancel(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |engine, _| {
        if let Some(login) = engine.openai_login.take() {
            login.abort();
        }
        Ok(String::new())
    })
}

/// Restores a saved sign-in. Tokens renew on demand and every rotation is saved.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiConfigure(
    env: JNIEnv,
    _: JObject,
    account: JString,
    refresh: JByteArray,
    target: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.correcting.is_some() {
            return Err(Error::Busy);
        }
        let account = OpenAiAccount::from_json(&string(env, &account)?)?;
        let token = Zeroizing::new(
            env.convert_byte_array(&refresh)
                .map_err(|_| Error::Storage)?,
        );
        let token = std::str::from_utf8(&token).map_err(|_| Error::Storage)?;
        let store = rotation(env, target)?;
        let source = OpenAiSource::new(&account, token.to_owned(), store)?;
        engine.openai = Some(Arc::new(OpenAiClient::with_source(Arc::new(source))));
        Ok(String::new())
    })
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiForget(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        engine.openai_sign_out();
        Ok(String::new())
    })
}

/// One line per model: slug, tab, display name.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiModels(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        let client = engine.openai()?;
        engine.openai_failure = None;
        let listed = engine
            .rt
            .block_on(async {
                tokio::time::timeout(MODELS_TIMEOUT, OpenAiCorrector::models_detailed(&client))
                    .await
            })
            .map_err(|_| Error::Timeout)?;
        let models = listed.map_err(|(error, detail)| {
            engine.openai_failure = Some(detail);
            error
        })?;
        Ok(models
            .iter()
            .map(|m| format!("{}\t{}", m.slug, m.display_name.replace(['\t', '\n'], " ")))
            .collect::<Vec<_>>()
            .join("\n"))
    })
}

/// Revokes the refresh token at OpenAI. Kotlin removes local data in any case.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiRevoke(
    env: JNIEnv,
    _: JObject,
    account: JString,
    refresh: JByteArray,
) -> jstring {
    call(env, |engine, env| {
        let _ = account;
        let token = Zeroizing::new(
            env.convert_byte_array(&refresh)
                .map_err(|_| Error::Storage)?,
        );
        let token = std::str::from_utf8(&token).map_err(|_| Error::Storage)?;
        engine.rt.block_on(revoke(token))?;
        Ok(String::new())
    })
}

/// Why the last sign-in or model list failed: step, HTTP status and error code only.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiReport(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        Ok(engine
            .openai_failure
            .clone()
            .or_else(|| engine.openai_report.as_ref().and_then(|r| r.last_failure()))
            .unwrap_or_default())
    })
}

/// Without dynamic registration there is no issued client id. Kept for the Kotlin side.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiLoginClient(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |_, _| Ok(String::new()))
}
