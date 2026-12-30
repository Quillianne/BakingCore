//! The window, the tray icon, and what is sent to them.

use std::{sync::Arc, time::Duration};

use bakingcore::{
    Sources, SubscribeOptions, Update,
    model::{EventKind, GameEvent},
};
use tauri::{
    AppHandle, Emitter, Manager, Theme as SystemTheme, WebviewUrl, WebviewWindowBuilder,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::{DownloadEvent, NewWindowResponse},
};

use crate::{
    backend::Backend,
    open,
    pcs::NearbyPc,
    settings::Theme,
    view::{EventView, GameView, News},
};

const MAIN: &str = "main";
const TRAY: &str = "main";
const NEWS: &str = "news";
/// Enough for a clock and a boost gauge to look alive.
const STATE_INTERVAL: Duration = Duration::from_millis(100);

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    let opener = app.clone();
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::default())
        .title("BakingCore")
        .inner_size(1280.0, 800.0)
        .theme(system_theme(app.state::<Arc<Backend>>().settings().theme))
        .min_inner_size(760.0, 520.0)
        // Links of plugins open in the browser, never in a window of the app.
        .on_new_window(move |url, _| {
            if matches!(url.scheme(), "http" | "https") {
                let app = opener.clone();
                // The system can take a while, and the web view waits here.
                std::thread::spawn(move || {
                    if let Err(error) = open::url(url.as_str()) {
                        tracing::warn!(%error, "the browser cannot be opened");
                        let _ = app.emit_to(MAIN, NEWS, News::LinkFailed);
                    }
                });
            }
            NewWindowResponse::Deny
        })
        // Without this, some systems ignore the files that plugins give.
        .on_download(|webview, event| {
            if let DownloadEvent::Finished { success, .. } = event {
                let _ = webview.emit_to(MAIN, NEWS, News::Downloaded(success));
            }
            true
        })
        .build()?;
    Ok(())
}

/// Tells the interface about PCs found on the network.
pub fn send_nearby(app: &AppHandle, nearby: Vec<NearbyPc>) {
    let _ = app.emit_to(MAIN, NEWS, News::Nearby(nearby));
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        // States are not sent while the window is hidden.
        for game in app.state::<Arc<Backend>>().games() {
            let _ = app.emit_to(MAIN, NEWS, News::Game(game));
        }
    }
}

/// Changes the frame of the window, and what `prefers-color-scheme` says to the
/// pages, those of plugins included.
pub fn set_theme(app: &AppHandle, theme: Theme) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.set_theme(system_theme(theme));
    }
}

fn system_theme(theme: Theme) -> Option<SystemTheme> {
    match theme {
        Theme::System => None,
        Theme::Dark => Some(SystemTheme::Dark),
        Theme::Light => Some(SystemTheme::Light),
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
        sources: Sources::All,
        state_interval: STATE_INTERVAL,
        ..SubscribeOptions::default()
    });
    let mut plugins = backend.plugin_changes.subscribe();
    let mut catalog = backend.plugin_changes.subscribe();
    let mut accounts = backend.plugin_changes.subscribe();
    let mut pcs = backend.pc_changes.subscribe();
    let mut sources = backend.core.watch_sources();
    let mut update = backend.update.subscribe();
    let mut installations = backend.installations.subscribe();
    let mut in_game = backend.in_game.subscribe();
    let mut choices = backend.in_game_choices.subscribe();
    let mut panels = backend.wanted_panels.subscribe();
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
                Some(Update::State { source, state }) => News::Game(GameView {
                    source: source.0,
                    state: (*state).clone(),
                }),
                Some(Update::Event { source, event }) if is_shown(&event) => {
                    News::Event(EventView {
                        source: source.0,
                        event: (*event).clone(),
                    })
                }
                Some(_) => continue,
                None => return,
            },
            Ok(()) = plugins.changed() => News::Plugins(backend.plugins().await),
            Ok(()) = catalog.changed() => News::Catalog(backend.catalog().await),
            Ok(()) = accounts.changed() => News::Accounts(backend.accounts().await),
            Ok(()) = pcs.changed() => News::Pcs(backend.pcs().await),
            Ok(()) = sources.changed() => {
                News::Sources(sources.borrow_and_update().clone())
            }
            Ok(()) = update.changed() => {
                News::Update(update.borrow_and_update().clone())
            }
            Ok(()) = installations.changed() => {
                News::Installations(installations.borrow_and_update().clone())
            }
            Ok(()) = in_game.changed() => {
                News::InGame(in_game.borrow_and_update().clone())
            }
            Ok(()) = choices.changed() => News::InGameSettings(backend.settings().in_game),
            Ok(panel) = panels.recv() => match backend.place_panel(panel) {
                // Nothing moves behind the back of the user.
                Some(panel) if !hidden() => News::OpenPanel(panel),
                _ => continue,
            },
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
    // The event of the goal already says these.
    let repeats = matches!(
        &event.kind,
        EventKind::StatEarned { stat, .. } if matches!(stat.as_str(), "Goal" | "Assist")
    );
    !event.in_replay
        && !repeats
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
