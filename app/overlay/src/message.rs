//! What the app and the window say to each other.

use serde::{Deserialize, Serialize};
use serde_json::Value;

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
        /// Nothing is above the game without one, until the menu opens.
        scene: Option<Scene>,
        /// Cover the screen instead of the game, to try without the game.
        on_screen: bool,
        /// The game answers the app. Wayland may hide its window from us, so this
        /// is then the only sign that it runs.
        connected: bool,
    },
    /// What the menu offers, for its page.
    Offer { content: Value },
    /// Make the scene clickable, or give the hand back to the game.
    Edit { on: bool },
    /// Open the menu, or give the hand back to the game.
    Menu { on: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub address: String,
    /// Address of the panel that edits it, if it has one.
    pub editor: Option<String>,
}

/// From the window to the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum News {
    /// Sent at the start, then at each change.
    State(State),
    /// The user chose another scene in the menu, or none. It is written as in the
    /// content of the menu.
    Chosen(Option<Value>),
    /// The window cannot exist and ends.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub place: Where,
    /// The scene receives the mouse, and the game does not.
    pub editing: bool,
    /// The menu is open, and receives the mouse and the keyboard.
    pub menu: bool,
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
