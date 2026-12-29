//! Texts that a plugin shows to users, in one or several languages.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

const ENGLISH: &str = "en";

/// Written `"Editor"`, or `{ "en": "Editor", "fr": "Éditeur" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Shape", into = "Shape")]
pub struct Text {
    /// The text itself when there is only one, or the English one.
    main: String,
    /// Every language, English included. Empty when there is only one text.
    languages: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, expecting = "expected a text, or one per language")]
enum Shape {
    One(String),
    PerLanguage(BTreeMap<String, String>),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidText {
    #[error("a text in several languages needs one in English, as `en`")]
    NoEnglish,
    #[error("`{0}` is not a language, such as `fr` or `pt-BR`")]
    Language(String),
}

impl Text {
    /// The text in the closest language: `fr` also serves `fr-CA`. English if
    /// there is none.
    pub fn in_language(&self, language: &str) -> &str {
        let short = language.split('-').next().unwrap_or(language);
        let found = self.languages.get(language);
        found
            .or_else(|| self.languages.get(short))
            .unwrap_or(&self.main)
    }

    pub fn in_english(&self) -> &str {
        &self.main
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self {
            main: text.into(),
            languages: BTreeMap::new(),
        }
    }
}

impl TryFrom<Shape> for Text {
    type Error = InvalidText;

    fn try_from(shape: Shape) -> Result<Self, InvalidText> {
        let languages = match shape {
            Shape::One(text) => return Ok(text.as_str().into()),
            Shape::PerLanguage(languages) => languages,
        };
        if let Some(wrong) = languages.keys().find(|language| !is_language(language)) {
            return Err(InvalidText::Language(wrong.clone()));
        }
        let main = languages.get(ENGLISH).ok_or(InvalidText::NoEnglish)?;
        Ok(Self {
            main: main.clone(),
            languages,
        })
    }
}

impl From<Text> for Shape {
    fn from(text: Text) -> Self {
        if text.languages.is_empty() {
            Self::One(text.main)
        } else {
            Self::PerLanguage(text.languages)
        }
    }
}

/// The same form as in the contract of overlays.
fn is_language(name: &str) -> bool {
    let (language, region) = match name.split_once('-') {
        Some((language, region)) => (language, Some(region)),
        None => (name, None),
    };
    (2..=3).contains(&language.len())
        && language.bytes().all(|byte| byte.is_ascii_lowercase())
        && region.is_none_or(|region| {
            region.len() == 2 && region.bytes().all(|byte| byte.is_ascii_uppercase())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn read(value: Value) -> Result<Text, String> {
        serde_json::from_value(value).map_err(|error| error.to_string())
    }

    #[test]
    fn one_text_is_for_every_language() {
        let text = read(json!("Cast")).unwrap();
        assert_eq!(text.in_language("fr"), "Cast");
        assert_eq!(text.in_english(), "Cast");
        assert_eq!(serde_json::to_value(text).unwrap(), "Cast");
    }

    #[test]
    fn chooses_the_closest_language() {
        let written = json!({ "en": "Editor", "fr": "Éditeur", "pt-BR": "Editor de cenas" });
        let text = read(written.clone()).unwrap();
        assert_eq!(text.in_language("fr"), "Éditeur");
        assert_eq!(text.in_language("fr-CA"), "Éditeur");
        assert_eq!(text.in_language("pt-BR"), "Editor de cenas");
        assert_eq!(text.in_language("de"), "Editor");
        assert_eq!(serde_json::to_value(text).unwrap(), written);
    }

    #[test]
    fn says_what_is_wrong() {
        assert!(
            read(json!({ "fr": "Éditeur" }))
                .unwrap_err()
                .contains("English")
        );
        let unknown = json!({ "en": "Editor", "French": "Éditeur" });
        assert!(read(unknown).unwrap_err().contains("`French`"));
        assert!(read(json!(3)).unwrap_err().contains("one per language"));
    }
}
