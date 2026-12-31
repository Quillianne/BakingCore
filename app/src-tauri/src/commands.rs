//! What the interface can ask for.
//!
//! The interface never gives a path: folders are chosen by the user in a window
//! of the system, opened from here.

use std::{path::PathBuf, sync::Arc};

use bakingcore::model::SourceId;
use bakingcore_api::names::Name;
use bakingcore_host::{
    Package, PackageFile, Plan, ShortcutId,
    presentation::{Readme, web_address},
};
use bakingcore_link::PeerId;
use serde::Deserialize;
use tauri::{AppHandle, State, Wry, ipc::Invoke};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::{sync::oneshot, task::JoinHandle};

use crate::{
    backend::Backend,
    game::{self, Installation},
    in_game::SceneId,
    open,
    pcs::{Allowed, NearbyPc, Reach},
    problem::{Code, Problem},
    settings::Settings,
    update::{self, UpdateView},
    view::{ChosenView, LinkView, Overview, PlanView, PluginDetails, Simulation},
    window,
};

const PROJECT: &str = "https://github.com/Quillianne/BakingCore";

type Shared<'a> = State<'a, Arc<Backend>>;

/// What the user was shown and may agree to install.
#[derive(Default)]
pub struct Shown(std::sync::Mutex<Option<Installable>>);

enum Installable {
    /// A plugin that is being written.
    Folder(PathBuf),
    File(Box<PackageFile>),
    /// From the catalogue.
    Plan(Plan),
}

impl Shown {
    fn replace(&self, installable: Option<Installable>) -> Option<Installable> {
        let mut shown = self.0.lock().unwrap_or_else(|error| error.into_inner());
        std::mem::replace(&mut shown, installable)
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
    Releases,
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
        choose_plugin_folder,
        choose_plugin_file,
        plan_plugin,
        install_plugin,
        refresh_catalog,
        plugin_readme,
        plugin_cover,
        open_link,
        answer_account,
        decide_account,
        open_source,
        panel_url,
        scene_url,
        renew_scene_url,
        remove_scene,
        add_link,
        change_link,
        remove_link,
        link_url,
        renew_link_url,
        game_installations,
        choose_game_folder,
        enable_game_api,
        restore_game_file,
        show_in_game,
        follow_in_game,
        set_in_game_shortcut,
        set_plugin_shortcut,
        edit_in_game,
        open_in_game_menu,
        start_simulation,
        stop_simulation,
        set_active_game,
        name_this_pc,
        accept_pc,
        reach_from,
        pause_pcs,
        hide_code,
        link_pc,
        allow_pc,
        allow_plugin,
        rename_pc,
        move_pc,
        forget_pc,
        search_pcs,
        check_update,
        install_update,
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
        main_game,
        ..
    } = backend.settings();
    backend.save_settings(Settings {
        game_folder,
        in_game,
        main_game,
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
async fn open_page(page: ProjectPage) -> Result<(), Problem> {
    let url = match page {
        ProjectPage::Home => PROJECT.into(),
        ProjectPage::WritePlugins => format!("{PROJECT}/blob/main/docs/plugins.md"),
        ProjectPage::Issues => format!("{PROJECT}/issues"),
        ProjectPage::Releases => format!("{PROJECT}/releases/latest"),
    };
    open::url(&url).map_err(other)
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
async fn open_plugin_folder(backend: Shared<'_>, plugin: Name) -> Result<(), Problem> {
    let folder = backend
        .plugin_folder(&plugin)
        .await
        .ok_or_else(|| Problem::new(Code::Other, "there is no such plugin"))?;
    open::folder(&folder.to_string_lossy()).map_err(other)
}

/// Lets the user pick a plugin and describes it. Nothing is installed yet.
#[tauri::command]
async fn choose_plugin_folder(
    app: AppHandle,
    shown: State<'_, Shown>,
    title: String,
) -> Result<Option<ChosenView>, Problem> {
    let Some(folder) = pick_folder(&app, title).await else {
        return Ok(None);
    };
    let details = PluginDetails::from(&Package::load(&folder)?.manifest);
    shown.replace(Some(Installable::Folder(folder)));
    Ok(Some(ChosenView {
        details,
        reviewed: false,
    }))
}

/// Same as above, for a plugin in a single file.
#[tauri::command]
async fn choose_plugin_file(
    app: AppHandle,
    backend: Shared<'_>,
    shown: State<'_, Shown>,
    title: String,
) -> Result<Option<ChosenView>, Problem> {
    let dialog = app.dialog().file().set_title(title);
    let dialog = dialog.add_filter("BakingCore", &["baking"]);
    let Some(path) = pick(|send| dialog.pick_file(send)).await else {
        return Ok(None);
    };
    // Kept as it was read, so that what is shown is what gets installed.
    let file = PackageFile::open(&path)?;
    let chosen = ChosenView {
        details: PluginDetails::from(file.manifest()),
        reviewed: backend
            .host(async |host| Ok(host.is_reviewed(&file)))
            .await?,
    };
    shown.replace(Some(Installable::File(Box::new(file))));
    Ok(Some(chosen))
}

/// Tells what installing or updating a plugin of the catalogue takes. Nothing is
/// installed yet.
#[tauri::command]
async fn plan_plugin(
    backend: Shared<'_>,
    shown: State<'_, Shown>,
    plugin: Name,
) -> Result<PlanView, Problem> {
    let plan = backend.host(async |host| host.plan(&plugin)).await?;
    let view = PlanView::from(&plan);
    shown.replace(Some(Installable::Plan(plan)));
    Ok(view)
}

/// Installs what was just described. `plugin` is the one that the user agreed
/// to.
#[tauri::command]
async fn install_plugin(
    backend: Shared<'_>,
    shown: State<'_, Shown>,
    plugin: Name,
) -> Result<(), Problem> {
    let changed = || Problem::new(Code::PlanChanged, "this is not the plugin that was shown");
    match shown.replace(None).ok_or_else(changed)? {
        Installable::Folder(folder) => {
            if Package::load(&folder)?.manifest.id != plugin {
                return Err(changed());
            }
            backend
                .host(async |host| host.install(&folder).await)
                .await?;
        }
        Installable::File(file) => {
            if file.manifest().id != plugin {
                return Err(changed());
            }
            backend
                .host(async |host| host.install_package(&file).await)
                .await?;
        }
        Installable::Plan(plan) => {
            if plan.plugin != plugin {
                return Err(changed());
            }
            backend.install_plan(&plan).await?;
        }
    }
    Ok(())
}

#[tauri::command]
async fn refresh_catalog(backend: Shared<'_>) -> Result<bool, Problem> {
    backend.refresh_catalog().await
}

/// Answers a plugin that asked whether an account is the user's.
#[tauri::command]
async fn answer_account(backend: Shared<'_>, plugin: Name, yes: bool) -> Result<(), Problem> {
    backend
        .host(async |host| host.answer_account(&plugin, yes))
        .await
}

/// Says that a known account is of someone else, or is the user's after all.
#[tauri::command]
async fn decide_account(backend: Shared<'_>, id: String, mine: bool) -> Result<(), Problem> {
    backend
        .host(async |host| host.decide_account(&id, mine))
        .await
}

/// What the author wrote about a plugin of the catalogue.
#[tauri::command]
async fn plugin_readme(backend: Shared<'_>, plugin: Name) -> Result<Option<Readme>, Problem> {
    backend.readme(&plugin).await
}

/// The picture of a plugin of the catalogue.
#[tauri::command]
async fn plugin_cover(backend: Shared<'_>, plugin: Name) -> Result<Option<String>, Problem> {
    backend.cover(&plugin).await
}

/// Opens a link of a README, once the user saw where it goes.
#[tauri::command]
async fn open_link(address: String) -> Result<(), Problem> {
    let address = web_address(&address)
        .ok_or_else(|| Problem::new(Code::Other, "this is not an address of the web"))?;
    open::url(&address).map_err(other)
}

/// Opens the source code of a plugin of the catalogue in the browser.
#[tauri::command]
async fn open_source(backend: Shared<'_>, plugin: Name) -> Result<(), Problem> {
    let offers = backend.catalog().await.offers.unwrap_or_default();
    let offer = offers
        .into_iter()
        .find(|offer| offer.details.id == plugin.as_str())
        .filter(|offer| offer.repository.starts_with("https://"))
        .ok_or_else(|| Problem::new(Code::Other, "its source code has no address"))?;
    open::url(&offer.repository).map_err(other)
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

/// Has a plugin delete what the user made of one of its scenes.
#[tauri::command]
async fn remove_scene(
    backend: Shared<'_>,
    plugin: Name,
    page: String,
    variant: String,
) -> Result<(), Problem> {
    backend
        .host(async |host| host.remove_variant(&plugin, &page, &variant).await)
        .await
}

/// Gives a scene one more link, which can follow another game.
#[tauri::command]
async fn add_link(backend: Shared<'_>, scene: SceneId, link: LinkView) -> Result<(), Problem> {
    backend
        .host(async |host| host.add_link(&scene.plugin.clone(), link.of(scene)))
        .await
}

/// Without an `id`, this is the main link of the scene.
#[tauri::command]
async fn change_link(backend: Shared<'_>, scene: SceneId, link: LinkView) -> Result<(), Problem> {
    backend
        .host(async |host| host.change_link(&scene.plugin.clone(), link.of(scene)))
        .await
}

#[tauri::command]
async fn remove_link(backend: Shared<'_>, plugin: Name, id: i64) -> Result<(), Problem> {
    backend
        .host(async |host| host.remove_link(&plugin, id))
        .await
}

#[tauri::command]
async fn link_url(backend: Shared<'_>, plugin: Name, id: i64) -> Result<String, Problem> {
    backend.host(async |host| host.link_url(&plugin, id)).await
}

#[tauri::command]
async fn renew_link_url(backend: Shared<'_>, plugin: Name, id: i64) -> Result<String, Problem> {
    backend
        .host(async |host| host.renew_link_url(&plugin, id))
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

/// Chooses the game that the scene above the game shows. The main one if absent.
#[tauri::command]
async fn follow_in_game(backend: Shared<'_>, source: Option<String>) -> Result<(), Problem> {
    backend.follow_in_game(source)
}

#[tauri::command]
async fn set_in_game_shortcut(backend: Shared<'_>, shortcut: String) -> Result<(), Problem> {
    backend.set_in_game_shortcut(shortcut)
}

/// `keys` is absent to turn the shortcut off.
#[tauri::command]
async fn set_plugin_shortcut(
    backend: Shared<'_>,
    plugin: Name,
    shortcut: String,
    keys: Option<String>,
) -> Result<(), Problem> {
    let id = ShortcutId { plugin, shortcut };
    backend.set_plugin_shortcut(id, keys).await
}

#[tauri::command]
async fn edit_in_game(backend: Shared<'_>, on: bool) -> Result<(), Problem> {
    backend.edit_in_game(on);
    Ok(())
}

#[tauri::command]
async fn open_in_game_menu(backend: Shared<'_>, on: bool) -> Result<(), Problem> {
    backend.open_in_game_menu(on);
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

/// Chooses the main game: the one that plugins and links follow by default.
#[tauri::command]
async fn set_active_game(backend: Shared<'_>, source: SourceId) -> Result<(), Problem> {
    backend.choose_game(source)
}

#[tauri::command]
async fn name_this_pc(backend: Shared<'_>, name: String) -> Result<(), Problem> {
    backend.link(async |link| link.set_name(&name)).await
}

/// Shows a code for a new PC, which can come from there. Those already linked
/// notice nothing.
#[tauri::command]
async fn accept_pc(backend: Shared<'_>, reach: Reach, allowed: Allowed) -> Result<(), Problem> {
    backend
        .link(async |link| link.accept_new(reach.into(), allowed.into()))
        .await?;
    Ok(())
}

/// Changes from where the linked PCs can come.
#[tauri::command]
async fn reach_from(backend: Shared<'_>, reach: Reach) -> Result<(), Problem> {
    backend
        .link(async |link| link.move_listening(reach.into()))
        .await
}

/// Stops every connection with other PCs, which stay linked, or starts again.
#[tauri::command]
async fn pause_pcs(backend: Shared<'_>, paused: bool) -> Result<(), Problem> {
    backend.link(async |link| link.set_paused(paused)).await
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

/// Lets a PC use a plugin of this one, or no longer. Answers its proposal too.
#[tauri::command]
async fn allow_plugin(
    backend: Shared<'_>,
    pc: PeerId,
    plugin: Name,
    allowed: bool,
) -> Result<(), Problem> {
    backend
        .link(async |link| link.allow_plugin(&pc, &plugin, allowed))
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

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<UpdateView, Problem> {
    update::check(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), Problem> {
    update::install(&app).await
}

async fn pick_folder(app: &AppHandle, title: String) -> Option<PathBuf> {
    let dialog = app.dialog().file().set_title(title);
    pick(|send| dialog.pick_folder(send)).await
}

/// Waits for the choice made in a window of the system.
async fn pick(open: impl FnOnce(Box<dyn FnOnce(Option<FilePath>) + Send>)) -> Option<PathBuf> {
    let (sender, chosen) = oneshot::channel();
    open(Box::new(move |path| {
        let _ = sender.send(path);
    }));
    chosen.await.ok()??.into_path().ok()
}

fn other(error: impl ToString) -> Problem {
    Problem::new(Code::Other, error)
}
