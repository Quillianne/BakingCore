//! What the interface can ask for.
//!
//! The interface never gives a path: folders are chosen by the user in a window
//! of the system, opened from here.

use std::{path::PathBuf, sync::Arc};

use bakingcore::model::SourceId;
use bakingcore_api::names::Name;
use bakingcore_host::Package;
use bakingcore_link::PeerId;
use serde::Deserialize;
use tauri::{AppHandle, State, Wry, ipc::Invoke};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::{sync::oneshot, task::JoinHandle};

use crate::{
    backend::Backend,
    game::{self, Installation},
    in_game::SceneId,
    pcs::{Allowed, NearbyPc, Reach},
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

/// The search for PCs in progress.
#[derive(Default)]
pub struct Search(std::sync::Mutex<Option<JoinHandle<()>>>);

impl Search {
    fn replace(&self, task: Option<JoinHandle<()>>) {
        let mut current = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(old) = std::mem::replace(&mut *current, task) {
            old.abort();
        }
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
        show_in_game,
        set_in_game_shortcut,
        edit_in_game,
        start_simulation,
        stop_simulation,
        set_active_game,
        name_this_pc,
        open_to_pcs,
        show_code,
        hide_code,
        link_pc,
        allow_pc,
        rename_pc,
        move_pc,
        forget_pc,
        search_pcs,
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
    // These have their own commands, which check them.
    let Settings {
        game_folder,
        in_game,
        ..
    } = backend.settings();
    backend.save_settings(Settings {
        game_folder,
        in_game,
        ..settings
    })
}

/// The interface knows the language, so it names the entries of the tray.
#[tauri::command]
async fn label_tray(
    app: AppHandle,
    backend: Shared<'_>,
    language: String,
    show: String,
    quit: String,
) -> Result<(), Problem> {
    backend.set_language(language);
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
async fn show_in_game(backend: Shared<'_>, scene: Option<SceneId>) -> Result<(), Problem> {
    backend.show_in_game(scene)
}

#[tauri::command]
async fn set_in_game_shortcut(backend: Shared<'_>, shortcut: String) -> Result<(), Problem> {
    backend.set_in_game_shortcut(shortcut)
}

#[tauri::command]
async fn edit_in_game(backend: Shared<'_>, on: bool) -> Result<(), Problem> {
    backend.edit_in_game(on);
    Ok(())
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

/// Chooses the game that the app shows and that plugins receive.
#[tauri::command]
async fn set_active_game(backend: Shared<'_>, source: SourceId) -> Result<(), Problem> {
    backend.core.set_active(source);
    Ok(())
}

#[tauri::command]
async fn name_this_pc(backend: Shared<'_>, name: String) -> Result<(), Problem> {
    backend.link(async |link| link.set_name(&name)).await
}

/// Lets other PCs reach this one, or closes the door.
#[tauri::command]
async fn open_to_pcs(backend: Shared<'_>, reach: Option<Reach>) -> Result<(), Problem> {
    let listening = reach.map(Into::into);
    backend.link(async |link| link.listen(listening)).await
}

#[tauri::command]
async fn show_code(backend: Shared<'_>, allowed: Allowed) -> Result<(), Problem> {
    backend
        .link(async |link| link.open_pairing(allowed.into()))
        .await?;
    Ok(())
}

#[tauri::command]
async fn hide_code(backend: Shared<'_>) -> Result<(), Problem> {
    backend
        .link(async |link| {
            link.close_pairing();
            Ok::<_, Problem>(())
        })
        .await
}

#[tauri::command]
async fn link_pc(
    backend: Shared<'_>,
    address: String,
    code: String,
    allowed: Allowed,
) -> Result<(), Problem> {
    backend
        .link(async |link| link.pair(&address, &code, allowed.into()).await)
        .await?;
    Ok(())
}

#[tauri::command]
async fn allow_pc(backend: Shared<'_>, pc: PeerId, allowed: Allowed) -> Result<(), Problem> {
    backend
        .link(async |link| link.set_permissions(&pc, allowed.into()))
        .await
}

#[tauri::command]
async fn rename_pc(backend: Shared<'_>, pc: PeerId, name: String) -> Result<(), Problem> {
    backend.link(async |link| link.rename(&pc, &name)).await
}

#[tauri::command]
async fn move_pc(backend: Shared<'_>, pc: PeerId, address: Option<String>) -> Result<(), Problem> {
    backend
        .link(async |link| link.set_address(&pc, address.as_deref()))
        .await
}

#[tauri::command]
async fn forget_pc(backend: Shared<'_>, pc: PeerId) -> Result<(), Problem> {
    backend.link(async |link| link.forget(&pc)).await
}

/// Looks for PCs on the same network, until told to stop.
#[tauri::command]
async fn search_pcs(
    app: AppHandle,
    backend: Shared<'_>,
    search: State<'_, Search>,
    active: bool,
) -> Result<(), Problem> {
    search.replace(None);
    if !active {
        return Ok(());
    }
    let mut discovery = backend
        .link(async |link| link.discover().map_err(other))
        .await?;
    search.replace(Some(tokio::spawn(async move {
        while let Some(found) = discovery.next().await {
            let nearby = found.into_iter().filter_map(NearbyPc::read).collect();
            window::send_nearby(&app, nearby);
        }
    })));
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
