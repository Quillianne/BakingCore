//! Replaces the app with a newer version, when the user asks for it.
//!
//! The list of versions is read from the releases of the project. Each installer
//! is signed, and refused unless the key in `tauri.conf.json` made the signature.
//!
//! `tauri.conf.json` gives two lists: the one of stable versions, then the one of
//! betas, which also has the stable versions that follow them.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use reqwest::StatusCode;
use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Manager, Url, utils::platform::bundle_type};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tokio::sync::Mutex;

use crate::{
    backend::Backend,
    problem::{Code, Problem},
};

const PERIOD: Duration = Duration::from_secs(6 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);
/// Time between two signs of progress shown to the user.
const PROGRESS: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UpdateView {
    /// This copy of the app cannot replace itself.
    #[default]
    Unsupported,
    /// No newer version is known.
    None,
    Available {
        version: String,
    },
    Downloading {
        version: String,
        /// Absent if the size is not known.
        percent: Option<u8>,
    },
    /// The app is about to close.
    Installing {
        version: String,
    },
}

/// The version found. Held while something is done with it.
#[derive(Default)]
pub struct Updates(Mutex<Option<Update>>);

/// Whether this copy came from an installer, and the project signs its versions.
fn is_supported(app: &AppHandle) -> bool {
    let updater = app.config().plugins.0.get("updater");
    let key = updater.and_then(|updater| updater["pubkey"].as_str());
    key.is_some_and(|key| !key.is_empty()) && bundle_type().is_some() && !cfg!(target_os = "macos")
}

/// Looks for a new version now, then from time to time.
pub async fn watch(app: AppHandle) {
    if !is_supported(&app) {
        return;
    }
    show(&app, UpdateView::None);
    loop {
        if let Err(problem) = check(&app).await {
            tracing::info!(detail = problem.detail, "no news of the app's versions");
        }
        tokio::time::sleep(PERIOD).await;
    }
}

pub async fn check(app: &AppHandle) -> Result<UpdateView, Problem> {
    if !is_supported(app) {
        return Ok(UpdateView::Unsupported);
    }
    let updates = app.state::<Updates>();
    // An installation in progress already knows what it installs.
    let Ok(mut found) = updates.0.try_lock() else {
        return Ok(current(app));
    };
    let list = list(app)?;
    let updater = app
        .updater_builder()
        .endpoints(vec![list.clone()])
        .and_then(|builder| builder.build())
        .map_err(unreachable)?;
    *found = match updater.check().await {
        // The updater gives the same error whatever the server refuses. Before the
        // first release, the list does not exist, which is not a problem.
        Err(Error::ReleaseNotFound) if is_missing(list).await => None,
        result => result.map_err(unreachable)?,
    };
    let view = match &*found {
        Some(update) => available(update),
        None => UpdateView::None,
    };
    show(app, view.clone());
    Ok(view)
}

/// The list of versions that this one follows.
fn list(app: &AppHandle) -> Result<Url, Problem> {
    let updater = app.config().plugins.0.get("updater");
    let position = position(&app.package_info().version);
    let list = updater.and_then(|updater| updater["endpoints"][position].as_str());
    list.unwrap_or_default().parse().map_err(unreachable)
}

/// Where this list is in `tauri.conf.json`. A version such as `1.2.0-beta.1` is a
/// beta, and stops being one with the update to `1.2.0`.
fn position(version: &Version) -> usize {
    usize::from(!version.pre.is_empty())
}

/// Whether the server answers that there is nothing at this address.
async fn is_missing(address: Url) -> bool {
    let Ok(client) = reqwest::Client::builder().timeout(TIMEOUT).build() else {
        return false;
    };
    let answer = client.head(address).send().await;
    answer.is_ok_and(|answer| answer.status() == StatusCode::NOT_FOUND)
}

/// Downloads the version that was found, installs it and starts it. The app
/// closes in between, so this only comes back after a failure.
pub async fn install(app: &AppHandle) -> Result<(), Problem> {
    let updates = app.state::<Updates>();
    let Ok(found) = updates.0.try_lock() else {
        return Ok(());
    };
    let Some(update) = &*found else {
        return Err(Problem::new(Code::Other, "there is no new version"));
    };
    let result = download_and_install(app, update).await;
    if result.is_err() {
        show(app, available(update));
    }
    result
}

async fn download_and_install(app: &AppHandle, update: &Update) -> Result<(), Problem> {
    let version = &update.version;
    let mut received = 0;
    let mut shown: Option<Instant> = None;
    let progress = |length: usize, total: Option<u64>| {
        received += length as u64;
        if shown.is_none_or(|shown| shown.elapsed() >= PROGRESS) {
            shown = Some(Instant::now());
            let percent = total
                .filter(|total| *total > 0)
                .map(|total| (received * 100 / total).min(100) as u8);
            let version = version.clone();
            show(app, UpdateView::Downloading { version, percent });
        }
    };
    let bytes = update
        .download(progress, || {})
        .await
        .map_err(|error| match error {
            Error::Reqwest(_) | Error::Network(_) => unreachable(error),
            _ => Problem::new(Code::UpdateRefused, error),
        })?;
    show(
        app,
        UpdateView::Installing {
            version: version.clone(),
        },
    );

    let backend = Arc::clone(&app.state::<Arc<Backend>>());
    // The installer of Windows ends the app at once: plugins have to save their
    // work before, and to let go of the files that it replaces.
    if cfg!(windows) {
        backend.stop().await;
    }
    let update = update.clone();
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await;
    let installed = match installed {
        Ok(result) => result.map_err(|error| Problem::new(Code::UpdateFailed, error)),
        Err(error) => Err(Problem::new(Code::UpdateFailed, error)),
    };
    if installed.is_err() {
        backend.start().await;
    } else {
        app.request_restart();
    }
    installed
}

fn available(update: &Update) -> UpdateView {
    UpdateView::Available {
        version: update.version.clone(),
    }
}

fn current(app: &AppHandle) -> UpdateView {
    app.state::<Arc<Backend>>().update.borrow().clone()
}

fn show(app: &AppHandle, view: UpdateView) {
    app.state::<Arc<Backend>>().update.send_replace(view);
}

fn unreachable(error: impl ToString) -> Problem {
    Problem::new(Code::UpdateUnreachable, error)
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{Url, is_missing, position};

    /// Gives this status to whoever asks, once.
    async fn server(status: &'static str) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 4096]).await.unwrap();
            let answer =
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(answer.as_bytes()).await.unwrap();
        });
        list_at(address)
    }

    fn list_at(address: SocketAddr) -> Url {
        format!("http://{address}/latest.json").parse().unwrap()
    }

    #[test]
    fn only_betas_follow_the_list_of_betas() {
        assert_eq!(position(&"0.2.0-beta.1".parse().unwrap()), 1);
        assert_eq!(position(&"0.2.0".parse().unwrap()), 0);
    }

    #[tokio::test]
    async fn only_a_missing_list_means_that_nothing_is_published() {
        assert!(is_missing(server("404 Not Found").await).await);
        assert!(!is_missing(server("503 Service Unavailable").await).await);
        assert!(!is_missing(server("429 Too Many Requests").await).await);

        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = closed.local_addr().unwrap();
        drop(closed);
        assert!(!is_missing(list_at(address)).await);
    }
}
