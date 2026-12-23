//! A single serial JNI worker owns the engine. No native handles escape to Kotlin.
mod anthropic;
mod correction;
mod openai;
mod store;
use jni::{
    objects::{JObject, JShortArray, JString},
    sys::{jint, jstring},
    JNIEnv,
};
use sona_core::{Error, Phase, Result, Session, Transcriber, Updates, FRAME_SAMPLES};
use sona_texts::Texts;
use sona_vosk::{ModelSpec, VoskStt};
use std::{
    cell::RefCell,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Mutex},
};
use tokio::runtime::{Builder, Runtime};

struct Engine {
    active: Option<(Session, Updates)>,
    anthropic_trace: Option<Arc<sona_anthropic::AnthropicDiagnostics>>,
    anthropic_login: Option<(sona_anthropic::AnthropicOAuth, std::time::Instant)>,
    anthropic: Option<Arc<sona_anthropic::AnthropicClient>>,
    anthropic_voice: Option<Arc<sona_anthropic::AnthropicStt>>,
    correcting: Option<tokio::task::JoinHandle<sona_core::Outcome>>,
    last_corrector: Option<correction::Report>,
    openai: Option<Arc<sona_openai::OpenAiClient>>,
    openai_voice: Option<Arc<sona_openai::OpenAiStt>>,
    openai_login: Option<openai::Login>,
    openai_report: Option<sona_openai::OpenAiSignInReport>,
    openai_failure: Option<String>,
    vosk: Option<Arc<VoskStt>>,
    rt: Runtime,
}
impl Engine {
    fn new() -> Result<Self> {
        let rt = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|_| Error::Worker)?;
        Ok(Self {
            active: None,
            vosk: None,
            anthropic_trace: None,
            anthropic_login: None,
            anthropic: None,
            anthropic_voice: None,
            correcting: None,
            last_corrector: None,
            openai: None,
            openai_voice: None,
            openai_login: None,
            openai_report: None,
            openai_failure: None,
            rt,
        })
    }
    fn start(&mut self, path: &str) -> Result<String> {
        if self.active.is_some() {
            return Err(Error::Busy);
        }
        let provider: Arc<dyn Transcriber> = if path.is_empty() {
            Arc::new(sona_mock::MockStt::default())
        } else {
            self.model(path)?
        };
        self.begin(provider, "de")
    }
    fn model(&mut self, path: &str) -> Result<Arc<VoskStt>> {
        if self
            .vosk
            .as_ref()
            .is_none_or(|v| v.model().directory() != std::path::Path::new(path))
        {
            let spec = ModelSpec::new(path, "de").map_err(|_| Error::Protocol)?;
            self.vosk = Some(Arc::new(VoskStt::load(spec).map_err(|_| Error::Service)?));
        }
        self.vosk.clone().ok_or(Error::Worker)
    }
    fn begin(&mut self, provider: Arc<dyn Transcriber>, language: &str) -> Result<String> {
        if self.active.is_some() {
            return Err(Error::Busy);
        }
        let _guard = self.rt.enter();
        let session = Session::start(provider, language)?;
        let updates = session.updates();
        self.active = Some((session, updates));
        Ok(String::new())
    }
    fn ready(&self) -> Result<String> {
        let (_, updates) = self.active.as_ref().ok_or(Error::Closed)?;
        match updates.latest().phase {
            Phase::Connecting => Ok(String::new()),
            Phase::Listening => Ok("ready".into()),
            Phase::Failed(e) => Err(e),
            _ => Err(Error::Closed),
        }
    }
    fn push(&mut self, frame: &[i16]) -> Result<String> {
        let (session, updates) = self.active.as_ref().ok_or(Error::Closed)?;
        session.try_push(frame)?;
        let s = updates.latest();
        if let Phase::Failed(e) = s.phase {
            return Err(e);
        }
        Ok([s.committed, s.pending].join(" ").trim().to_owned())
    }
    fn end(&mut self, commit: bool) -> Result<String> {
        let Some((session, _)) = self.active.take() else {
            return Err(Error::Closed);
        };
        if commit {
            self.rt.block_on(session.finish())
        } else {
            self.rt.block_on(session.cancel());
            Ok(String::new())
        }
    }
}
/// Set by `Bridge.texts`, so that reports, instructions and the browser page match the app.
static LANGUAGE: Mutex<&str> = Mutex::new("en");
fn language() -> &'static str {
    *LANGUAGE.lock().unwrap_or_else(|e| e.into_inner())
}
fn texts() -> Texts {
    Texts::new([language()])
}
thread_local! {static ENGINE:RefCell<Option<Engine>>=const{RefCell::new(None)};}
fn call(
    mut env: JNIEnv<'_>,
    work: impl FnOnce(&mut Engine, &mut JNIEnv<'_>) -> Result<String>,
) -> jstring {
    let output = catch_unwind(AssertUnwindSafe(|| {
        ENGINE.with_borrow_mut(|slot| {
            if slot.is_none() {
                *slot = Some(Engine::new()?);
            }
            work(slot.as_mut().ok_or(Error::Worker)?, &mut env)
        })
    }))
    .unwrap_or(Err(Error::Worker));
    match output {
        Ok(value) => env
            .new_string(value)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        Err(e) => {
            let _ = env.throw_new("java/lang/IllegalStateException", e.to_string());
            std::ptr::null_mut()
        }
    }
}
/// The texts as JSON, for the first known language in a comma-separated list such as `de-AT,en-US`.
/// Runs on the main thread, so it stays away from the engine, which every calling thread would get anew.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_texts(
    mut env: JNIEnv,
    _: JObject,
    tags: JString,
) -> jstring {
    let tags: String = env.get_string(&tags).map(Into::into).unwrap_or_default();
    let texts = Texts::new(tags.split(','));
    *LANGUAGE.lock().unwrap_or_else(|e| e.into_inner()) = texts.language;
    env.new_string(texts.json)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_start(
    env: JNIEnv,
    _: JObject,
    path: JString,
) -> jstring {
    call(env, |engine, env| {
        let path: String = env.get_string(&path).map_err(|_| Error::Protocol)?.into();
        engine.start(&path)
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_push(
    env: JNIEnv,
    _: JObject,
    data: JShortArray,
    len: jint,
) -> jstring {
    call(env, |engine, env| {
        if !(1..=FRAME_SAMPLES as jint).contains(&len) {
            return Err(Error::InvalidFrame);
        }
        let mut frame = [0; FRAME_SAMPLES];
        let slice = &mut frame[..len as usize];
        env.get_short_array_region(&data, 0, slice)
            .map_err(|_| Error::InvalidFrame)?;
        engine.push(slice)
    })
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_ready(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| engine.ready())
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_end(
    env: JNIEnv,
    _: JObject,
    commit: jni::sys::jboolean,
) -> jstring {
    call(env, |engine, _| engine.end(commit != 0))
}

// Host-only provider, with or without a remote draft.
#[cfg(all(debug_assertions, not(target_os = "android")))]
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Probe_remote(
    env: JNIEnv,
    _: JObject,
    draft: jni::sys::jboolean,
) -> jstring {
    struct Remote(bool);
    #[sona_core::async_trait]
    impl Transcriber for Remote {
        fn id(&self) -> &'static str {
            "final-only"
        }
        async fn run(&self, io: &mut sona_core::Stream) -> Result<()> {
            io.ready();
            while io.recv().await.is_some() {
                if self.0 {
                    io.partial("Server-Entwurf");
                }
            }
            io.partial("Server-Endtext");
            io.commit();
            Ok(())
        }
    }
    call(env, |engine, _| {
        engine.begin(Arc::new(Remote(draft != 0)), "de")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_commit_per_session() {
        let mut e = Engine::new().unwrap();
        e.start("").unwrap();
        assert_eq!(e.start(""), Err(Error::Busy));
        e.push(&[0; 320]).unwrap();
        assert_eq!(e.end(true).unwrap(), "Hallo von Sona.");
        assert_eq!(e.end(true), Err(Error::Closed));
        assert_eq!(e.push(&[1]), Err(Error::Closed));
    }
    #[test]
    fn cancellation_allows_restart_and_clears_audio() {
        let mut e = Engine::new().unwrap();
        e.start("").unwrap();
        e.push(&[0]).unwrap();
        assert_eq!(e.end(false).unwrap(), "");
        e.start("").unwrap();
        assert_eq!(e.push(&[0; 321]), Err(Error::InvalidFrame));
        assert_eq!(e.end(true), Err(Error::EmptyAudio));
    }
}
