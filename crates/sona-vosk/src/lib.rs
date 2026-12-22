//! Vosk C API. Model is immutable and shared, each stream owns its recognizer.
mod config;
pub use config::{LoadError, ModelSpec};
use libloading::Library;
use sona_core::{async_trait, Error, Result, Stream, Transcriber, SAMPLE_RATE};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::NonNull;

type Ptr = *mut c_void;
type Text = unsafe extern "C" fn(Ptr) -> *const c_char;
type Free = unsafe extern "C" fn(Ptr);
struct Api {
    model_new: unsafe extern "C" fn(*const c_char) -> Ptr,
    model_free: Free,
    new: unsafe extern "C" fn(Ptr, f32) -> Ptr,
    free: Free,
    accept: unsafe extern "C" fn(Ptr, *const i16, c_int) -> c_int,
    partial: Text,
    result: Text,
    last: Text,
    _lib: Library,
}

impl Api {
    fn load(path: &std::path::Path) -> std::result::Result<Self, libloading::Error> {
        // SAFETY: load only the bundled or explicitly trusted Vosk binary. Signatures match
        // vosk_api.h and the owning library outlives every copied function.
        unsafe {
            #[cfg(windows)]
            let lib: Library = {
                use libloading::os::windows::{
                    Library as WinLibrary, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                };
                WinLibrary::load_with_flags(
                    path,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )?
                .into()
            };
            #[cfg(not(windows))]
            let lib = Library::new(path)?;
            Ok(Self {
                model_new: *lib.get(b"vosk_model_new")?,
                model_free: *lib.get(b"vosk_model_free")?,
                new: *lib.get(b"vosk_recognizer_new")?,
                free: *lib.get(b"vosk_recognizer_free")?,
                accept: *lib.get(b"vosk_recognizer_accept_waveform_s")?,
                partial: *lib.get(b"vosk_recognizer_partial_result")?,
                result: *lib.get(b"vosk_recognizer_result")?,
                last: *lib.get(b"vosk_recognizer_final_result")?,
                _lib: lib,
            })
        }
    }
}

pub struct VoskStt {
    spec: ModelSpec,
    api: Api,
    model: NonNull<c_void>,
}
// SAFETY: Vosk models support concurrent, read-only use by recognizers.
// Only the last owner frees the model and unloads the library.
unsafe impl Send for VoskStt {}
unsafe impl Sync for VoskStt {}
impl Drop for VoskStt {
    fn drop(&mut self) {
        unsafe { (self.api.model_free)(self.model.as_ptr()) }
    }
}
impl VoskStt {
    /// Reuse one instance per model. The desktop library path must be trusted.
    pub fn load(spec: ModelSpec) -> std::result::Result<Self, LoadError> {
        let path = CString::new(spec.directory().to_str().ok_or(LoadError::Encoding)?)
            .map_err(|_| LoadError::Encoding)?;
        let api = Api::load(&config::library_path()?)?;
        // SAFETY: the model path is NUL terminated and lives through this call.
        let model =
            NonNull::new(unsafe { (api.model_new)(path.as_ptr()) }).ok_or(LoadError::Model)?;
        Ok(Self { api, model, spec })
    }
    pub fn model(&self) -> &ModelSpec {
        &self.spec
    }
}
struct Decoder<'a> {
    owner: &'a VoskStt,
    handle: NonNull<c_void>,
}
// SAFETY: a decoder is used exclusively by one future, never concurrently.
unsafe impl Send for Decoder<'_> {}
impl Drop for Decoder<'_> {
    fn drop(&mut self) {
        unsafe { (self.owner.api.free)(self.handle.as_ptr()) }
    }
}
impl Decoder<'_> {
    fn update(&mut self, io: &Stream, read: Text, complete: bool) -> Result<()> {
        // SAFETY: use Vosk's borrowed JSON before any subsequent decoder call.
        let ptr = unsafe { read(self.handle.as_ptr()) };
        if ptr.is_null() {
            return Err(Error::Service);
        }
        let raw = unsafe { CStr::from_ptr(ptr) };
        let obj: serde_json::Value =
            serde_json::from_slice(raw.to_bytes()).map_err(|_| Error::Protocol)?;
        let text = obj[if complete { "text" } else { "partial" }]
            .as_str()
            .ok_or(Error::Protocol)?;
        io.partial(text);
        if complete {
            io.commit();
        }
        Ok(())
    }
}

#[async_trait]
impl Transcriber for VoskStt {
    fn id(&self) -> &'static str {
        "vosk"
    }
    async fn run(&self, io: &mut Stream) -> Result<()> {
        if io.language() != self.spec.language() {
            return Err(Error::Language);
        }
        // SAFETY: self owns the model for the entire decoder lifetime.
        let handle =
            NonNull::new(unsafe { (self.api.new)(self.model.as_ptr(), SAMPLE_RATE as f32) })
                .ok_or(Error::Service)?;
        let mut decoder = Decoder {
            owner: self,
            handle,
        };
        io.ready();
        let mut count = 0;
        while let Some(frame) = io.recv().await {
            // SAFETY: the slice holds exactly len signed PCM samples for this call.
            let result = unsafe {
                (self.api.accept)(
                    decoder.handle.as_ptr(),
                    frame.as_ptr(),
                    frame.len() as c_int,
                )
            };
            count += frame.len();
            match result {
                1 => {
                    decoder.update(io, self.api.result, true)?;
                    count = 0;
                }
                0 if count >= SAMPLE_RATE / 10 => {
                    decoder.update(io, self.api.partial, false)?;
                    count = 0;
                }
                0 => (),
                _ => return Err(Error::Service),
            }
        }
        decoder.update(io, self.api.last, true)
    }
}
