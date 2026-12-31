//! What each system does its own way.
//!
//! Each file offers the same thing: `prepare`, `set_up` and `builder` before a
//! window exists, then a `Desktop`, which has to `adopt` each window before it is
//! shown. `place` puts a window somewhere, and `keep` is called regularly after that.

#[cfg(target_os = "linux")]
mod layer_shell;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;

use tao::window::{Theme, WindowBuilder};

fn common_builder() -> WindowBuilder {
    WindowBuilder::new()
        .with_title("BakingCore overlay")
        // What is drawn above a game is easier to read this way. It also saves
        // asking the desktop, which can take long to answer.
        .with_theme(Some(Theme::Dark))
        .with_transparent(true)
        .with_visible(false)
        .with_focused(false)
}
