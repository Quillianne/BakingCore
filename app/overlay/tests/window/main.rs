//! Opens the real window above a window that stands in for the game, and uses the
//! mouse and the keyboard as a player would.
//!
//! On Linux it needs X11 and a compositor, see the README. This program plays all
//! the parts: the test, the game and the overlay.

#[cfg(any(windows, target_os = "linux"))]
mod desktop;
#[cfg(any(windows, target_os = "linux"))]
mod scenario;

fn main() {
    #[cfg(any(windows, target_os = "linux"))]
    scenario::main();
    #[cfg(not(any(windows, target_os = "linux")))]
    println!("there is no game to cover on this system");
}
