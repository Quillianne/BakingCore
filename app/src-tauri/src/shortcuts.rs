//! Listens to the shortcuts of plugins, whichever window is in front.
//!
//! The shortcut of the in-game window is not here: that window listens to it, and
//! it always wins over those of plugins.

use std::{collections::BTreeMap, sync::Arc};

use bakingcore_api::keys::Keys;
use bakingcore_host::ShortcutId;
use bakingcore_overlay::{Shortcuts, is_same_shortcut};
use tauri::AppHandle;
use tokio::sync::{mpsc, oneshot};

use crate::backend::Backend;

/// Keeps what is listened to equal to what plugins want, until the app closes.
pub async fn run(app: AppHandle, backend: Arc<Backend>) {
    let (sender, mut presses) = mpsc::unbounded_channel();
    let mut plugins = backend.plugin_changes.subscribe();
    let mut in_game = backend.in_game_shortcut.subscribe();
    let mut window = backend.in_game.subscribe();
    loop {
        let reserved = in_game.borrow_and_update().clone();
        plugins.borrow_and_update();
        window.borrow_and_update();
        let wanted = match backend.host(async |host| host.wanted_shortcuts()).await {
            Ok(mut wanted) => {
                wanted.retain(|keys, _| !is_same_shortcut(keys.as_str(), &reserved));
                wanted
            }
            // Without plugins, there is nothing to listen to.
            Err(_) => BTreeMap::new(),
        };
        let Some(working) = listen(&app, &wanted, &sender).await else {
            return;
        };
        let working = working
            .iter()
            .filter_map(|keys| wanted.get(keys).cloned())
            .collect();
        let _ = backend
            .host(async |host| {
                host.set_working_shortcuts(working);
                Ok(())
            })
            .await;
        backend.free_in_game_shortcut(reserved);

        loop {
            tokio::select! {
                Ok(()) = plugins.changed() => break,
                Ok(()) = in_game.changed() => break,
                // It may have left keys that a plugin waits for.
                Ok(()) = window.changed() => break,
                Some(keys) = presses.recv() => press(&backend, &wanted, &keys).await,
            }
        }
    }
}

async fn press(backend: &Backend, wanted: &BTreeMap<Keys, ShortcutId>, keys: &str) {
    let Some(id) = keys.parse().ok().and_then(|keys: Keys| wanted.get(&keys)) else {
        return;
    };
    let pressed = backend.host(async |host| host.press_shortcut(id.clone()));
    if let Err(problem) = pressed.await {
        tracing::warn!(detail = problem.detail, "a shortcut was lost");
    }
}

/// Gives the keys that work, or nothing if the app closes.
async fn listen(
    app: &AppHandle,
    wanted: &BTreeMap<Keys, ShortcutId>,
    presses: &mpsc::UnboundedSender<String>,
) -> Option<Vec<Keys>> {
    let wanted: Vec<Keys> = wanted.keys().cloned().collect();
    let presses = presses.clone();
    let (sender, working) = oneshot::channel();
    with_shortcuts(app, move |listening| {
        // Not without a need, since this takes a thread or a hidden window.
        if listening.is_none() && wanted.is_empty() {
            let _ = sender.send(Vec::new());
            return;
        }
        let shortcuts = listening.get_or_insert_with(|| {
            Shortcuts::new(move |keys| {
                let _ = presses.send(keys);
            })
        });
        let working = shortcuts.replace(wanted.iter().map(Keys::as_str));
        let _ = sender.send(
            working
                .iter()
                .filter_map(|keys| keys.parse().ok())
                .collect(),
        );
    });
    working.await.ok()
}

/// Windows and macOS only accept shortcuts from the main thread.
#[cfg(not(target_os = "linux"))]
fn with_shortcuts(app: &AppHandle, action: impl FnOnce(&mut Option<Shortcuts>) + Send + 'static) {
    use std::cell::RefCell;

    thread_local! {
        static LISTENING: RefCell<Option<Shortcuts>> = const { RefCell::new(None) };
    }
    // This only fails when the app closes.
    let _ = app.run_on_main_thread(move || LISTENING.with_borrow_mut(action));
}

/// On Linux any thread will do, and it must not be the main one: with many
/// shortcuts, the window would freeze for a moment.
#[cfg(target_os = "linux")]
fn with_shortcuts(_: &AppHandle, action: impl FnOnce(&mut Option<Shortcuts>) + Send + 'static) {
    use std::sync::{Mutex, PoisonError};

    static LISTENING: Mutex<Option<Shortcuts>> = Mutex::new(None);
    tokio::task::spawn_blocking(move || {
        action(&mut LISTENING.lock().unwrap_or_else(PoisonError::into_inner));
    });
}
