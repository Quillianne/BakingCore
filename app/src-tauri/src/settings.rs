//! The user's choices, kept in a file.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    in_game::InGameSettings,
    problem::{Code, Problem},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub language: Language,
    pub theme: Theme,
    /// Closing the window leaves the app in the tray, so that plugins and the
    /// pages open in OBS go on.
    pub keep_running: bool,
    /// Where the game is, when the app does not find it by itself.
    pub game_folder: Option<PathBuf>,
    /// The game that plugins and links follow by default. That of this PC if
    /// absent.
    pub main_game: Option<String>,
    /// The tools of the menu that the user put in order, as `plugin/page`. The
    /// others come after.
    pub tool_order: Vec<String>,
    pub in_game: InGameSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Language {
    #[default]
    System,
    English,
    French,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            theme: Theme::default(),
            keep_running: true,
            game_folder: None,
            main_game: None,
            tool_order: Vec::new(),
            in_game: InGameSettings::default(),
        }
    }
}

impl Settings {
    /// Falls back on the default choices, since settings must never prevent the
    /// app from starting.
    pub fn read(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(%error, "the settings cannot be read");
                }
                return Self::default();
            }
        };
        serde_json::from_str(&text).unwrap_or_else(|error| {
            tracing::warn!(%error, "the settings are damaged and start again from zero");
            Self::default()
        })
    }

    /// Writes to a second file first, so that a crash cannot damage the first.
    pub fn write(&self, path: &Path) -> Result<(), Problem> {
        let write = || {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            let temporary = path.with_extension("tmp");
            fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
            fs::rename(&temporary, path)
        };
        write().map_err(|error| Problem::new(Code::File, format!("{}: {error}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart_and_a_damaged_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new").join("settings.json");
        assert_eq!(Settings::read(&path), Settings::default());

        let settings = Settings {
            theme: Theme::Light,
            keep_running: false,
            ..Settings::default()
        };
        settings.write(&path).unwrap();
        assert_eq!(Settings::read(&path), settings);

        fs::write(&path, r#"{ "language": "french", "later": 1 }"#).unwrap();
        assert_eq!(Settings::read(&path).language, Language::French);
        fs::write(&path, "{").unwrap();
        assert_eq!(Settings::read(&path), Settings::default());
    }
}
