//! What the interface can ask for.
//!
//! The interface never gives a path: folders are chosen by the user in a window
//! of the system, opened from here.

use std::{path::PathBuf, sync::Arc};

use bakingcore_api::names::Name;
use bakingcore_host::Package;
use serde::Deserialize;
use tauri::{AppHandle, State, Wry, ipc::Invoke};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

use crate::{
    backend::Backend,
    game::{self, Installation},
    problem::{Code, Problem},
    settings::Settings,
    view::{Overview, PluginDetails, Simulation},
    window,
};

const PROJECT: &str = "https://github.com/Quillianne/BakingCore";

type Shared<'a> = State<'a, Arc<Backend>>;

/// The plugin shown to the user before it is installed.
#[derive(Default)]
pub struct ChosenPlugin(std::sync::Mutex<Option<PathBuf>>);

impl ChosenPlugin {
    fn replace(&self, folder: Option<PathBuf>) -> Option<PathBuf> {
        let mut chosen = self.0.lock().unwrap_or_else(|error| error.into_inner());
        std::mem::replace(&mut chosen, folder)
    }
}

/// Pages of the project that the app can open in the browser.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectPage {
    Home,
    WritePlugins,
    Issues,
}

pub fn handler() -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        overview,
        start_again,
        save_settings,
        label_tray,
        copy_text,
        open_page,
        set_plugin_enabled,
        reload_plugin,
        uninstall_plugin,
        open_plugin_folder,
        choose_plugin,
        install_chosen_plugin,
        panel_url,
        scene_url,
        renew_scene_url,
        game_installations,
        choose_game_folder,
        enable_game_api,
        restore_game_file,
        start_simulation,
        stop_simulation,
    ]
}

#[tauri::command]
async fn overview(backend: Shared<'_>) -> Result<Overview, Problem> {
    Ok(backend.overview().await)
}

/// Tries again after a failed start.
#[tauri::command]
async fn start_again(backend: Shared<'_>) -> Result<Overview, Problem> {
    backend.start().await;
    Ok(backend.overview().await)
}

#[tauri::command]
async fn save_settings(
    app: AppHandle,
    backend: Shared<'_>,
    settings: Settings,
) -> Result<(), Problem> {
    window::set_theme(&app, settings.theme);
    // The folder of the game has its own command, which checks it.
    let game_folder = backend.settings().game_folder;
    backend.save_settings(Settings {
        game_folder,
        ..settings
    })
}

/// The interface knows the language, so it names the entries of the tray.
#[tauri::command]
async fn label_tray(app: AppHandle, show: String, quit: String) -> Result<(), Problem> {
    window::label_tray(&app, &show, &quit).map_err(other)
}

#[tauri::command]
async fn copy_text(app: AppHandle, text: String) -> Result<(), Problem> {
    app.clipboard().write_text(text).map_err(other)
}

#[tauri::command]
async fn open_page(app: AppHandle, page: ProjectPage) -> Result<(), Problem> {
    let url = match page {
        ProjectPage::Home => PROJECT.into(),
        ProjectPage::WritePlugins => format!("{PROJECT}/blob/main/docs/plugins.md"),
        ProjectPage::Issues => format!("{PROJECT}/issues"),
    };
    app.opener().open_url(url, None::<&str>).map_err(other)
}

#[tauri::command]
async fn set_plugin_enabled(
    backend: Shared<'_>,
    plugin: Name,
    enabled: bool,
) -> Result<(), Problem> {
    backend
        .host(async |host| host.set_enabled(&plugin, enabled).await)
        .await
}

#[tauri::command]
async fn reload_plugin(backend: Shared<'_>, plugin: Name) -> Result<(), Problem> {
    backend.host(async |host| host.reload(&plugin).await).await
}

#[tauri::command]
async fn uninstall_plugin(backend: Shared<'_>, plugin: Name) -> Result<(), Problem> {
    backend
        .host(async |host| host.uninstall(&plugin).await)
        .await
}

#[tauri::command]
async fn open_plugin_folder(
    app: AppHandle,
    backend: Shared<'_>,
    plugin: Name,
) -> Result<(), Problem> {
    let folder = backend
        .plugin_folder(&plugin)
        .await
        .ok_or_else(|| Problem::new(Code::Other, "there is no such plugin"))?;
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(other)
}

/// Lets the user pick a plugin and describes it. Nothing is installed yet.
#[tauri::command]
async fn choose_plugin(
    app: AppHandle,
    chosen: State<'_, ChosenPlugin>,
    title: String,
) -> Result<Option<PluginDetails>, Problem> {
    let Some(folder) = pick_folder(&app, title).await else {
        return Ok(None);
    };
    let details = PluginDetails::from(&Package::load(&folder)?);
    chosen.replace(Some(folder));
    Ok(Some(details))
}

/// Installs the plugin that was just described. `plugin` is the one that the
/// user agreed to.
#[tauri::command]
async fn install_chosen_plugin(
    backend: Shared<'_>,
    chosen: State<'_, ChosenPlugin>,
    plugin: Name,
) -> Result<(), Problem> {
    let folder = chosen
        .replace(None)
        .ok_or_else(|| Problem::new(Code::Other, "no plugin was chosen"))?;
    if Package::load(&folder)?.manifest.id != plugin {
        return Err(Problem::new(Code::Other, "the folder has changed"));
    }
    backend
        .host(async |host| host.install(&folder).await)
        .await?;
    Ok(())
}

#[tauri::command]
async fn panel_url(backend: Shared<'_>, plugin: Name, page: String) -> Result<String, Problem> {
    backend
        .host(async |host| host.panel_url(&plugin, &page))
        .await
}

#[tauri::command]
async fn scene_url(
    backend: Shared<'_>,
    plugin: Name,
    page: String,
    variant: Option<String>,
) -> Result<String, Problem> {
    backend
        .host(async |host| host.scene_url(&plugin, &page, variant.as_deref()))
        .await
}

#[tauri::command]
async fn renew_scene_url(
    backend: Shared<'_>,
    plugin: Name,
    page: String,
    variant: Option<String>,
) -> Result<String, Problem> {
    backend
        .host(async |host| host.renew_scene_url(&plugin, &page, variant.as_deref()))
        .await
}

#[tauri::command]
async fn game_installations(backend: Shared<'_>) -> Result<Vec<Installation>, Problem> {
    Ok(backend.installations())
}

#[tauri::command]
async fn choose_game_folder(
    app: AppHandle,
    backend: Shared<'_>,
    title: String,
) -> Result<Vec<Installation>, Problem> {
    if let Some(folder) = pick_folder(&app, title).await {
        backend.set_game_folder(folder)?;
    }
    Ok(backend.installations())
}

#[tauri::command]
async fn enable_game_api(
    backend: Shared<'_>,
    folder: PathBuf,
) -> Result<Vec<Installation>, Problem> {
    backend.change_game(&folder, game::enable).await?;
    Ok(backend.installations())
}

#[tauri::command]
async fn restore_game_file(
    backend: Shared<'_>,
    folder: PathBuf,
) -> Result<Vec<Installation>, Problem> {
    backend.change_game(&folder, game::restore).await?;
    Ok(backend.installations())
}

#[tauri::command]
async fn start_simulation(backend: Shared<'_>, simulation: Simulation) -> Result<(), Problem> {
    backend.start_simulation(simulation).await
}

#[tauri::command]
async fn stop_simulation(backend: Shared<'_>) -> Result<(), Problem> {
    backend.stop_simulation().await;
    Ok(())
}

async fn pick_folder(app: &AppHandle, title: String) -> Option<PathBuf> {
    let (sender, chosen) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_folder(move |folder| {
            let _ = sender.send(folder);
        });
    chosen.await.ok()??.into_path().ok()
}

fn other(error: impl ToString) -> Problem {
    Problem::new(Code::Other, error)
}
