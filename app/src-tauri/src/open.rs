//! Opens addresses and folders in the programs of the user.

use tauri::AppHandle;
use tauri_plugin_opener::{Error, OpenerExt};

pub fn url(app: &AppHandle, url: &str) -> Result<(), Error> {
    #[cfg(target_os = "linux")]
    if let Some(result) = from_app_image(url) {
        return result;
    }
    app.opener().open_url(url, None::<&str>)
}

pub fn folder(app: &AppHandle, path: &str) -> Result<(), Error> {
    #[cfg(target_os = "linux")]
    if let Some(result) = from_app_image(path) {
        return result;
    }
    app.opener().open_path(path, None::<&str>)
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
