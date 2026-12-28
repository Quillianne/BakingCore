//! What the app and the window say to each other.

use serde::{Deserialize, Serialize};

/// From the app to the window. The end of the stream closes the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Order {
    /// What to show and where. Sent again whenever a part of it changes.
    Show {
        /// Address of the scene.
        scene: String,
        /// Address of the panel that edits it, if it has one.
        editor: Option<String>,
        /// Cover the screen instead of the game, to try without the game.
        on_screen: bool,
        /// The game answers the app. Wayland may hide its window from us, so this
        /// is then the only sign that it runs.
        connected: bool,
    },
    /// Make the window clickable, or give the hand back to the game.
    Edit { on: bool },
}

/// From the window to the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum News {
    /// Sent at the start, then at each change.
    State(State),
    /// The window cannot exist and ends.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub place: Where,
    /// The window receives the mouse, and the game does not.
    pub editing: bool,
    /// The shortcut works. Another program may already use it.
    pub shortcut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Where {
    /// The game is not there.
    Waiting,
    /// The user went to another window, so the scene would be in the way.
    Behind,
    Shown,
    /// Shown, but the game says it has the screen for itself: the system may
    /// then display nothing above it.
    FullScreen,
}
