//! The installations of the game, and whether they let us follow matches.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use bakingcore::{
    GameAddress,
    game_config::{GameConfig, StatsApiSettings, documents_folder, find_installations},
};
use serde::Serialize;

use crate::{backend::Backend, problem::Problem};

/// States per second asked to the game. Smooth, and half of what it can do.
const PACKET_RATE: u32 = 60;
/// Time between two looks at the files of the game.
const PERIOD: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    pub folder: PathBuf,
    /// The file that turns the API on.
    pub file: Option<PathBuf>,
    pub enabled: bool,
    pub packet_rate: f64,
    /// The original file was saved and can be put back.
    pub has_backup: bool,
    pub problem: Option<Problem>,
}

impl Installation {
    /// The app had turned the API on, and something else turned it off.
    pub fn was_reset(&self) -> bool {
        self.has_backup && !self.enabled
    }
}

/// The installations found, then the folder chosen by the user.
pub fn installations(chosen: Option<&Path>) -> Vec<Installation> {
    folders(chosen)
        .into_iter()
        .map(|folder| match read(&folder) {
            Ok((config, settings)) => Installation {
                file: Some(config.path().to_owned()),
                enabled: settings.is_enabled(),
                packet_rate: settings.packet_rate,
                has_backup: config.has_backup(),
                problem: None,
                folder,
            },
            Err(problem) => Installation {
                file: None,
                enabled: false,
                packet_rate: 0.0,
                has_backup: false,
                problem: Some(problem),
                folder,
            },
        })
        .collect()
}

/// Where the game will listen, according to its own file.
pub fn address(chosen: Option<&Path>) -> GameAddress {
    folders(chosen)
        .iter()
        .filter_map(|folder| read(folder).ok())
        .map(|(_, settings)| settings)
        .find(StatsApiSettings::is_enabled)
        .map(|settings| settings.address())
        .unwrap_or_default()
}

/// Notices what the game, or its updates, change in its files.
pub async fn watch(backend: Arc<Backend>) {
    loop {
        backend.check_game().await;
        tokio::time::sleep(PERIOD).await;
    }
}

/// Returns whether the file had to change.
pub fn enable(folder: &Path) -> Result<bool, Problem> {
    Ok(GameConfig::open(folder)?.enable(PACKET_RATE)?)
}

pub fn restore(folder: &Path) -> Result<(), Problem> {
    Ok(GameConfig::open(folder)?.restore()?)
}

fn read(folder: &Path) -> Result<(GameConfig, StatsApiSettings), Problem> {
    let config = GameConfig::open(folder)?;
    let settings = config.read()?;
    Ok((config, settings))
}

fn folders(chosen: Option<&Path>) -> Vec<PathBuf> {
    let mut folders = find_installations();
    // The same folder can be written in several ways, such as in lower case.
    let real = |folder: &Path| fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    // The one in the documents goes with the game, which was found since.
    let goes_with_the_game = |folder: &Path| {
        !folders.is_empty()
            && documents_folder().is_some_and(|documents| real(&documents) == real(folder))
    };
    if let Some(chosen) = chosen
        && !goes_with_the_game(chosen)
        && !folders.iter().any(|folder| real(folder) == real(chosen))
    {
        folders.push(chosen.to_owned());
    }
    folders
}
