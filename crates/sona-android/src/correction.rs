//! JNI entry points for the optional correction after a finished dictation.
//! Kotlin polls the result, so taking the original or cancelling never waits for the network.
use super::{call, Engine};
use jni::{
    objects::{JObject, JString},
    sys::jstring,
    JNIEnv,
};
use sona_anthropic::AnthropicCorrector;
use sona_core::{Correction, Corrector, Error, Outcome, Result};
use sona_openai::OpenAiCorrector;
use std::sync::Arc;

/// Dictations longer than this are inserted without correction.
const MAX_TEXT: usize = 20_000;

/// Diagnostics of the provider that handled the last correction.
pub(crate) enum Report {
    Anthropic(sona_anthropic::AnthropicCorrectionReport),
    OpenAi(sona_openai::OpenAiCorrectionReport),
}

impl Report {
    fn report(&self) -> String {
        let texts = super::texts();
        match self {
            Self::Anthropic(r) => r.report(&texts),
            Self::OpenAi(r) => r.report(&texts),
        }
    }
    fn last_failure(&self) -> Option<String> {
        match self {
            Self::Anthropic(r) => r.last_failure(),
            Self::OpenAi(r) => r
                .last_failure()
                .map(|f| sona_openai::explain(&f, &super::texts())),
        }
    }
}

impl Engine {
    /// Starts only after `Session::finish()` returned the text. At most one correction at a time.
    pub(crate) fn correct_with(
        &mut self,
        corrector: Arc<dyn Corrector>,
        text: String,
        language: &str,
    ) -> Result<String> {
        if self.active.is_some() || self.correcting.is_some() {
            return Err(Error::Busy);
        }
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(Error::Protocol);
        }
        let _guard = self.rt.enter();
        let correction = Correction::start(Some(corrector), text, language);
        self.correcting = Some(self.rt.spawn(correction.finish()));
        Ok(String::new())
    }

    /// Empty while pending, then the corrected text exactly once. Errors keep the original in Kotlin.
    pub(crate) fn poll_correction(&mut self) -> Result<String> {
        let task = self.correcting.as_ref().ok_or(Error::Closed)?;
        if !task.is_finished() {
            return Ok(String::new());
        }
        let task = self.correcting.take().ok_or(Error::Closed)?;
        match self.rt.block_on(task).map_err(|_| Error::Worker)? {
            Outcome::Corrected { text, .. } => Ok(text),
            Outcome::Unavailable { error, .. } => Err(error),
            Outcome::Off { .. } => Err(Error::Closed),
        }
    }

    /// Drops the request. A late answer is discarded.
    pub(crate) fn cancel_correction(&mut self) {
        if let Some(task) = self.correcting.take() {
            task.abort();
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_prompt(
    mut env: JNIEnv,
    _: JObject,
    text: JString,
) -> jstring {
    let text: String = env.get_string(&text).map(Into::into).unwrap_or_default();
    env.new_string(sona_core::correction_prompt(&text, super::language()))
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_cavemanPrompt(env: JNIEnv, _: JObject) -> jstring {
    env.new_string(sona_core::CAVEMAN_CORRECTION_PROMPT)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correctStart(
    env: JNIEnv,
    _: JObject,
    provider: JString,
    model: JString,
    settings: JString,
    prompt: JString,
    text: JString,
    language: JString,
) -> jstring {
    call(env, |engine, env| {
        if engine.correcting.is_none() {
            engine.last_corrector = None;
        }
        let provider: String = env
            .get_string(&provider)
            .map_err(|_| Error::Protocol)?
            .into();
        let model: String = env.get_string(&model).map_err(|_| Error::Protocol)?.into();
        let settings: String = env
            .get_string(&settings)
            .map_err(|_| Error::Protocol)?
            .into();
        let prompt: String = env.get_string(&prompt).map_err(|_| Error::Protocol)?.into();
        let text: String = env.get_string(&text).map_err(|_| Error::Protocol)?.into();
        let language: String = env
            .get_string(&language)
            .map_err(|_| Error::Language)?
            .into();
        // Only the selected provider receives the text. No fallback to the other one.
        let (corrector, report): (Arc<dyn Corrector>, Report) = match provider.as_str() {
            "anthropic" => {
                let account = engine.anthropic.clone().ok_or(Error::Unauthorized)?;
                let c = Arc::new(AnthropicCorrector::new(account, prompt)?);
                let report = Report::Anthropic(c.diagnostics());
                (c, report)
            }
            "openai" => {
                let c = Arc::new(
                    OpenAiCorrector::new(engine.openai()?, model, prompt)?.with_settings(&settings),
                );
                let report = Report::OpenAi(c.diagnostics());
                (c, report)
            }
            _ => return Err(Error::Protocol),
        };
        engine.correct_with(corrector, text, &language)?;
        engine.last_corrector = Some(report);
        Ok(String::new())
    })
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correctPoll(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| engine.poll_correction())
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correctParameters(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    call(env, |engine, _| {
        Ok(engine
            .last_corrector
            .as_ref()
            .map(|c| c.report())
            .unwrap_or_default())
    })
}

/// Server reason of the last failed correction. No dictation text, no credentials.
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correctReport(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        Ok(engine
            .last_corrector
            .as_ref()
            .and_then(|c| c.last_failure())
            .unwrap_or_default())
    })
}

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correctCancel(env: JNIEnv, _: JObject) -> jstring {
    call(env, |engine, _| {
        engine.cancel_correction();
        Ok(String::new())
    })
}

// Host-only deterministic corrector for the JVM smoke test. No test hooks in Android builds.
#[cfg(all(debug_assertions, not(target_os = "android")))]
#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Probe_correct(
    env: JNIEnv,
    _: JObject,
    text: JString,
    delay_ms: jni::sys::jint,
    fail: jni::sys::jboolean,
) -> jstring {
    call(env, |engine, env| {
        let text: String = env.get_string(&text).map_err(|_| Error::Protocol)?.into();
        let mut corrector = sona_mock::ScriptedCorrector::new()
            .reply(
                "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr",
                "Wir treffen uns am Mittwoch um 14 Uhr.",
            )
            .delay(std::time::Duration::from_millis(delay_ms.max(0) as u64));
        if fail != 0 {
            corrector = corrector.fail(Error::ModelUnavailable);
        }
        engine.correct_with(Arc::new(corrector), text, "de")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_mock::ScriptedCorrector;
    use std::time::Duration;

    const RAW: &str = "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr";
    const FIXED: &str = "Wir treffen uns am Mittwoch um 14 Uhr.";

    fn poll(e: &mut Engine) -> Result<String> {
        for _ in 0..200 {
            let r = e.poll_correction()?;
            if !r.is_empty() {
                return Ok(r);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("correction did not finish")
    }

    #[test]
    fn dictation_then_single_correction() {
        let mut e = Engine::new().unwrap();
        e.start("").unwrap();
        e.push(&[0; 320]).unwrap();
        let original = e.end(true).unwrap();
        let fixed = Arc::new(ScriptedCorrector::new().reply(&original, "Hallo, Sona!"));
        e.correct_with(fixed, original, "de").unwrap();
        assert_eq!(poll(&mut e).unwrap(), "Hallo, Sona!");
        assert_eq!(e.poll_correction(), Err(Error::Closed));
    }

    #[test]
    fn busy_while_correcting_and_cancel_frees_the_engine() {
        let mut e = Engine::new().unwrap();
        let slow = Arc::new(
            ScriptedCorrector::new()
                .reply(RAW, FIXED)
                .delay(Duration::from_secs(5)),
        );
        let calls = slow.calls();
        e.correct_with(slow.clone(), RAW.into(), "de").unwrap();
        assert_eq!(
            e.correct_with(slow.clone(), RAW.into(), "de"),
            Err(Error::Busy)
        );
        assert_eq!(e.start(""), Ok(String::new()));
        assert_eq!(e.end(false), Ok(String::new()));
        assert_eq!(e.poll_correction(), Ok(String::new()));
        e.cancel_correction();
        assert_eq!(e.poll_correction(), Err(Error::Closed));
        e.correct_with(
            Arc::new(ScriptedCorrector::new().reply(RAW, FIXED)),
            RAW.into(),
            "de",
        )
        .unwrap();
        assert_eq!(poll(&mut e).unwrap(), FIXED);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn failures_and_invalid_input_never_return_text() {
        let mut e = Engine::new().unwrap();
        let failing = Arc::new(ScriptedCorrector::new().fail(Error::ModelUnavailable));
        e.correct_with(failing, RAW.into(), "de").unwrap();
        assert_eq!(poll(&mut e), Err(Error::ModelUnavailable));
        let any = Arc::new(ScriptedCorrector::new());
        assert_eq!(
            e.correct_with(any.clone(), " ".into(), "de"),
            Err(Error::Protocol)
        );
        let long = "a".repeat(MAX_TEXT + 1);
        assert_eq!(e.correct_with(any, long, "de"), Err(Error::Protocol));
    }

    #[test]
    fn sign_out_drops_a_running_correction() {
        let mut e = Engine::new().unwrap();
        let slow = Arc::new(ScriptedCorrector::new().delay(Duration::from_secs(5)));
        e.correct_with(slow, RAW.into(), "de").unwrap();
        e.anthropic_sign_out();
        assert_eq!(e.poll_correction(), Err(Error::Closed));
    }
}
