use super::call;
use jni::objects::{JObject, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use sona_anthropic::Claude;
use sona_core::correction::{suggest, Corrector, Local};
use sona_core::{Error, Result};
use std::time::Duration;

#[no_mangle]
pub extern "system" fn Java_de_sona_ime_Bridge_correct(
    env: JNIEnv,
    _: JObject,
    raw: JString,
    dictionary: JString,
    mode: JString,
    model: JString,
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
        let provider: Box<dyn Corrector + '_> = match mode.as_str() {
            "OFF" => return Ok(raw),
            "LOCAL" => Box::new(Local),
            "CLAUDE" => Box::new(Claude {
                model: &model,
                account: engine.cloud.as_deref().ok_or(Error::Unauthorized)?,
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
