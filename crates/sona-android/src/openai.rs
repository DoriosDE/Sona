//! JNI entry points for OpenAI over the user's ChatGPT plan: text correction
//! and experimental live transcription.
//! Sign-in waits for the browser on localhost:1455 (or 1457) inside the app process. Kotlin polls the
//! result, so the serial worker that the keyboard shares is never blocked.
use super::{call, store::JavaStore, Engine};
use jni::{
    objects::{JObject, JString},
    sys::jstring,
    JNIEnv,
};
use sona_core::{Error, Result};
use sona_openai::{
    OpenAiAccount, OpenAiClient, OpenAiCorrector, OpenAiLogin, OpenAiOAuth, OpenAiSource, OpenAiStt,
};
use std::{sync::Arc, time::Duration};

/// The browser has five minutes. Afterwards the listener closes.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const MODELS_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type Login = tokio::task::JoinHandle<Result<(OpenAiAccount, OpenAiSource)>>;

fn stored(env: &mut JNIEnv, store: JObject) -> Result<OpenAiLogin> {
    JavaStore::new(env, store).map(OpenAiLogin::new)
}

fn string(env: &mut JNIEnv, value: &JString) -> Result<String> {
    Ok(env.get_string(value).map_err(|_| Error::Protocol)?.into())
}

impl Engine {
    pub(crate) fn openai(&self) -> Result<Arc<OpenAiClient>> {
        self.openai.clone().ok_or(Error::Unauthorized)
    }

    /// The task may already have replaced the saved sign-in, so the client is restored
    /// from the store on its next use.
    fn openai_cancel_login(&mut self) {
        if let Some(login) = self.openai_login.take() {
            login.abort();
            self.openai = None;
        }
    }

    pub(crate) fn openai_sign_out(&mut self) {
        self.openai_cancel_login();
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
        self.openai = None;
        let (_, source) = self.rt.block_on(task).map_err(|_| Error::Cancelled)??;
        self.openai = Some(Arc::new(OpenAiClient::with_source(Arc::new(source))));
        Ok("done".into())
    }
}

/// Returns the authorization URL and starts waiting for the browser in the background.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiLoginStart(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |engine, env| {
        engine.openai_cancel_login();
        let store = stored(env, store)?;
        let oauth = match engine.rt.block_on(OpenAiOAuth::start(&super::texts())) {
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

/// Empty while waiting, then "done" exactly once. The sign-in was already saved. Errors are thrown with the reason.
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
        engine.openai_cancel_login();
        Ok(String::new())
    })
}

/// Uses the saved sign-in unless it is already in use. Tokens renew on demand.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiRestore(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.openai.is_none() {
            engine.openai = Some(Arc::new(stored(env, store)?.client()?));
        }
        Ok(String::new())
    })
}

/// Empty without a saved sign-in.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiSignedIn(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |_, env| {
        let account = stored(env, store)?.account()?;
        Ok(account.map_or("", |_| "saved").into())
    })
}

/// Renews a missing or expired token while the user speaks. Returns at once, sends no text.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiWarmUp(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        if let Some(client) = engine.openai.clone() {
            engine.rt.spawn(async move { client.prepare().await });
        }
        Ok(String::new())
    })
}

/// Starts a dictation with the saved sign-in and returns its language.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiStart(
    env: JNIEnv,
    _: JObject,
    locale: JString,
) -> jstring {
    call(env, |engine, env| {
        let language = OpenAiStt::dictation_language(&string(env, &locale)?);
        engine.openai_voice = None;
        let voice = Arc::new(OpenAiStt::with_client(engine.openai()?));
        engine.begin(voice.clone(), &language)?;
        engine.openai_voice = Some(voice);
        Ok(language)
    })
}

/// Server code of the last failed dictation. No text, no credentials.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiVoiceFailure(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |engine, _| {
        let voice = engine.openai_voice.as_ref();
        let failure = voice.and_then(|v| v.report().failure);
        Ok(failure.map_or_else(String::new, |f| sona_openai::explain(&f, &super::texts())))
    })
}

/// Forgets the account, revokes at OpenAI if possible and always deletes the saved sign-in.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_openaiSignOut(
    env: JNIEnv,
    _: JObject,
    store: JObject,
) -> jstring {
    call(env, |engine, env| {
        engine.openai_sign_out();
        let login = stored(env, store)?;
        Ok(match engine.rt.block_on(login.sign_out())? {
            Some(Ok(())) => "revoked",
            Some(Err(_)) => "unconfirmed",
            None => "",
        }
        .into())
    })
}

/// One line per model: slug, tab, display name, tab, settings for `correctStart`.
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
            .map(|m| {
                let name = m.display_name.replace(['\t', '\n'], " ");
                format!("{}\t{name}\t{}", m.slug, m.settings())
            })
            .collect::<Vec<_>>()
            .join("\n"))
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
            .map(|f| sona_openai::explain(&f, &super::texts()))
            .unwrap_or_default())
    })
}
