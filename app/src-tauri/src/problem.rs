//! Errors as the interface receives them.

use bakingcore::game_config::GameConfigError;
use bakingcore_host::{HostError, PackageError};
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

impl From<HostError> for Problem {
    fn from(error: HostError) -> Self {
        let code = match error {
            HostError::Package(error) => return error.into(),
            HostError::Port { .. } => Code::PortInUse,
            HostError::Io { .. } => Code::File,
            HostError::Link(_) => Code::InvalidPlugin,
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
