//! What the user has chosen, kept in one file without secrets. The defaults send nothing anywhere.
use crate::hotkey::{Combination, Mode};
use serde::{Deserialize, Serialize};
use sona_core::{correction_prompt, CAVEMAN_CORRECTION_PROMPT, DEFAULT_CORRECTION_PROMPT};
use std::{fs, io, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speech {
    #[default]
    Vosk,
    OpenAi,
    Anthropic,
    Mock,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corrector {
    #[default]
    Anthropic,
    OpenAi,
    Mock,
}

/// A model from the list of the ChatGPT account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub slug: String,
    pub name: String,
    /// From `OpenAiModel::settings`. Empty means that the corrector asks the model list.
    #[serde(default)]
    pub settings: String,
}

/// A named correction instruction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub id: u32,
    pub name: String,
    /// Empty means the standard text of the core, so that it follows an update.
    pub text: String,
}

/// Can be changed but not deleted.
pub const STANDARD: u32 = 0;

/// How the text reaches the other program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Insertion {
    /// Through the clipboard, which gets its old content back.
    #[default]
    Paste,
    /// As key presses, for programs that block pasting.
    Type,
    /// The user pastes.
    Copy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Where the overlay appears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    #[default]
    Bottom,
    Top,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub insertion: Insertion,
    pub theme: Theme,
    pub position: Position,
    /// Tones at the start and the end of a dictation.
    pub sounds: bool,
    /// No motion, even if the system allows it.
    pub still: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub speech: Speech,
    /// Name of the speech model for Vosk. Stays chosen while another provider listens.
    pub vosk_model: Option<String>,
    pub correct: bool,
    /// Stays chosen while the correction is off.
    pub corrector: Corrector,
    pub openai_model: Option<Model>,
    pub styles: Vec<Style>,
    /// Id of the style in use.
    pub style: u32,
    pub hotkey: Combination,
    pub hotkey_mode: Mode,
    pub general: General,
}

impl Default for Settings {
    fn default() -> Self {
        let style = |id, name: &str, text: &str| Style {
            id,
            name: name.into(),
            text: text.into(),
        };
        Self {
            speech: Speech::default(),
            vosk_model: None,
            correct: false,
            corrector: Corrector::default(),
            openai_model: None,
            styles: vec![
                style(STANDARD, "Standard", ""),
                style(1, "Caveman", CAVEMAN_CORRECTION_PROMPT),
            ],
            style: STANDARD,
            hotkey: Combination::default(),
            hotkey_mode: Mode::default(),
            general: General::default(),
        }
    }
}

impl Settings {
    /// Instruction for the corrector. An unknown style falls back to the standard text.
    pub fn instruction(&self, language: &str) -> &str {
        let text = self
            .styles
            .iter()
            .find(|style| style.id == self.style)
            .map_or("", |style| &style.text);
        correction_prompt(text, language)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    OpenAi,
    Anthropic,
}

impl Speech {
    /// The account it needs.
    pub fn service(self) -> Option<Service> {
        match self {
            Self::OpenAi => Some(Service::OpenAi),
            Self::Anthropic => Some(Service::Anthropic),
            Self::Vosk | Self::Mock => None,
        }
    }
}

impl Corrector {
    /// The account it needs.
    pub fn service(self) -> Option<Service> {
        match self {
            Self::OpenAi => Some(Service::OpenAi),
            Self::Anthropic => Some(Service::Anthropic),
            Self::Mock => None,
        }
    }
}

impl Settings {
    /// A missing file means the defaults. For any other error the caller uses the defaults too, but
    /// has to tell the user. A damaged file is copied first, because it may hold own instructions
    /// and the next save replaces it.
    pub fn load(file: &Path) -> io::Result<Self> {
        match fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes).or_else(|e| {
                fs::write(file.with_extension("damaged"), &bytes)?;
                Err(e.into())
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Replaces the file in one step, so a crash leaves the old or the new choice.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let new = file.with_extension("new");
        fs::write(&new, serde_json::to_vec_pretty(self)?)?;
        fs::rename(&new, file)
    }

    /// Replaces the style `id`, or adds and selects a new one for None. The error is a code for the
    /// window.
    pub fn save_style(
        &mut self,
        id: Option<u32>,
        name: &str,
        text: &str,
    ) -> Result<(), &'static str> {
        let (name, text) = (name.trim(), text.trim());
        if name.is_empty() {
            return Err("name-empty");
        }
        let same = |style: &Style| style.name.to_lowercase() == name.to_lowercase();
        if self.styles.iter().any(|s| Some(s.id) != id && same(s)) {
            return Err("name-taken");
        }
        if text.is_empty() {
            return Err("text-empty");
        }
        let standard =
            id == Some(STANDARD) && correction_prompt(text, "de") == DEFAULT_CORRECTION_PROMPT;
        let text = if standard { "" } else { text };
        let new = Style {
            id: id.unwrap_or_else(|| self.styles.iter().map(|s| s.id).max().unwrap_or(0) + 1),
            name: name.into(),
            text: text.into(),
        };
        if id.is_none() {
            self.style = new.id;
            self.styles.push(new);
            return Ok(());
        }
        let old = self.styles.iter_mut().find(|s| s.id == new.id);
        *old.ok_or("style-missing")? = new;
        Ok(())
    }

    /// The standard style stays. It also takes over when the style in use goes.
    pub fn delete_style(&mut self, id: u32) {
        if id == STANDARD {
            return;
        }
        self.styles.retain(|style| style.id != id);
        if self.style == id {
            self.style = STANDARD;
        }
    }

    /// The choice after signing out. The model belongs to the account and goes with it.
    pub fn without(mut self, service: Service) -> Self {
        if self.speech.service() == Some(service) {
            self.speech = Speech::Vosk;
        }
        if self.corrector.service() == Some(service) {
            self.correct = false;
        }
        if service == Service::OpenAi {
            self.openai_model = None;
        }
        self
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static DIRS: AtomicU32 = AtomicU32::new(0);

    pub struct Dir(PathBuf);
    impl Dir {
        pub fn new(name: &str) -> Self {
            // Tests run at the same time and may choose the same name.
            let count = DIRS.fetch_add(1, Ordering::Relaxed);
            let id = std::process::id();
            let dir = std::env::temp_dir().join(format!("sona-settings-{name}-{id}-{count}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        pub fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn cloud() -> Settings {
        Settings {
            speech: Speech::OpenAi,
            correct: true,
            corrector: Corrector::OpenAi,
            openai_model: Some(Model {
                slug: "gpt-x".into(),
                name: "GPT X".into(),
                settings: "low|1".into(),
            }),
            hotkey: "ctrl+shift+space".parse().unwrap(),
            hotkey_mode: Mode::Toggle,
            ..Settings::default()
        }
    }

    #[test]
    fn the_choice_survives_a_restart() {
        let dir = Dir::new("restart");
        assert_eq!(Settings::load(&dir.file()).unwrap(), Settings::default());
        Settings::default().save(&dir.file()).unwrap();
        cloud().save(&dir.file()).unwrap();
        assert_eq!(Settings::load(&dir.file()).unwrap(), cloud());
    }

    #[test]
    fn the_defaults_stay_on_the_device() {
        let settings = Settings::default();
        assert_eq!(settings.speech, Speech::Vosk);
        assert!(!settings.correct);
    }

    #[test]
    fn a_damaged_file_is_reported_and_kept() {
        let dir = Dir::new("damaged");
        for text in ["", "{", r#"{"speech":"unknown"}"#, r#"{"hotkey":"win+l"}"#] {
            fs::write(dir.file(), text).unwrap();
            assert!(Settings::load(&dir.file()).is_err(), "{text}");
            assert_eq!(fs::read_to_string(dir.file()).unwrap(), text);
        }
        Settings::default().save(&dir.file()).unwrap();
        let copy = fs::read(dir.file().with_extension("damaged")).unwrap();
        assert!(!copy.is_empty() && serde_json::from_slice::<Settings>(&copy).is_err());
    }

    #[test]
    fn styles_can_be_added_changed_and_deleted() {
        let mut settings = Settings::default();
        assert_eq!(settings.instruction("de"), DEFAULT_CORRECTION_PROMPT);
        settings
            .save_style(None, " Stichpunkte ", "Gliedere.")
            .unwrap();
        assert_eq!(settings.instruction("de"), "Gliedere.");
        let id = settings.style;
        settings
            .save_style(Some(id), "stichpunkte", "Kürze.")
            .unwrap();
        assert_eq!(settings.instruction("de"), "Kürze.");

        let before = settings.clone();
        let mut save = |id, name, text| settings.save_style(id, name, text);
        assert_eq!(save(None, " ", "x"), Err("name-empty"));
        assert_eq!(save(None, "STANDARD", "x"), Err("name-taken"));
        assert_eq!(save(None, "Neu", " "), Err("text-empty"));
        assert_eq!(save(Some(99), "Neu", "x"), Err("style-missing"));
        assert_eq!(settings, before);

        settings.delete_style(id);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_standard_style_stays_and_follows_updates() {
        let mut settings = Settings::default();
        settings.delete_style(STANDARD);
        assert_eq!(settings, Settings::default());
        let mut save = |text| settings.save_style(Some(STANDARD), "Standard", text);
        save("Eigener Text").unwrap();
        for language in ["de", "en"] {
            let mut settings = settings.clone();
            settings
                .save_style(Some(STANDARD), "Standard", correction_prompt("", language))
                .unwrap();
            assert_eq!(settings, Settings::default());
        }
    }

    #[test]
    fn a_deleted_style_does_not_come_back() {
        let dir = Dir::new("styles");
        let mut settings = Settings::default();
        settings.delete_style(1);
        settings.save(&dir.file()).unwrap();
        assert_eq!(Settings::load(&dir.file()).unwrap(), settings);
    }

    #[test]
    fn signing_out_resets_only_what_used_the_account() {
        let left = cloud().without(Service::OpenAi);
        assert_eq!(left.speech, Speech::Vosk);
        assert!(!left.correct);
        assert_eq!(left.openai_model, None);
        assert_eq!(left.styles, cloud().styles);

        assert_eq!(cloud().without(Service::Anthropic), cloud());
    }
}
