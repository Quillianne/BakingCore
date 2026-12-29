//! The BakingCore app: a window and a tray icon around the core and the host.
//!
//! What the app does is in [`backend`], which does not depend on Tauri. The
//! rest shows it to the user.

// Otherwise Windows opens a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;
mod commands;
mod game;
mod in_game;
mod journal;
mod open;
mod pcs;
mod problem;
mod settings;
mod shortcuts;
#[cfg(test)]
mod types;
mod update;
mod view;
mod window;

use std::{path::PathBuf, sync::Arc};

use tauri::{Manager, RunEvent, WindowEvent, path::PathResolver};

use crate::{backend::Backend, journal::Journal};

fn main() {
    let context = in_game::run_if_asked(tauri::generate_context!());
    let journal = Journal::start();
    let app = tauri::Builder::default()
        // First, so that a second launch does nothing but show the window.
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if arguments.iter().any(|one| one == in_game::EDIT_ARGUMENT) {
                let backend = app.state::<Arc<Backend>>();
                let editing = backend.in_game.borrow().editing;
                backend.edit_in_game(!editing);
            } else if arguments.iter().any(|one| one == in_game::MENU_ARGUMENT) {
                let backend = app.state::<Arc<Backend>>();
                let open = backend.in_game.borrow().menu;
                backend.open_in_game_menu(!open);
            } else {
                window::show(app);
            }
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(commands::handler())
        .setup(move |app| {
            let data_folder = app.path().app_local_data_dir()?;
            let in_game_folder = data_folder.join("in-game");
            let backend = Arc::new(Backend::new(data_folder, node(app.path()), journal));
            app.manage(Arc::clone(&backend));
            app.manage(commands::Shown::default());
            app.manage(commands::Search::default());
            app.manage(update::Updates::default());
            tauri::async_runtime::block_on(backend.start());
            window::open(app.handle())?;
            window::add_tray(app.handle())?;
            tauri::async_runtime::spawn(in_game::run(
                Arc::clone(&backend),
                std::env::current_exe()?,
                in_game_folder,
            ));
            tauri::async_runtime::spawn(shortcuts::run(app.handle().clone(), Arc::clone(&backend)));
            tauri::async_runtime::spawn(window::forward(
                app.handle().clone(),
                Arc::clone(&backend),
            ));
            tauri::async_runtime::spawn(game::watch(Arc::clone(&backend)));
            tauri::async_runtime::spawn(update::watch(app.handle().clone()));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Arc<Backend>>().settings().keep_running
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("BakingCore cannot start: {error}");
            std::process::exit(1);
        }
    };

    app.run(|app, event| match event {
        // Plugins get a moment to save their work.
        RunEvent::Exit => {
            window::hide(app);
            let backend = Arc::clone(&app.state::<Arc<Backend>>());
            tauri::async_runtime::block_on(backend.stop());
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show(app),
        _ => {}
    });
}

/// The Node.js that the installer put next to the app. There is none while
/// developing.
fn node(paths: &PathResolver<tauri::Wry>) -> Option<PathBuf> {
    let program = if cfg!(windows) { "node.exe" } else { "node" };
    let path = paths.resource_dir().ok()?.join("node").join(program);
    path.is_file().then_some(path)
}
