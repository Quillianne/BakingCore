//! What the app does, whatever the interface looks like.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use bakingcore::{
    Core, GameAddress, SubscribeOptions, Subscription,
    model::{Connection, SourceId},
};
use bakingcore_api::{keys::Keys, manifest::PageKind, names::Name};
use bakingcore_host::{
    CatalogSource, Host, HostError, HostOptions, Plan, ShortcutId, Status, presentation::Readme,
};
use bakingcore_link::Link;
use bakingcore_overlay::{Order, Scene};
use bakingcore_simulator::{BUILT_IN, Options, Program, Scenario, Simulator};
use tokio::sync::{RwLock, broadcast, watch};

use crate::{
    game::{self, Installation},
    in_game::{InGame, MenuPanel, MenuScene, MenuView, Place, SceneId, WantedPanel},
    journal::Journal,
    pcs::{self, Pcs},
    problem::{Code, Problem},
    settings::Settings,
    update::UpdateView,
    view::{AccountsView, CatalogView, GameView, Overview, PanelId, PluginView, Simulation},
};

pub struct Backend {
    pub core: Core,
    pub journal: Journal,
    /// Counts what may change the list of plugins or the catalogue.
    pub plugin_changes: watch::Sender<u64>,
    /// Counts what may change the list of PCs.
    pub pc_changes: watch::Sender<u64>,
    /// What is known of the next version of the app.
    pub update: watch::Sender<UpdateView>,
    /// The installations of the game, as last read by [`Self::check_game`].
    pub installations: watch::Sender<Vec<Installation>>,
    /// How the in-game window is doing. Written by [`crate::in_game::run`].
    pub in_game: watch::Sender<InGame>,
    /// Counts what the user chose that may change this window.
    pub in_game_choices: watch::Sender<u64>,
    /// The shortcut chosen for this window, which no plugin can have.
    pub in_game_shortcut: watch::Sender<String>,
    /// The same, once no plugin holds it any more. The window asks for its keys
    /// only once, when it starts, so it waits for this.
    pub free_shortcut: watch::Sender<String>,
    /// What the user asks this window from elsewhere.
    pub in_game_orders: broadcast::Sender<Order>,
    /// The panels that plugins want to show, for [`Self::place_panel`].
    pub wanted_panels: broadcast::Sender<PanelId>,
    /// The last one for the menu above the game, and how many there were.
    menu_panel: watch::Sender<(Option<PanelId>, u32)>,
    /// Turns true when the app closes, so that nobody waits for a download.
    closing: watch::Sender<bool>,
    options: HostOptions,
    /// The language of the interface, which knows the one of the system.
    language: Mutex<String>,
    /// Written only to start and stop.
    host: RwLock<Result<Host, Problem>>,
    link: RwLock<Result<Link, Problem>>,
    settings: Mutex<Settings>,
    /// Where the game of this PC is looked for.
    address: Mutex<Option<GameAddress>>,
    /// Held while the followed game changes, so that two changes never mix.
    simulator: tokio::sync::Mutex<Option<(Simulator, Simulation)>>,
}

impl Backend {
    /// `node` is the program that comes with the app. Without it, plugins use the
    /// Node.js installed on the computer.
    pub fn new(data_folder: PathBuf, node: Option<PathBuf>, journal: Journal) -> Self {
        let mut options = HostOptions::new(data_folder);
        if let Some(node) = node {
            options.node = node;
        }
        if let Some(catalog) = test_catalog() {
            options.catalog = Some(catalog);
        }
        Self::with(options, journal)
    }

    fn with(options: HostOptions, journal: Journal) -> Self {
        let settings = Settings::read(&settings_file(&options));
        Self {
            core: Core::new(),
            journal,
            plugin_changes: watch::Sender::default(),
            pc_changes: watch::Sender::default(),
            update: watch::Sender::default(),
            installations: watch::Sender::default(),
            in_game: watch::Sender::new(Place::Off.into()),
            in_game_choices: watch::Sender::default(),
            in_game_shortcut: watch::Sender::new(settings.in_game.shortcut.clone()),
            free_shortcut: watch::Sender::new(settings.in_game.shortcut.clone()),
            in_game_orders: broadcast::Sender::new(8),
            wanted_panels: broadcast::Sender::new(8),
            menu_panel: watch::Sender::default(),
            closing: watch::Sender::default(),
            options,
            language: Mutex::new("en".into()),
            host: RwLock::new(Err(starting())),
            link: RwLock::new(Err(starting())),
            settings: Mutex::new(settings),
            address: Mutex::default(),
            simulator: tokio::sync::Mutex::default(),
        }
    }

    /// Follows the game, starts the plugins and connects to other PCs. Can be
    /// tried again when it failed.
    pub async fn start(&self) {
        self.closing.send_replace(false);
        if let Some(main) = self.settings().main_game {
            self.core.choose(SourceId(main));
        }
        if self.core.state(&SourceId::local()).is_none() {
            self.follow(game::address(self.settings().game_folder.as_deref()));
        }
        // First, so that plugins start with the main game, even of another PC.
        let mut link = self.link.write().await;
        if link.is_err() {
            *link =
                Link::start(self.core.clone(), &self.options.data_folder).map_err(Problem::from);
            match &*link {
                Ok(link) => forward(link.changes(), &self.pc_changes),
                Err(problem) => {
                    tracing::error!(detail = problem.detail, "other PCs cannot be linked");
                }
            }
        }
        let mut host = self.host.write().await;
        if host.is_err() {
            *host = Host::start(self.core.clone(), self.options.clone())
                .await
                .map_err(Problem::from);
            match &*host {
                Ok(host) => {
                    forward(host.changes(), &self.plugin_changes);
                    // Plugins can suggest PCs.
                    forward(host.changes(), &self.pc_changes);
                    let mut openings = host.openings();
                    let wanted = self.wanted_panels.clone();
                    tokio::spawn(async move {
                        while let Ok((plugin, page)) = openings.recv().await {
                            let _ = wanted.send(PanelId { plugin, page });
                        }
                    });
                }
                Err(problem) => tracing::error!(detail = problem.detail, "plugins cannot start"),
            }
        }
    }

    pub async fn stop(&self) {
        self.closing.send_replace(true);
        let host = std::mem::replace(&mut *self.host.write().await, Err(closing()));
        if let Ok(host) = host {
            host.stop().await;
        }
        let link = std::mem::replace(&mut *self.link.write().await, Err(closing()));
        if let Ok(link) = link {
            link.stop().await;
        }
    }

    pub async fn overview(&self) -> Overview {
        Overview {
            version: env!("CARGO_PKG_VERSION").into(),
            system: std::env::consts::OS.into(),
            problem: self.host.read().await.as_ref().err().cloned(),
            settings: self.settings(),
            games: self.games(),
            sources: self.core.sources(),
            pcs: self.pcs().await,
            in_game: self.in_game(),
            simulation: self.simulation().await,
            scenarios: BUILT_IN.map(String::from).into(),
            plugins: self.plugins().await,
            catalog: self.catalog().await,
            accounts: self.accounts().await,
            journal: self.journal.after(0),
            update: self.update.borrow().clone(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.lock_settings().clone()
    }

    fn lock_settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn save_settings(&self, settings: Settings) -> Result<(), Problem> {
        settings.write(&settings_file(&self.options))?;
        *self.lock_settings() = settings;
        Ok(())
    }

    /// Shows a panel in the menu above the game if it is open. If not, gives it
    /// back for the main window.
    pub fn place_panel(&self, panel: PanelId) -> Option<PanelId> {
        if !self.in_game.borrow().menu {
            return Some(panel);
        }
        self.menu_panel.send_modify(|(wanted, number)| {
            *wanted = Some(panel);
            *number += 1;
        });
        self.in_game_choice();
        None
    }

    /// Runs an action on the host, provided it started.
    pub async fn host<T>(
        &self,
        action: impl AsyncFnOnce(&Host) -> Result<T, HostError>,
    ) -> Result<T, Problem> {
        match &*self.host.read().await {
            Ok(host) => Ok(action(host).await?),
            Err(problem) => Err(problem.clone()),
        }
    }

    pub async fn plugins(&self) -> Vec<PluginView> {
        match &*self.host.read().await {
            Ok(host) => host.plugins().into_iter().map(PluginView::from).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub async fn catalog(&self) -> CatalogView {
        match &*self.host.read().await {
            Ok(host) => host.into(),
            Err(_) => CatalogView::default(),
        }
    }

    pub async fn accounts(&self) -> AccountsView {
        let accounts = self.host(async |host| host.accounts()).await;
        accounts.map(AccountsView::from).unwrap_or_else(|problem| {
            tracing::error!(detail = problem.detail, "the accounts cannot be read");
            AccountsView::default()
        })
    }

    /// Returns whether there was something new.
    pub async fn refresh_catalog(&self) -> Result<bool, Problem> {
        self.unless_closing(async |host| host.refresh_catalog().await)
            .await
    }

    pub async fn readme(&self, plugin: &Name) -> Result<Option<Readme>, Problem> {
        self.unless_closing(async |host| host.readme(plugin).await)
            .await
    }

    pub async fn cover(&self, plugin: &Name) -> Result<Option<String>, Problem> {
        self.unless_closing(async |host| host.cover(plugin).await)
            .await
    }

    pub async fn install_plan(&self, plan: &Plan) -> Result<(), Problem> {
        self.unless_closing(async |host| host.install_plan(plan).await)
            .await
    }

    /// Runs an action that may wait for the network.
    async fn unless_closing<T>(
        &self,
        action: impl AsyncFnOnce(&Host) -> Result<T, HostError>,
    ) -> Result<T, Problem> {
        let mut closes = self.closing.subscribe();
        tokio::select! {
            result = self.host(action) => result,
            _ = closes.wait_for(|closing| *closing) => Err(closing()),
        }
    }

    pub async fn plugin_folder(&self, plugin: &Name) -> Option<PathBuf> {
        let host = self.host.read().await;
        let plugins = host.as_ref().ok()?.plugins();
        plugins
            .into_iter()
            .find(|other| other.manifest.id == *plugin)
            .map(|plugin| plugin.folder)
    }

    /// Runs an action on the link with other PCs, provided it started.
    pub async fn link<T, E: Into<Problem>>(
        &self,
        action: impl AsyncFnOnce(&Link) -> Result<T, E>,
    ) -> Result<T, Problem> {
        match &*self.link.read().await {
            Ok(link) => action(link).await.map_err(Into::into),
            Err(problem) => Err(problem.clone()),
        }
    }

    pub async fn pcs(&self) -> Option<Pcs> {
        let suggested = match &*self.host.read().await {
            Ok(host) => host.suggested_pcs(),
            Err(_) => Vec::new(),
        };
        let link = self.link.read().await;
        Some(pcs::describe(link.as_ref().ok()?, suggested))
    }

    /// The games of this PC and of the others.
    pub fn games(&self) -> Vec<GameView> {
        let sources = self.core.sources().into_iter();
        sources
            .filter_map(|source| {
                Some(GameView {
                    state: (*self.core.state(&source.id)?).clone(),
                    source: source.id.0,
                })
            })
            .collect()
    }

    /// Chooses the game that plugins and links follow by default.
    pub fn choose_game(&self, source: SourceId) -> Result<(), Problem> {
        if !self.core.set_active(source.clone()) {
            return Err(Problem::new(Code::Other, "this game is not followed"));
        }
        // A simulated match only takes the place of the real choice for a time.
        self.save_settings(Settings {
            main_game: Some(source.0),
            ..self.settings()
        })
    }

    /// Whether the game runs on this PC. A simulated match counts too.
    pub fn is_game_here(&self) -> bool {
        let state = self.core.state(&SourceId::local());
        state.is_some_and(|state| state.connection == Connection::Connected)
    }

    pub fn follow_updates(&self, options: SubscribeOptions) -> Subscription {
        self.core.subscribe(options)
    }

    pub async fn simulation(&self) -> Option<Simulation> {
        let simulator = self.simulator.lock().await;
        simulator.as_ref().map(|(_, simulation)| simulation.clone())
    }

    /// Plugins follow a simulated match instead of the game.
    pub async fn start_simulation(&self, simulation: Simulation) -> Result<(), Problem> {
        let mut current = self.simulator.lock().await;
        let scenario = Scenario::built_in(&simulation.scenario)
            .ok_or_else(|| Problem::new(Code::Other, "there is no such scenario"))?;
        let options = Options {
            tcp_port: 0,
            websocket_port: 0,
            speed: simulation.speed,
            repeat: true,
            wait_for_client: true,
            ..Options::default()
        };
        let simulator = Simulator::start(Program::Scenario(scenario), options).await?;
        self.follow(GameAddress {
            websocket_port: Some(simulator.websocket_port()),
            tcp_port: Some(simulator.tcp_port()),
            ..GameAddress::default()
        });
        // Even if the game of another PC was chosen.
        self.core.set_active(SourceId::local());
        *current = Some((simulator, simulation));
        drop(current);
        self.in_game_choice();
        Ok(())
    }

    /// Goes back to the real game.
    pub async fn stop_simulation(&self) {
        if self.simulator.lock().await.take().is_some() {
            self.follow(game::address(self.settings().game_folder.as_deref()));
            if let Some(main) = self.settings().main_game {
                self.core.choose(SourceId(main));
            }
            self.in_game_choice();
        }
    }

    /// Chooses what to show above the game, or nothing.
    pub fn show_in_game(&self, scene: Option<SceneId>) -> Result<(), Problem> {
        let mut settings = self.settings();
        settings.in_game.scene = scene;
        self.save_settings(settings)?;
        self.in_game_choice();
        Ok(())
    }

    /// Chooses the game that this scene shows, or else the main one.
    pub fn follow_in_game(&self, source: Option<String>) -> Result<(), Problem> {
        let mut settings = self.settings();
        settings.in_game.source = source;
        self.save_settings(settings)?;
        self.in_game_choice();
        Ok(())
    }

    pub fn set_in_game_shortcut(&self, shortcut: String) -> Result<(), Problem> {
        if !bakingcore_overlay::is_shortcut(&shortcut) {
            return Err(Problem::new(Code::Shortcut, shortcut));
        }
        let mut settings = self.settings();
        settings.in_game.shortcut.clone_from(&shortcut);
        self.save_settings(settings)?;
        self.in_game_shortcut.send_replace(shortcut);
        Ok(())
    }

    /// Called by [`crate::shortcuts::run`] when no plugin holds this shortcut.
    pub fn free_in_game_shortcut(&self, shortcut: String) {
        let changed = self.free_shortcut.send_if_modified(|free| {
            let changed = *free != shortcut;
            *free = shortcut;
            changed
        });
        if changed {
            self.in_game_choice();
        }
    }

    /// Changes the keys of a shortcut of a plugin, or turns it off.
    pub async fn set_plugin_shortcut(
        &self,
        id: ShortcutId,
        keys: Option<String>,
    ) -> Result<(), Problem> {
        let keys = keys
            .map(|keys| keys.parse::<Keys>())
            .transpose()
            .map_err(|error| Problem::new(Code::Shortcut, error))?;
        self.host(async |host| host.choose_shortcut(&id, keys.as_ref()))
            .await
    }

    pub fn in_game(&self) -> InGame {
        self.in_game.borrow().clone()
    }

    /// Makes the in-game window clickable, or gives the hand back to the game.
    /// Without a window, nothing happens.
    pub fn edit_in_game(&self, on: bool) {
        let _ = self.in_game_orders.send(Order::Edit { on });
    }

    /// Opens the menu above the game, or gives the hand back to the game.
    pub fn open_in_game_menu(&self, on: bool) {
        let _ = self.in_game_orders.send(Order::Menu { on });
    }

    fn in_game_choice(&self) {
        self.in_game_choices.send_modify(|count| *count += 1);
    }

    /// The interface says which language the user reads.
    pub fn set_language(&self, language: String) {
        let mut current = self.language.lock().unwrap_or_else(PoisonError::into_inner);
        if *current != language {
            *current = language;
            drop(current);
            self.in_game_choice();
        }
    }

    /// Where the in-game window finds a scene, provided its plugin is active.
    pub async fn scene_addresses(
        &self,
        scene: &SceneId,
        source: Option<&SourceId>,
    ) -> Option<Scene> {
        let SceneId {
            plugin,
            page,
            variant,
        } = scene;
        let host = self.host.read().await;
        let host = host.as_ref().ok()?;
        let info = host
            .plugins()
            .into_iter()
            .find(|info| info.manifest.id == *plugin)?;
        if matches!(info.status, Status::Disabled | Status::Blocked(_)) {
            return None;
        }
        let language = self.language();
        let kind = PageKind::Scene;
        let address = host
            .in_game_url(plugin, page, variant.as_deref(), kind, source)
            .ok()?;
        let editor = info.manifest.pages.get(page)?.editor.as_ref();
        let editor = editor
            .and_then(|editor| {
                let kind = PageKind::Panel;
                host.in_game_url(plugin, editor, None, kind, source).ok()
            })
            .map(|address| {
                let mut query = format!("language={language}&inGame={page}");
                if let Some(variant) = variant {
                    query += &format!("&variant={variant}");
                }
                with_query(&address, &query)
            });
        Some(Scene {
            address: with_query(&address, &format!("language={language}")),
            editor,
        })
    }

    fn language(&self) -> String {
        self.language
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What the menu above the game offers: the panels and the scenes of active
    /// plugins, as in the app.
    pub async fn menu(&self) -> MenuView {
        let language = self.language();
        let mut panels = Vec::new();
        let mut scenes = Vec::new();
        let mut wanted = None;
        let (asked, number) = self.menu_panel.borrow().clone();
        let settings = self.settings();
        if let Ok(host) = &*self.host.read().await {
            for info in host.plugins() {
                if matches!(info.status, Status::Disabled | Status::Blocked(_)) {
                    continue;
                }
                let plugin = &info.manifest.id;
                for (name, page) in &info.manifest.pages {
                    if page.kind.is(PageKind::Panel) {
                        if let Ok(address) = host.panel_url(plugin, name) {
                            let address = with_query(&address, &format!("language={language}"));
                            let is_asked = asked.as_ref().is_some_and(|asked| {
                                asked.plugin == *plugin && asked.page == *name
                            });
                            if is_asked {
                                wanted = Some(WantedPanel {
                                    address: address.clone(),
                                    number,
                                });
                            }
                            let key = format!("{plugin}/{name}");
                            let mut order = settings.tool_order.iter();
                            let place = order.position(|tool| *tool == key);
                            let panel = MenuPanel {
                                title: page.title.clone(),
                                address,
                                is_settings: page.kind == PageKind::Settings,
                            };
                            panels.push((place.unwrap_or(usize::MAX), panel));
                        }
                        continue;
                    }
                    let scene = |variant| SceneId {
                        plugin: plugin.clone(),
                        page: name.clone(),
                        variant,
                    };
                    let variants = info.variants.get(name).map_or(&[][..], Vec::as_slice);
                    if variants.is_empty() && !page.only_variants {
                        scenes.push(MenuScene {
                            id: scene(None),
                            title: page.title.clone(),
                        });
                    }
                    scenes.extend(variants.iter().map(|variant| MenuScene {
                        id: scene(Some(variant.id.clone())),
                        title: variant.title.as_str().into(),
                    }));
                }
            }
        }
        panels.sort_by_key(|(place, _)| *place);
        MenuView {
            language,
            panels: panels.into_iter().map(|(_, panel)| panel).collect(),
            scenes,
            scene: settings.in_game.scene,
            wanted,
        }
    }

    pub fn installations(&self) -> Vec<Installation> {
        game::installations(self.settings().game_folder.as_deref())
    }

    /// Remembers a folder that the app does not find by itself. It can also be one
    /// inside that folder, or the one that holds it.
    pub fn set_game_folder(&self, folder: PathBuf) -> Result<(), Problem> {
        let folder = bakingcore::game_config::folder_from(&folder)
            .ok_or_else(|| Problem::new(Code::NotTheGame, folder.display()))?;
        let settings = Settings {
            game_folder: Some(folder),
            ..self.settings()
        };
        self.save_settings(settings)
    }

    /// Changes the file of an installation, then connects with the ports it
    /// gives. Only accepts a folder that the user was shown.
    pub async fn change_game<T>(
        &self,
        folder: &Path,
        change: impl FnOnce(&Path) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let known = self.installations();
        if !known
            .iter()
            .any(|installation| installation.folder == folder)
        {
            return Err(Problem::new(Code::NotTheGame, folder.display()));
        }
        let simulator = self.simulator.lock().await;
        let result = change(folder)?;
        if simulator.is_none() {
            self.follow(game::address(self.settings().game_folder.as_deref()));
        }
        Ok(result)
    }

    /// Reads the files of the game again. Its updates can put them back as they
    /// were, and the app may stay open for days.
    pub async fn check_game(&self) {
        // Nothing else changes the file or the address in the meantime.
        let simulator = self.simulator.lock().await;
        let found = self.installations();
        let changed = self.installations.send_if_modified(|known| {
            let changed = *known != found;
            known.clone_from(&found);
            changed
        });
        if changed {
            for game in found.iter().filter(|game| game.was_reset()) {
                tracing::warn!(folder = %game.folder.display(), "the game no longer shares its matches: its settings file was put back");
            }
        }
        // A game that is connected still uses what it read when it started.
        if simulator.is_some() || self.is_game_here() {
            return;
        }
        let address = game::address(self.settings().game_folder.as_deref());
        let followed = self.lock_address().clone();
        if followed.is_some_and(|followed| followed != address) {
            tracing::info!("the ports of the game have changed");
            self.follow(address);
        }
    }

    fn lock_address(&self) -> MutexGuard<'_, Option<GameAddress>> {
        self.address.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes where the game of this PC is, whether or not it is the active one.
    fn follow(&self, address: GameAddress) {
        *self.lock_address() = Some(address.clone());
        self.core.unfollow(&SourceId::local());
        if let Err(error) = self.core.follow(SourceId::local(), address) {
            tracing::error!(%error, "the game cannot be followed");
        }
    }
}

fn closing() -> Problem {
    Problem::new(Code::NotStarted, "the app is closing")
}

fn starting() -> Problem {
    Problem::new(Code::NotStarted, "the app is starting")
}

/// Repeats changes to those who wait since before the start.
fn forward(mut changes: watch::Receiver<u64>, to: &watch::Sender<u64>) {
    let to = to.clone();
    to.send_modify(|count| *count += 1);
    tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            to.send_modify(|count| *count += 1);
        }
    });
}

/// Adds to an address, before its token. The names of pages and variants hold no
/// character that would need care.
fn with_query(address: &str, query: &str) -> String {
    let (page, token) = address.split_once('#').unwrap_or((address, ""));
    format!("{page}?{query}#{token}")
}

/// While developing, a catalogue made on this computer can take the place of the
/// real one.
fn test_catalog() -> Option<CatalogSource> {
    if !cfg!(debug_assertions) {
        return None;
    }
    Some(CatalogSource {
        location: std::env::var("BAKING_CATALOG").ok()?,
        latest: None,
        keys: vec![std::env::var("BAKING_CATALOG_PUBLIC_KEY").ok()?],
        downloads: std::env::var("BAKING_CATALOG_DOWNLOADS").ok(),
    })
}

fn settings_file(options: &HostOptions) -> PathBuf {
    options.data_folder.join("settings.json")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bakingcore::{Update, model::GameState};
    use tokio::time::timeout;

    use super::*;
    use bakingcore_link::{Listening, Network, Permissions};

    use bakingcore_catalog::{
        archive::Archive,
        index::{Entry, Index, Origin, Release, Revocation},
        signature::{SecretKey, sign},
    };

    use crate::{
        pcs::PcStatus,
        view::{PlanView, StatusView},
    };

    fn backend(folder: &Path) -> Backend {
        let options = HostOptions {
            port: 0,
            catalog: None,
            ..HostOptions::new(folder)
        };
        Backend::with(options, Journal::default())
    }

    /// Waits until the followed game is connected, with a match or not.
    async fn wait_for(backend: &Backend, connection: Connection) {
        let mut updates = backend.follow_updates(SubscribeOptions::default());
        let wait = async {
            while let Some(update) = updates.next().await {
                if matches!(update, Update::State { state, .. } if state.connection == connection) {
                    return;
                }
            }
        };
        timeout(Duration::from_secs(10), wait).await.unwrap();
    }

    #[tokio::test]
    async fn goes_from_the_game_to_a_simulation_and_back() {
        let folder = tempfile::tempdir().unwrap();
        let backend = backend(folder.path());
        backend.start().await;
        assert!(backend.overview().await.problem.is_none());

        let mut simulation = Simulation {
            scenario: "player".into(),
            speed: 10.0,
        };
        backend.start_simulation(simulation.clone()).await.unwrap();
        wait_for(&backend, Connection::Connected).await;
        // Another one takes its place.
        simulation.scenario = "spectator".into();
        backend.start_simulation(simulation.clone()).await.unwrap();
        wait_for(&backend, Connection::Connected).await;
        assert_eq!(backend.simulation().await, Some(simulation));

        backend.stop_simulation().await;
        assert_eq!(backend.games()[0].state, GameState::default());
        assert_eq!(backend.simulation().await, None);
        backend.stop().await;
    }

    #[tokio::test]
    async fn keeps_the_chosen_pc_when_the_game_here_changes() {
        let folder = tempfile::tempdir().unwrap();
        let backend = backend(folder.path());
        backend.start().await;
        let other = SourceId("other".into());
        let _feed = backend.core.feed(other.clone(), "Gaming PC").unwrap();
        backend.choose_game(other.clone()).unwrap();
        backend.follow(GameAddress::default());
        assert_eq!(backend.core.active(), Some(other.clone()));

        let simulation = Simulation {
            scenario: "player".into(),
            speed: 1.0,
        };
        backend.start_simulation(simulation).await.unwrap();
        assert_eq!(backend.core.active(), Some(SourceId::local()));
        assert_eq!(backend.settings().main_game, Some("other".into()));
        backend.stop_simulation().await;
        assert_eq!(backend.core.active(), Some(other));
        backend.stop().await;
    }

    #[tokio::test]
    async fn links_two_pcs() {
        let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let [home, away] = folders.each_ref().map(|folder| backend(folder.path()));
        home.start().await;
        away.start().await;
        let listening = Listening {
            network: Network::Address([127, 0, 0, 1].into()),
            port: 0,
        };
        let mut changes = home.pc_changes.subscribe();
        home.link(async |link| link.listen(Some(listening)))
            .await
            .unwrap();
        while home.pcs().await.unwrap().addresses.is_empty() {
            changes.changed().await.unwrap();
        }
        let address = home.pcs().await.unwrap().addresses[0].clone();

        let share = Permissions {
            share_game: true,
            ..Permissions::default()
        };
        let follow = Permissions {
            follow_game: true,
            ..Permissions::default()
        };
        let refused = away
            .link(async |link| link.pair(&address, "0000-0000", follow).await)
            .await;
        assert_eq!(refused.unwrap_err().code, Code::PcNotPairing);
        home.link(async |link| link.open_pairing(share))
            .await
            .unwrap();
        let code = home.pcs().await.unwrap().code.unwrap().code;
        away.link(async |link| link.pair(&address, &code, follow).await)
            .await
            .unwrap();

        let mut changes = away.pc_changes.subscribe();
        let connected = async {
            loop {
                let pc = away.pcs().await.unwrap().linked.remove(0);
                if pc.status
                    == (PcStatus::Connected {
                        shares_game: true,
                        accepts_commands: false,
                    })
                {
                    return pc;
                }
                changes.changed().await.unwrap();
            }
        };
        let pc = timeout(Duration::from_secs(10), connected).await.unwrap();
        assert!(pc.allowed.follow_game && !pc.allowed.share_game);
        assert_eq!(away.overview().await.sources.len(), 2);
        home.stop().await;
        away.stop().await;
    }

    #[tokio::test]
    async fn starts_later_if_the_port_is_taken() {
        let folder = tempfile::tempdir().unwrap();
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let options = HostOptions {
            port: taken.local_addr().unwrap().port(),
            catalog: None,
            ..HostOptions::new(folder.path())
        };
        let backend = Backend::with(options, Journal::default());
        backend.start().await;
        let problem = backend.overview().await.problem.unwrap();
        assert_eq!(problem.code, Code::PortInUse);

        drop(taken);
        backend.start().await;
        assert!(backend.overview().await.problem.is_none());
        backend.stop().await;
    }

    #[tokio::test]
    async fn shows_plugins_and_why_they_do_not_run() {
        let folder = tempfile::tempdir().unwrap();
        let backend = backend(folder.path());
        let mut changes = backend.plugin_changes.subscribe();
        backend.start().await;
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/goal-overlay");
        backend
            .host(async |host| host.install(&example).await)
            .await
            .unwrap();
        changes.changed().await.unwrap();

        let plugins = backend.plugins().await;
        assert_eq!(plugins[0].details.id, "example.goal-overlay");
        assert_eq!(plugins[0].details.pages.len(), 2);
        assert!(matches!(
            &plugins[0].status,
            StatusView::Missing { contract, .. } if contract == "example.goals"
        ));
        backend.stop().await;
    }

    #[tokio::test]
    async fn gives_the_in_game_window_a_scene_and_its_editor() {
        let folder = tempfile::tempdir().unwrap();
        let backend = backend(folder.path());
        backend.start().await;
        let probe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../e2e/probe");
        let scene = SceneId {
            plugin: "test.probe".parse().unwrap(),
            page: "scene".into(),
            variant: None,
        };
        assert_eq!(backend.scene_addresses(&scene, None).await, None);
        backend
            .host(async |host| host.install(&probe).await)
            .await
            .unwrap();
        backend.set_language("fr".into());
        let addresses = backend.scene_addresses(&scene, None).await.unwrap();
        assert!(addresses.address.contains("/scene.html?language=fr#token="));
        let editor = addresses.editor.unwrap();
        assert!(editor.contains("/panel.html?language=fr&inGame=scene#token="));

        let menu = backend.menu().await;
        assert_eq!(menu.language, "fr");
        // The game also lists the panel which only edits made scenes: it has
        // no page of the overlays to lead to it.
        let tools = menu.panels.iter().filter(|panel| !panel.is_settings);
        assert_eq!((menu.panels.len(), tools.count()), (3, 2));
        let panel = &menu.panels[0].address;
        assert!(panel.contains("/panel.html?language=fr#token="));
        // The other scene has nothing to show yet.
        assert_eq!(menu.scenes.len(), 1);
        assert_eq!(menu.scenes[0].id, scene);
        assert_eq!(menu.scene, None);

        backend
            .host(async |host| host.set_enabled(&scene.plugin, false).await)
            .await
            .unwrap();
        assert_eq!(backend.scene_addresses(&scene, None).await, None);
        assert!(backend.menu().await.panels.is_empty());

        backend.show_in_game(Some(scene.clone())).unwrap();
        let refused = backend.set_in_game_shortcut("KeyA".into()).unwrap_err();
        assert_eq!(refused.code, Code::Shortcut);
        backend.set_in_game_shortcut("Alt+KeyA".into()).unwrap();
        let kept = Settings::read(&settings_file(&backend.options)).in_game;
        assert_eq!(kept.scene, Some(scene));
        assert_eq!(kept.shortcut, "Alt+KeyA");

        let id = ShortcutId {
            plugin: "test.probe".parse().unwrap(),
            shortcut: "ping".into(),
        };
        let refused = backend.set_plugin_shortcut(id.clone(), Some("KeyB".into()));
        assert_eq!(refused.await.unwrap_err().code, Code::Shortcut);
        backend
            .set_plugin_shortcut(id, Some("Alt+KeyB".into()))
            .await
            .unwrap();
        let shown = backend.plugins().await.remove(0).shortcuts.remove(0);
        assert_eq!(shown.keys.as_deref(), Some("Alt+KeyB"));
        backend.stop().await;
    }

    #[tokio::test]
    async fn installs_from_the_catalogue_until_it_is_withdrawn() {
        let shop = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        let manifest = r#"{ "id": "test.clock", "name": "Clock", "version": "1.2.0", "api": 1,
            "author": "a", "license": "MIT", "access": { "network": "Reads the time" } }"#;
        std::fs::write(source.path().join("baking.json"), manifest).unwrap();
        let archive = Archive::from_folder(source.path()).unwrap();
        let bytes = archive.to_bytes().unwrap();
        std::fs::write(shop.path().join("clock.baking"), &bytes).unwrap();
        let origin = Origin {
            commit: "c".into(),
            published: 0,
            url: "clock.baking".into(),
        };
        let entry = Entry {
            repository: "https://github.com/a/clock".into(),
            folder: None,
            cover: None,
            releases: vec![Release::new(&archive, &bytes, Vec::new(), origin)],
        };
        let clock: Name = "test.clock".parse().unwrap();
        let mut index = Index {
            number: 1,
            plugins: [(clock.clone(), entry)].into(),
            ..Index::default()
        };
        let key = SecretKey::generate();
        let publish = |index: &Index| {
            let text = sign(index, std::slice::from_ref(&key)).unwrap();
            std::fs::write(shop.path().join("index.json"), text).unwrap();
        };
        publish(&index);

        let data = tempfile::tempdir().unwrap();
        let options = HostOptions {
            port: 0,
            catalog: Some(CatalogSource {
                location: shop.path().join("index.json").to_str().unwrap().into(),
                latest: None,
                keys: vec![key.public()],
                downloads: None,
            }),
            ..HostOptions::new(data.path())
        };
        let backend = Backend::with(options, Journal::default());
        backend.start().await;
        backend.refresh_catalog().await.unwrap();
        let catalog = backend.catalog().await;
        assert!(catalog.open);
        assert_eq!(catalog.offers.unwrap()[0].details.name, "Clock");

        let plan = backend.host(async |host| host.plan(&clock)).await.unwrap();
        let shown = PlanView::from(&plan);
        assert_eq!(shown.install[0].details.access[0].what, "network");
        backend.install_plan(&plan).await.unwrap();
        let again = backend.install_plan(&plan).await;
        assert_eq!(again.unwrap_err().code, Code::PlanChanged);
        let plugin = backend.plugins().await.remove(0);
        assert!(plugin.reviewed && plugin.status == StatusView::Running);

        index.number = 2;
        index.revoked.push(Revocation {
            plugin: clock,
            versions: None,
            reason: "It lied".into(),
        });
        publish(&index);
        backend.refresh_catalog().await.unwrap();
        let reason = "It lied".into();
        let plugin = backend.plugins().await.remove(0);
        assert_eq!(plugin.status, StatusView::Revoked { reason });
        assert!(backend.catalog().await.offers.unwrap().is_empty());
        backend.stop().await;
    }

    #[tokio::test]
    async fn only_changes_the_game_it_has_shown() {
        let data = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();
        let backend = backend(data.path());
        assert!(backend.set_game_folder(game.path().into()).is_err());
        let refused = backend.change_game(game.path(), game::enable).await;
        assert_eq!(refused.unwrap_err().code, Code::NotTheGame);

        let config = game.path().join("TAGame").join("Config");
        std::fs::create_dir_all(&config).unwrap();
        let original =
            "[TAGame.MatchStatsExporter_TA]\nPort=5001\nWebPort=5002\nPacketSendRate=0\n";
        std::fs::write(config.join("TAStatsAPI.ini"), original).unwrap();
        backend.set_game_folder(game.path().into()).unwrap();
        assert!(
            backend
                .change_game(game.path(), game::enable)
                .await
                .unwrap()
        );
        let shown = backend.installations();
        let shown = shown.iter().find(|i| i.folder == game.path()).unwrap();
        assert!(shown.enabled && shown.has_backup);
        assert_eq!(game::address(Some(game.path())).websocket_port, Some(5002));
    }

    #[tokio::test]
    async fn notices_what_an_update_of_the_game_changes() {
        let data = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();
        let backend = backend(data.path());
        let config = game.path().join("TAGame").join("Config");
        std::fs::create_dir_all(&config).unwrap();
        let file = config.join("TAStatsAPI.ini");
        let write = |port: u16, rate: u32| {
            let text = format!(
                "[TAGame.MatchStatsExporter_TA]\nPort=0\nWebPort={port}\nPacketSendRate={rate}\n"
            );
            std::fs::write(&file, text).unwrap();
        };
        let shown = || {
            let shown = backend.installations.borrow().clone();
            shown.into_iter().find(|i| i.folder == game.path()).unwrap()
        };
        write(5002, 0);
        backend.set_game_folder(game.path().into()).unwrap();
        backend.check_game().await;
        assert!(!shown().enabled && !shown().was_reset());
        backend
            .change_game(game.path(), game::enable)
            .await
            .unwrap();
        backend.check_game().await;
        assert!(shown().enabled);

        write(5002, 0);
        backend.check_game().await;
        assert!(shown().was_reset());

        // The game now listens elsewhere, and is found without opening the app again.
        let options = Options {
            tcp_port: 0,
            websocket_port: 0,
            ..Options::default()
        };
        let scenario = Scenario::built_in("player").unwrap();
        let simulator = Simulator::start(Program::Scenario(scenario), options)
            .await
            .unwrap();
        write(simulator.websocket_port(), 60);
        backend.check_game().await;
        wait_for(&backend, Connection::Connected).await;
    }
}
