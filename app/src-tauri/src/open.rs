//! Opens addresses and folders in the programs of the user.
//!
//! `tauri-plugin-opener` must not be registered as a plugin of Tauri. It would add
//! its script to every page, and on Windows to those of plugins too, where it takes
//! the clicks on links to call a command that these pages may not use.

use tauri_plugin_opener::{Error, open_path, open_url};

pub fn url(url: &str) -> Result<(), Error> {
    #[cfg(target_os = "linux")]
    if let Some(result) = from_app_image(url) {
        return result;
    }
    open_url(url, None::<&str>)
}

pub fn folder(path: &str) -> Result<(), Error> {
    #[cfg(target_os = "linux")]
    if let Some(result) = from_app_image(path) {
        return result;
    }
    open_path(path, None::<&str>)
}

/// Browsers and file managers may not start with the libraries of the AppImage.
#[cfg(target_os = "linux")]
fn from_app_image(target: &str) -> Option<Result<(), Error>> {
    use std::process::{Command, Stdio};

    std::env::var_os("APPDIR")?;
    let mut command = Command::new("xdg-open");
    command
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    bakingcore_host::leave_app_image(&mut command);
    Some(command.spawn().map_err(Error::from).map(|mut child| {
        // It can last as long as the browser.
        std::thread::spawn(move || child.wait());
    }))
}
