//! What the apps say, in every language they speak. One JSON file per language with the same keys.
//! `{name}` marks a value that the app fills in.
#![forbid(unsafe_code)]
use std::collections::BTreeMap;

const ENGLISH: &str = include_str!("../texts/en.json");
const GERMAN: &str = include_str!("../texts/de.json");

pub struct Texts {
    /// Language tag for the user interface.
    pub language: &'static str,
    /// The whole file, for user interfaces that are not written in Rust.
    pub json: &'static str,
    entries: BTreeMap<String, String>,
}

impl Texts {
    /// For the first tag, such as `de-AT`, whose language exists. Otherwise English.
    pub fn new<T: AsRef<str>>(preferred: impl IntoIterator<Item = T>) -> Self {
        let (language, json) = preferred
            .into_iter()
            .find_map(|tag| {
                let primary = tag.as_ref().split(['-', '_']).next()?;
                match primary.to_ascii_lowercase().as_str() {
                    "de" => Some(("de", GERMAN)),
                    "en" => Some(("en", ENGLISH)),
                    _ => None,
                }
            })
            .unwrap_or(("en", ENGLISH));
        Self {
            language,
            json,
            // The tests read every file.
            entries: serde_json::from_str(json).unwrap_or_default(),
        }
    }

    /// An unknown key comes back unchanged, so that a mistake stays visible.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries.get(key).map_or(key, String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key with the values its text expects.
    fn shape(json: &str) -> BTreeMap<String, Vec<String>> {
        let entries: BTreeMap<String, String> = serde_json::from_str(json).unwrap();
        assert_eq!(entries.len(), json.matches("\": \"").count(), "a key twice");
        let shape = entries.into_iter().map(|(key, text)| {
            assert!(!text.trim().is_empty(), "{key} is empty");
            let mut values: Vec<_> = text
                .split('{')
                .skip(1)
                .map(|rest| rest.split_once('}').unwrap().0.to_owned())
                .collect();
            values.sort();
            (key, values)
        });
        shape.collect()
    }

    #[test]
    fn every_language_has_the_same_keys_and_values() {
        assert_eq!(shape(GERMAN), shape(ENGLISH));
    }

    #[test]
    fn the_first_known_language_wins_and_english_is_the_default() {
        let language = |tags: &[&str]| Texts::new(tags).language;
        assert_eq!(language(&["de-AT", "en-US"]), "de");
        assert_eq!(language(&["fr-FR", "DE"]), "de");
        assert_eq!(language(&["en_GB", "de"]), "en");
        assert_eq!(language(&["fr", "den", ""]), "en");
        assert_eq!(language(&[]), "en");
    }

    #[test]
    fn an_unknown_key_stays_visible() {
        let texts = Texts::new(["de"]);
        assert_eq!(texts.get("tray.quit"), "Sona beenden");
        assert_eq!(texts.get("no.such.key"), "no.such.key");
    }
}
