//! The speech models Sona offers and the directory that holds the downloaded ones. Nothing is
//! downloaded unless the caller asks for it.
use crate::{LoadError, ModelSpec};
use ring::digest;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;
use thiserror::Error;

const SOURCE: &str = "https://alphacephei.com/vosk/models";
/// Marks work in progress. An interrupted process may leave it behind.
const UNFINISHED: &str = ".unfinished-";

/// A model from the list of the Vosk project.
#[derive(Debug, PartialEq, Eq)]
pub struct Model {
    /// Also the name of its directory and of its archive.
    pub name: &'static str,
    /// Language tag, such as `en-US`.
    pub language: &'static str,
    /// Size of the archive.
    pub bytes: u64,
    /// Of the archive. The project itself publishes only MD5.
    sha256: &'static str,
}

impl Model {
    /// Two letters, as the recognizer expects them.
    pub fn code(&self) -> &'static str {
        self.language.split('-').next().unwrap_or_default()
    }

    pub fn find(name: &str) -> Option<&'static Self> {
        MODELS.iter().find(|model| model.name == name)
    }
}

const fn model(
    name: &'static str,
    language: &'static str,
    bytes: u64,
    sha256: &'static str,
) -> Model {
    Model {
        name,
        language,
        bytes,
        sha256,
    }
}

/// Small models only. Each has the layout that `ModelSpec` requires.
pub static MODELS: [Model; 9] = [
    model(
        "vosk-model-small-de-0.15",
        "de",
        46_499_967,
        "b7e53c90b1f0a38456f4cd62b366ecd58803cd97cd42b06438e2c131713d5e43",
    ),
    model(
        "vosk-model-small-en-us-0.15",
        "en-US",
        41_205_931,
        "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498",
    ),
    model(
        "vosk-model-small-fr-0.22",
        "fr",
        42_233_323,
        "cabf6180e177eb9b3a9a9d43a437bd5e549f3a7d09525e5d69a3fed787be12ad",
    ),
    model(
        "vosk-model-small-es-0.42",
        "es",
        39_817_833,
        "09b239888f633ef2f0b4e09736e3d9936acfd810bc65d53fad45261762c6511f",
    ),
    model(
        "vosk-model-small-it-0.22",
        "it",
        49_665_141,
        "9ec65e75861d1c6c2e457cccd932705340dcdf233f5b239f00733b4de0bf3267",
    ),
    model(
        "vosk-model-small-nl-0.22",
        "nl",
        40_441_176,
        "039811c3b829de64e4f123a9f684a53784005b212a346ac0b899dc7efce2ed0a",
    ),
    model(
        "vosk-model-small-pl-0.22",
        "pl",
        52_979_372,
        "c4cd16498ea544f446f9e9a55cbd602b71cfe5a2b6f2b0834d81e1b6fce15f0d",
    ),
    model(
        "vosk-model-small-ru-0.22",
        "ru",
        46_236_750,
        "961d5ff98a17f4aa6de69864d0aa71fa5bac682301d2b5d17a3f24c5c99a46d4",
    ),
    model(
        "vosk-model-small-cs-0.4-rhasspy",
        "cs",
        46_088_666,
        "287c3bbefc8ad67b4ab9636eecef3d62acc3719990777d03e226db5a7f19fbda",
    ),
];

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("cannot download the model: {0}")]
    Network(#[from] reqwest::Error),
    #[error("the download is not the expected model")]
    Damaged,
    #[error("cannot store the model: {0}")]
    Storage(#[from] io::Error),
}

/// Directory with one subdirectory per downloaded model. Only one process may use it.
pub struct Models {
    directory: PathBuf,
    source: String,
}

impl Models {
    /// Removes what an interrupted download left behind.
    pub fn new(directory: PathBuf) -> Self {
        for entry in fs::read_dir(&directory).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(UNFINISHED) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Self {
            directory,
            source: SOURCE.into(),
        }
    }

    /// Fails unless the model has been downloaded.
    pub fn spec(&self, model: &Model) -> Result<ModelSpec, LoadError> {
        ModelSpec::new(self.directory.join(model.name), model.language)
    }

    /// Reports each new percentage. After 100 the archive is still being unpacked. Dropping the
    /// future cancels the download. The model appears only once it is complete.
    pub async fn download(
        &self,
        model: &'static Model,
        progress: impl Fn(u8),
    ) -> Result<(), DownloadError> {
        let work = self.unfinished()?;
        let archive = work.path().join("model.zip");
        self.fetch(model, &archive, progress).await?;
        // The task owns the directory. If nobody waits for it any more, its result is dropped and
        // the directory goes with it.
        let work = tokio::task::spawn_blocking(move || unpack(&archive, work))
            .await
            .map_err(io::Error::other)??;
        let unpacked = work.path().join(model.name);
        ModelSpec::new(&unpacked, model.language).map_err(|_| DownloadError::Damaged)?;
        self.delete(model)?;
        fs::rename(unpacked, self.directory.join(model.name))?;
        Ok(())
    }

    /// Does nothing if the model is not there.
    pub fn delete(&self, model: &Model) -> io::Result<()> {
        let directory = self.directory.join(model.name);
        if !directory.exists() {
            return Ok(());
        }
        // Moved away first, so a failure in between never leaves half a model.
        let work = self.unfinished()?;
        fs::rename(directory, work.path().join(model.name))?;
        work.close()
    }

    fn unfinished(&self) -> io::Result<TempDir> {
        fs::create_dir_all(&self.directory)?;
        tempfile::Builder::new()
            .prefix(UNFINISHED)
            .tempdir_in(&self.directory)
    }

    async fn fetch(
        &self,
        model: &Model,
        archive: &Path,
        progress: impl Fn(u8),
    ) -> Result<(), DownloadError> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()?;
        let url = format!("{}/{}.zip", self.source, model.name);
        let mut answer = client.get(url).send().await?.error_for_status()?;
        let mut file = File::create(archive)?;
        let mut hash = digest::Context::new(&digest::SHA256);
        let (mut received, mut shown) = (0, None);
        while let Some(bytes) = answer.chunk().await? {
            received += bytes.len() as u64;
            if received > model.bytes {
                return Err(DownloadError::Damaged);
            }
            hash.update(&bytes);
            file.write_all(&bytes)?;
            let percent = (received * 100 / model.bytes) as u8;
            if shown.replace(percent) != Some(percent) {
                progress(percent);
            }
        }
        let hash = hash.finish();
        let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        if hash != model.sha256 {
            return Err(DownloadError::Damaged);
        }
        Ok(())
    }
}

fn unpack(archive: &Path, work: TempDir) -> Result<TempDir, DownloadError> {
    // Refuses entries that would end up outside the directory.
    zip::ZipArchive::new(File::open(archive)?)
        .and_then(|mut zip| zip.extract(work.path()))
        .map_err(|e| match e {
            zip::result::ZipError::Io(e) => DownloadError::Storage(e),
            _ => DownloadError::Damaged,
        })?;
    Ok(work)
}

#[cfg(test)]
mod tests;
