//! The window, the tray icon, and what is sent to them.

use std::{sync::Arc, time::Duration};

use bakingcore::{
    SubscribeOptions, Update,
    model::{EventKind, GameEvent},
};
use tauri::{
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::NewWindowResponse,
};
use tauri_plugin_opener::OpenerExt;

use crate::{backend::Backend, view::News};

const MAIN: &str = "main";
const TRAY: &str = "main";
const NEWS: &str = "news";
/// Enough for a clock and a boost gauge to look alive.
const STATE_INTERVAL: Duration = Duration::from_millis(100);

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    let opener = app.clone();
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("BakingCore")
        .inner_size(1120.0, 740.0)
        .min_inner_size(760.0, 520.0)
        // Links of plugins open in the browser, never in a window of the app.
        .on_new_window(move |url, _| {
            if matches!(url.scheme(), "http" | "https") {
                let _ = opener.opener().open_url(url, None::<&str>);
            }
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        // States are not sent while the window is hidden.
        let _ = app.emit_to(MAIN, NEWS, News::Game(app.state::<Arc<Backend>>().game()));
    }
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.hide();
    }
}

pub fn add_tray(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("BakingCore")
        .menu(&tray_menu(app, "Open BakingCore", "Quit")?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn label_tray(app: &AppHandle, show: &str, quit: &str) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY) {
        tray.set_menu(Some(tray_menu(app, show, quit)?))?;
    }
    Ok(())
}

fn tray_menu(app: &AppHandle, show: &str, quit: &str) -> tauri::Result<Menu<tauri::Wry>> {
    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "show", show, true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", quit, true, None::<&str>)?,
        ],
    )
}

/// Tells the interface what changes, until the app closes.
pub async fn forward(app: AppHandle, backend: Arc<Backend>) {
    let mut updates = backend.follow_updates(SubscribeOptions {
        state_interval: STATE_INTERVAL,
        ..SubscribeOptions::default()
    });
    let mut plugins = backend.plugin_changes.subscribe();
    let mut journal = backend.journal.changes();
    let mut last_entry = 0;
    let hidden = || {
        app.get_webview_window(MAIN)
            .is_none_or(|window| !window.is_visible().unwrap_or(true))
    };
    loop {
        let news = tokio::select! {
            update = updates.next() => match update {
                Some(Update::State { .. }) if hidden() => continue,
                Some(Update::State { state, .. }) => News::Game((*state).clone()),
                Some(Update::Event { event, .. }) if is_shown(&event) => {
                    News::Event((*event).clone())
                }
                Some(_) => continue,
                None => return,
            },
            Ok(()) = plugins.changed() => News::Plugins(backend.plugins().await),
            Ok(()) = journal.changed() => {
                journal.borrow_and_update();
                let entries = backend.journal.after(last_entry);
                match entries.last() {
                    Some(entry) => last_entry = entry.number,
                    None => continue,
                }
                News::Journal(entries)
            }
        };
        let _ = app.emit_to(MAIN, NEWS, news);
    }
}

/// The others come too often, or say nothing to a player.
fn is_shown(event: &GameEvent) -> bool {
    !event.in_replay
        && matches!(
            event.kind,
            EventKind::MatchStarted
                | EventKind::MatchEnded { .. }
                | EventKind::GoalScored(_)
                | EventKind::CrossbarHit { .. }
                | EventKind::StatEarned { .. }
                | EventKind::PlayerJoined { .. }
                | EventKind::PlayerLeft { .. }
        )
}
