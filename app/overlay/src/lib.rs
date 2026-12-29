//! The transparent windows that show a scene and a menu above the game.
//!
//! They run in a process of their own, so that it can crash, or choose how to talk
//! to the desktop, without touching the app. The app gives [`Order`]s on its
//! standard input, one JSON value per line, and reads [`News`] on its output.
//!
//! Nothing is added to the game and its process is never opened: the windows only
//! look at where the game's window is, as any program can.

mod message;
mod page;
mod place;
mod platform;
mod shortcut;
mod window;

pub use message::{News, Order, Scene, State, Where};
pub use page::File;
pub use shortcut::{Shortcuts, is_same_shortcut, is_shortcut};
pub use window::{Files, Menu, Options, run};
