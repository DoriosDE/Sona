//! The Kotlin credential store behind `SecretStore`. Kotlin holds the Keystore key and only
//! sees opaque bytes. A refresh may call it on a Tokio worker.
use jni::{
    objects::{GlobalRef, JByteArray, JObject, JValue},
    JNIEnv, JavaVM,
};
use sona_core::{Error, Result, SecretStore};

/// Calls `read(): ByteArray?`, `write(ByteArray): Boolean` and `delete(): Boolean`.
pub(crate) struct JavaStore {
    vm: JavaVM,
    target: GlobalRef,
}

impl JavaStore {
    pub(crate) fn new(env: &mut JNIEnv, target: JObject) -> Result<Self> {
        if target.is_null() {
            return Err(Error::Storage);
        }
        Ok(Self {
            vm: env.get_java_vm().map_err(|_| Error::Storage)?,
            target: env.new_global_ref(target).map_err(|_| Error::Storage)?,
        })
    }

    /// Every Java exception becomes `Error::Storage` and never stays pending.
    fn with<T>(&self, work: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Result<T> {
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|_| Error::Storage)?;
        env.with_local_frame(4, work).map_err(|_| {
            let _ = env.exception_clear();
            Error::Storage
        })
    }

    fn accepted(done: bool) -> Result<()> {
        if done {
            Ok(())
        } else {
            Err(Error::Storage)
        }
    }
}

impl SecretStore for JavaStore {
    fn read(&self) -> Result<Option<Vec<u8>>> {
        self.with(|env| {
            let data = env.call_method(&self.target, "read", "()[B", &[])?.l()?;
            if data.is_null() {
                return Ok(None);
            }
            let data = JByteArray::from(data);
            let bytes = env.convert_byte_array(&data)?;
            // The Java copy would otherwise wait for the garbage collector.
            env.set_byte_array_region(&data, 0, &vec![0; bytes.len()])?;
            Ok(Some(bytes))
        })
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        self.with(|env| {
            let data = env.byte_array_from_slice(data)?;
            env.call_method(&self.target, "write", "([B)Z", &[JValue::Object(&data)])?
                .z()
        })
        .and_then(Self::accepted)
    }

    fn delete(&self) -> Result<()> {
        self.with(|env| env.call_method(&self.target, "delete", "()Z", &[])?.z())
            .and_then(Self::accepted)
    }
}
