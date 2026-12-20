use super::call;
use jni::objects::{JByteArray, JObject, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use sona_core::correction::{suggest, Corrector, Local};
use sona_core::{Error, Result};
use sona_correction::{Claude, Codex};
use std::time::Duration;
use zeroize::Zeroizing;

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correct(
    env: JNIEnv,
    _: JObject,
    raw: JString,
    dictionary: JString,
    mode: JString,
    model: JString,
    key: JByteArray,
    cancel: JObject,
) -> jstring {
    call(env, |engine, env| {
        if engine.active.is_some() {
            return Err(Error::Busy);
        }
        let mut read = |s: &JString| -> Result<String> {
            Ok(env.get_string(s).map_err(|_| Error::Protocol)?.into())
        };
        let raw = read(&raw)?;
        let dictionary = read(&dictionary)?;
        let mode = read(&mode)?;
        let model = read(&model)?;
        let bytes = Zeroizing::new(env.convert_byte_array(&key).map_err(|_| Error::Storage)?);
        let secret = std::str::from_utf8(&bytes).map_err(|_| Error::Unauthorized)?;
        let provider: Box<dyn Corrector + '_> = match mode.as_str() {
            "OFF" => return Ok(raw),
            "LOCAL" => Box::new(Local),
            "CLAUDE" if !secret.is_empty() => Box::new(Claude {
                model: &model,
                pairing: secret,
            }),
            "CODEX" if !secret.is_empty() => Box::new(Codex {
                model: &model,
                access_token: secret,
            }),
            _ => return Err(Error::Unauthorized),
        };
        engine.rt.block_on(async {
            let task = suggest(&raw, &dictionary, Some(provider.as_ref()));
            tokio::pin!(task);
            loop {
                let cancelled = env
                    .call_method(&cancel, "get", "()Z", &[])
                    .and_then(|v| v.z())
                    .map_err(|_| Error::Worker)?;
                if cancelled {
                    return Err(Error::Cancelled);
                }
                tokio::select! {
                    result = &mut task => return result,
                    _ = tokio::time::sleep(Duration::from_millis(75)) => {}
                }
            }
        })
    })
}
