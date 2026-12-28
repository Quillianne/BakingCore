//! The transparent window that shows a scene above the game.
//!
//! It runs in a process of its own, so that it can crash, or choose how to talk
//! to the desktop, without touching the app. The app gives [`Order`]s on its
//! standard input, one JSON value per line, and reads [`News`] on its output.
//!
//! Nothing is added to the game and its process is never opened: the window only
//! looks at where the game's window is, as any program can.

mod message;
mod page;
mod place;
mod platform;
mod shortcut;
mod window;

pub use message::{News, Order, State, Where};
pub use shortcut::{Shortcuts, is_same_shortcut, is_shortcut};
pub use window::{Options, run};
