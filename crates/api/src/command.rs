//! Commands the game accepts on the same sockets.
//!
//! The reference describes no reply: a command that was written to the socket
//! may still be ignored by the game, for instance a camera change while playing.

use serde::{Deserialize, Serialize};

/// What the spectator camera looks at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(type = "string"))]
#[serde(into = "String", try_from = "String")]
pub enum Focus {
    Ball,
    /// A player, by their spectator shortcut.
    Player(u32),
}

impl From<Focus> for String {
    fn from(focus: Focus) -> Self {
        match focus {
            Focus::Ball => "Ball".into(),
            Focus::Player(shortcut) => shortcut.to_string(),
        }
    }
}

impl TryFrom<String> for Focus {
    type Error = InvalidCommand;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.eq_ignore_ascii_case("ball") {
            return Ok(Self::Ball);
        }
        text.parse()
            .map(Self::Player)
            .map_err(|_| InvalidCommand::Focus)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
/// How the camera is held.
pub enum CameraView {
    Fly,
    SoftAttach,
    HardAttach,
    PlayerView,
    AutoCam,
    #[serde(rename = "Camera_Director")]
    Director,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "Command", content = "Data")]
pub enum Command {
    /// Moves the camera. Only while spectating or watching a replay.
    #[serde(rename_all = "PascalCase")]
    ChangePOV {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus: Option<Focus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        perspective: Option<CameraView>,
    },
    #[serde(rename_all = "PascalCase")]
    LoadReplay {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_name: Option<String>,
        /// Only used by the game when there is no file name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// Only while watching a replay.
    #[serde(rename_all = "PascalCase")]
    SeekReplay {
        /// Takes precedence over the time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time_seconds: Option<f64>,
    },
    /// Only while watching a replay. `1.0` is the normal speed.
    #[serde(rename_all = "PascalCase")]
    SetGameSpeed { speed: f64 },
    SetHUDVisibility {
        #[serde(rename = "bVisible")]
        visible: bool,
    },
    SetMatchPaused {
        #[serde(rename = "bPaused")]
        paused: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidCommand {
    #[error("the focus must be the ball or a player's shortcut number")]
    Focus,
    #[error("a camera change needs a focus or a perspective")]
    EmptyPov,
    #[error("loading a replay needs a file name or a path")]
    EmptyReplay,
    #[error("moving in a replay needs a frame or a time, and it cannot be negative")]
    Seek,
    #[error("the game speed must be zero or more")]
    Speed,
}

impl Command {
    /// Checks the rules of the reference, since the game gives no error back.
    pub fn validate(&self) -> Result<(), InvalidCommand> {
        let filled = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
        match self {
            Self::ChangePOV {
                focus: None,
                perspective: None,
            } => Err(InvalidCommand::EmptyPov),
            Self::LoadReplay { file_name, path } if !filled(file_name) && !filled(path) => {
                Err(InvalidCommand::EmptyReplay)
            }
            Self::SeekReplay {
                frame: None,
                time_seconds,
            } if !time_seconds.is_some_and(|time| time.is_finite() && time >= 0.0) => {
                Err(InvalidCommand::Seek)
            }
            Self::SetGameSpeed { speed } if !(speed.is_finite() && *speed >= 0.0) => {
                Err(InvalidCommand::Speed)
            }
            _ => Ok(()),
        }
    }

    pub fn encode(&self) -> String {
        // Holds only strings, numbers and booleans, so this cannot fail.
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn writes_the_documented_shape() {
        let cases = [
            (
                Command::ChangePOV {
                    focus: Some(Focus::Player(1)),
                    perspective: Some(CameraView::Director),
                },
                json!({ "Command": "ChangePOV", "Data": { "Focus": "1", "Perspective": "Camera_Director" } }),
            ),
            (
                Command::SeekReplay {
                    frame: Some(120),
                    time_seconds: None,
                },
                json!({ "Command": "SeekReplay", "Data": { "Frame": 120 } }),
            ),
            (
                Command::SetHUDVisibility { visible: false },
                json!({ "Command": "SetHUDVisibility", "Data": { "bVisible": false } }),
            ),
            (
                Command::SetMatchPaused { paused: true },
                json!({ "Command": "SetMatchPaused", "Data": { "bPaused": true } }),
            ),
        ];
        for (command, expected) in cases {
            let text = command.encode();
            assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
            assert_eq!(Command::parse(text.as_bytes()).unwrap(), command);
        }
    }

    #[test]
    fn refuses_what_the_game_would_ignore() {
        let refused = [
            Command::ChangePOV {
                focus: None,
                perspective: None,
            },
            Command::LoadReplay {
                file_name: Some(String::new()),
                path: None,
            },
            Command::SeekReplay {
                frame: None,
                time_seconds: Some(-1.0),
            },
            Command::SetGameSpeed { speed: f64::NAN },
        ];
        for command in refused {
            assert!(command.validate().is_err(), "{command:?}");
        }
        assert!(Command::SetGameSpeed { speed: 0.0 }.validate().is_ok());
    }
}
