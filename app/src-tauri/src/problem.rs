//! Errors as the interface receives them.

use bakingcore::game_config::GameConfigError;
use bakingcore_host::{ArchiveError, CatalogError, HostError, PackageError, PlanError};
use bakingcore_simulator::StartError;
use serde::Serialize;

/// The interface explains `code` in the user's language. `detail` is technical
/// and stays in English.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub code: Code,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Code {
    /// The local server cannot open its port.
    PortInUse,
    /// The app could not start, so there are no plugins.
    NotStarted,
    /// The chosen folder holds no plugin.
    NotAPlugin,
    /// The plugin was made for another version of the app.
    WrongApi,
    /// The files of the plugin hold a mistake.
    InvalidPlugin,
    /// The catalogue cannot be reached.
    CatalogUnreachable,
    /// What was received is not what was reviewed.
    CatalogAltered,
    /// What will be installed is no longer what was shown.
    PlanChanged,
    /// Something else that the plugin needs is not available.
    PlanMissing,
    /// An installed plugin provides the same thing.
    PlanConflict,
    /// The folder is not the one of the game.
    NotTheGame,
    /// There is no original file to put back.
    NoBackup,
    /// This is not the address of a PC.
    PcAddress,
    PcUnreachable,
    /// The other PC shows no code.
    PcNotPairing,
    PcCodeRefused,
    /// The address is the one of this PC.
    PcItself,
    PcVersion,
    /// The versions of the app cannot be read or downloaded.
    UpdateUnreachable,
    /// The new version is not signed by the project.
    UpdateRefused,
    UpdateFailed,
    /// The shortcut is not one, or would take a key that the game needs.
    Shortcut,
    /// A file cannot be read or written.
    File,
    Other,
}

impl Problem {
    pub fn new(code: Code, detail: impl ToString) -> Self {
        Self {
            code,
            detail: detail.to_string(),
        }
    }
}

impl From<PackageError> for Problem {
    fn from(error: PackageError) -> Self {
        use bakingcore_api::manifest::InvalidManifest;
        let code = match &error {
            PackageError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
                Code::NotAPlugin
            }
            PackageError::Io { .. } => Code::File,
            PackageError::Invalid {
                source: InvalidManifest::Api(_),
                ..
            } => Code::WrongApi,
            _ => Code::InvalidPlugin,
        };
        Self::new(code, error)
    }
}

impl From<ArchiveError> for Problem {
    fn from(error: ArchiveError) -> Self {
        let code = match error {
            ArchiveError::Io { .. } => Code::File,
            ArchiveError::Zip(_) => Code::NotAPlugin,
            _ => Code::InvalidPlugin,
        };
        Self::new(code, error)
    }
}

impl From<HostError> for Problem {
    fn from(error: HostError) -> Self {
        let code = match error {
            HostError::Package(error) => return error.into(),
            HostError::Port { .. } => Code::PortInUse,
            HostError::Io { .. } => Code::File,
            HostError::Link(_) => Code::InvalidPlugin,
            HostError::Archive(error) => return error.into(),
            HostError::Catalog(CatalogError::Network(_)) => Code::CatalogUnreachable,
            HostError::Catalog(CatalogError::Io { .. }) => Code::File,
            HostError::Catalog(CatalogError::None) => Code::Other,
            HostError::Catalog(_) => Code::CatalogAltered,
            HostError::Plan(PlanError::Missing { .. } | PlanError::Outdated { .. }) => {
                Code::PlanMissing
            }
            HostError::Plan(PlanError::Conflict { .. }) => Code::PlanConflict,
            // The list shown was not the latest.
            HostError::Plan(_) | HostError::PlanChanged => Code::PlanChanged,
            _ => Code::Other,
        };
        Self::new(code, error)
    }
}

impl From<GameConfigError> for Problem {
    fn from(error: GameConfigError) -> Self {
        let code = match error {
            GameConfigError::NoFile(_) => Code::NotTheGame,
            GameConfigError::NoBackup => Code::NoBackup,
            GameConfigError::Io { .. } => Code::File,
            GameConfigError::Rate => Code::Other,
        };
        Self::new(code, error)
    }
}

impl From<StartError> for Problem {
    fn from(error: StartError) -> Self {
        Self::new(Code::Other, error)
    }
}
