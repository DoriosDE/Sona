//! Model metadata and native runtime selection. No network or automatic downloads.
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LoadError {
    #[error("use a two-letter model language such as de or de-DE")]
    Language,
    #[error(
        "expected an unpacked Vosk model directory containing am/final.mdl and conf/model.conf"
    )]
    ModelPath,
    #[error("Vosk requires a UTF-8 model path without NUL bytes")]
    Encoding,
    #[error("set SONA_VOSK_LIBRARY to an absolute path to the native Vosk library, or put it next to the executable")]
    LibraryPath,
    #[error("cannot load Vosk native library or required C API: {0}")]
    Library(#[from] libloading::Error),
    #[error("Vosk could not initialize this model")]
    Model,
}

/// A reusable description. Languages are chosen by the caller, not auto-detected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSpec {
    directory: PathBuf,
    language: String,
}
impl ModelSpec {
    pub fn new(path: impl AsRef<Path>, language: &str) -> Result<Self, LoadError> {
        let language = language
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if language.len() != 2 || !language.bytes().all(|c| c.is_ascii_lowercase()) {
            return Err(LoadError::Language);
        }
        let directory = path.as_ref().to_owned();
        if !["am/final.mdl", "conf/model.conf"]
            .iter()
            .all(|name| directory.join(name).is_file())
        {
            return Err(LoadError::ModelPath);
        }
        Ok(Self {
            directory,
            language,
        })
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }
    pub fn language(&self) -> &str {
        &self.language
    }
}

#[cfg(target_os = "android")]
pub(super) fn library_path() -> Result<PathBuf, LoadError> {
    // Android resolves the bundled library in the app's native namespace.
    Ok("libvosk.so".into())
}

#[cfg(not(target_os = "android"))]
pub(super) fn library_path() -> Result<PathBuf, LoadError> {
    let path = match std::env::var_os("SONA_VOSK_LIBRARY") {
        Some(path) => PathBuf::from(path),
        None => {
            let mut path = std::env::current_exe().map_err(|_| LoadError::LibraryPath)?;
            path.set_file_name(libloading::library_filename("vosk"));
            if cfg!(windows) {
                path.set_file_name("libvosk.dll");
            }
            path
        }
    };
    if !path.is_absolute() || !path.is_file() {
        return Err(LoadError::LibraryPath);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_missing_or_zipped_model() {
        assert!(matches!(
            ModelSpec::new("not-a-model.zip", "de"),
            Err(LoadError::ModelPath)
        ));
    }
    #[test]
    fn validates_language_before_loading_native_code() {
        for lang in ["", "d", "123", "deu"] {
            assert!(matches!(
                ModelSpec::new("ignored", lang),
                Err(LoadError::Language)
            ));
        }
    }
}
