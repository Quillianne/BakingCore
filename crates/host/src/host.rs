//! The part of the host that the app drives.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use bakingcore::{Core, model::SourceId};
use bakingcore_api::{
    keys::Keys,
    manifest::{Manifest, PageKind},
    names::Name,
    rpc::{Role, ShortcutInfo, SuggestedPc, Variant},
};
use bakingcore_catalog::{
    archive::{Archive, ArchiveError},
    index::{self, Provided, Release},
    presentation::{Place, Readme},
};
use semver::Version;
use serde_json::Value;
use tokio::{
    net::TcpListener,
    sync::{broadcast, watch},
    task::JoinHandle,
};

use crate::{
    accounts::{Account, Accounts},
    catalog::{Catalog, CatalogError, CatalogSource},
    links::SceneLink,
    package::{Package, PackageError, PackageFile},
    plan::{Installed, Links, Plan, PlanError, best, plan, update},
    process::Supervisor,
    resolve::{Block, resolve},
    secrets::{KeyStore, Secrets},
    server,
    shared::{Plugin, Shared, Status},
    shortcuts::ShortcutId,
    store::{Registry, StoreError},
};

/// How often the app looks for updates, and for plugins to stop.
const CATALOG_PERIOD: Duration = Duration::from_secs(6 * 60 * 60);

/// The port must not change, since the addresses given to OBS contain it.
pub const DEFAULT_PORT: u16 = 47811;

#[derive(Debug, Clone)]
pub struct HostOptions {
    /// Where plugins, their data and the app's choices are kept.
    pub data_folder: PathBuf,
    /// Zero picks a free port.
    pub port: u16,
    /// The Node.js program that runs plugins.
    pub node: PathBuf,
    /// Where to install plugins from. Without it, they only come from files.
    pub catalog: Option<CatalogSource>,
    /// What locks the secrets of plugins.
    pub key_store: KeyStore,
    /// Takes the player of the simulator for the user, to try plugins.
    pub simulated_accounts: bool,
}

impl HostOptions {
    pub fn new(data_folder: impl Into<PathBuf>) -> Self {
        Self {
            data_folder: data_folder.into(),
            port: DEFAULT_PORT,
            node: "node".into(),
            catalog: Some(CatalogSource::official()),
            key_store: KeyStore::System,
            simulated_accounts: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("port {port} is not available: {source}")]
    Port { port: u16, source: io::Error },
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error("the catalogue or the plugins have changed: look at what will be installed again")]
    PlanChanged,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("there is no plugin {0}")]
    UnknownPlugin(Name),
    #[error("{from} is now called {to}, which makes it another plugin")]
    Renamed { from: Name, to: Name },
    #[error("{plugin} has no {} named `{page}`", match .kind { PageKind::Panel => "panel", PageKind::Settings => "page of settings", PageKind::Scene => "scene" })]
    UnknownPage {
        plugin: Name,
        page: String,
        kind: PageKind,
    },
    /// What a plugin answered when it could not do something.
    #[error("{0}")]
    Plugin(String),
    #[error("the scene `{page}` of {plugin} has no variant `{variant}`")]
    UnknownVariant {
        plugin: Name,
        page: String,
        variant: String,
    },
    #[error("there is no such link")]
    UnknownLink,
    #[error("{plugin} has no shortcut named `{shortcut}`")]
    UnknownShortcut { plugin: Name, shortcut: String },
}

/// A plugin, as shown to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginInfo {
    pub manifest: Manifest,
    pub folder: PathBuf,
    pub enabled: bool,
    /// It comes from the catalogue. If not, nobody reviewed it.
    pub reviewed: bool,
    /// The newer version that the catalogue offers.
    pub update: Option<Version>,
    pub status: Status,
    /// What does not work, without preventing the rest.
    pub problems: Vec<String>,
    /// What the user made of each scene, such as those of an overlay editor.
    /// When a scene is here, its variants are what to offer for OBS.
    pub variants: BTreeMap<String, Vec<Variant>>,
    /// The scenes whose variants can be deleted, see [`Host::remove_variant`].
    pub removable: BTreeSet<String>,
    /// The links that the user added to scenes, and the main ones that follow a
    /// game of their own.
    pub links: Vec<SceneLink>,
    pub shortcuts: Vec<ShortcutInfo>,
}

/// A plugin of the catalogue, as shown to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub plugin: Name,
    /// Where its source code is.
    pub repository: String,
    /// The newest version that works here.
    pub release: Release,
    /// The version already there, wherever it comes from.
    pub installed: Option<Version>,
    /// Of all its versions, updates included. `None` if it is not known.
    pub downloads: Option<u64>,
    /// Its picture, which [`Host::cover`] gives. Another one has another digest.
    pub cover: Option<index::PackageFile>,
}

/// A plugin whose files are ready in the `.incoming` folder.
struct Incoming<'a> {
    id: &'a Name,
    enabled: bool,
    reviewed: bool,
}

/// Runs plugins until it is stopped or dropped.
pub struct Host {
    shared: Arc<Shared>,
    server: JoinHandle<()>,
    /// Looks at the catalogue from time to time.
    refresher: JoinHandle<()>,
    /// Answers the plugins of other PCs.
    answerer: JoinHandle<()>,
    /// Finds the accounts of the user.
    learner: JoinHandle<()>,
}

impl Host {
    /// Opens the local server and starts the enabled plugins.
    pub async fn start(core: Core, options: HostOptions) -> Result<Self, HostError> {
        let registry = Registry::open(&options.data_folder.join("core.sqlite"))?;
        let port_error = |source| HostError::Port {
            port: options.port,
            source,
        };
        let listener = TcpListener::bind(("127.0.0.1", options.port))
            .await
            .map_err(port_error)?;
        let port = listener.local_addr().map_err(port_error)?.port();

        let mut shared = Shared::new(
            core,
            registry,
            Catalog::open(options.catalog, &options.data_folder)?,
            Secrets::new(options.key_store),
            options.data_folder,
            options.node,
            port,
        );
        shared.simulated_accounts = options.simulated_accounts;
        let shared = Arc::new(shared);
        let router = server::router(Arc::clone(&shared));
        let server = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "the local server stopped");
            }
        });
        shared.publish_accounts()?;
        load_installed(&shared)?;
        apply(&shared).await;
        let refresher = tokio::spawn(refresh_regularly(Arc::clone(&shared)));
        let calls = shared.core.serve_plugins();
        let answerer = tokio::spawn(Arc::clone(&shared).answer_pcs(calls));
        let learner = tokio::spawn(Arc::clone(&shared).learn_accounts());
        Ok(Self {
            shared,
            server,
            refresher,
            answerer,
            learner,
        })
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    pub fn plugins(&self) -> Vec<PluginInfo> {
        let mut variants = self.shared.registry.variants().unwrap_or_else(|error| {
            tracing::error!(%error, "the variants of scenes cannot be read");
            HashMap::new()
        });
        let mut links = self.shared.registry.links().unwrap_or_else(|error| {
            tracing::error!(%error, "the links of scenes cannot be read");
            HashMap::new()
        });
        let resolution = self.shared.resolution.borrow().clone();
        let index = self.shared.catalog.index();
        let mut plugins: Vec<_> = {
            let state = self.shared.lock();
            let plugins = state
                .order
                .iter()
                .filter_map(|id| Some((id, state.plugins.get(id)?)));
            plugins
                .map(|(id, plugin)| PluginInfo {
                    manifest: plugin.package.manifest.clone(),
                    folder: plugin.package.folder.clone(),
                    enabled: plugin.enabled,
                    reviewed: plugin.reviewed,
                    update: index
                        .as_ref()
                        .filter(|_| plugin.reviewed)
                        .and_then(|index| update(index, id, &plugin.package.manifest.version))
                        .map(|release| release.version.clone()),
                    status: plugin.status.clone(),
                    problems: resolution.problems.get(id).cloned().unwrap_or_default(),
                    variants: variants.remove(id.as_str()).unwrap_or_default(),
                    removable: state
                        .removers
                        .keys()
                        .filter(|(plugin, _)| plugin == id)
                        .map(|(_, page)| page.clone())
                        .collect(),
                    links: links.remove(id.as_str()).unwrap_or_default(),
                    shortcuts: Vec::new(),
                })
                .collect()
        };
        for plugin in &mut plugins {
            match self.shared.shortcuts(&plugin.manifest) {
                Ok(shortcuts) => plugin.shortcuts = shortcuts,
                Err(error) => tracing::error!(%error, "the shortcuts cannot be read"),
            }
        }
        plugins
    }

    pub fn status(&self, plugin: &Name) -> Option<Status> {
        let state = self.shared.lock();
        state
            .plugins
            .get(plugin)
            .map(|plugin| plugin.status.clone())
    }

    /// The PCs that plugins suggest to pair with, such as those of a VPN. The
    /// user still has to choose one and type its code.
    pub fn suggested_pcs(&self) -> Vec<(Name, SuggestedPc)> {
        let state = self.shared.lock();
        let suggested = state.suggested_pcs.iter();
        suggested
            .flat_map(|(plugin, pcs)| pcs.iter().map(|pc| (plugin.clone(), pc.clone())))
            .collect()
    }

    /// The accounts that the user plays with, and those that plugins propose.
    pub fn accounts(&self) -> Result<Accounts, HostError> {
        Ok(self.shared.accounts()?)
    }

    /// Answers the account that a plugin proposed.
    pub fn answer_account(&self, plugin: &Name, yes: bool) -> Result<(), HostError> {
        Ok(self.shared.answer_account(plugin, yes)?)
    }

    /// Says that a known account is of someone else, or is the user's after all.
    pub fn decide_account(&self, id: &str, mine: bool) -> Result<(), HostError> {
        let account = Account {
            id: id.into(),
            name: None,
        };
        Ok(self.shared.decide_account(&account, mine)?)
    }

    /// The panels that plugins want to show, by their plugin and their name.
    pub fn openings(&self) -> broadcast::Receiver<(Name, String)> {
        self.shared.openings.subscribe()
    }

    /// Wakes up each time [`plugins`](Self::plugins), [`accounts`](Self::accounts)
    /// or [`suggested_pcs`](Self::suggested_pcs) has something new to say.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.shared.changes.subscribe()
    }

    /// Copies a plugin into the app and enables it. Replaces the version already
    /// installed, if any, and keeps its data. Only takes what a package would
    /// hold, since a folder may also have the source code and its tools. Nobody
    /// reviewed what a folder holds: the user must be warned first.
    pub async fn install(&self, folder: &Path) -> Result<Name, HostError> {
        let _operation = self.shared.operation.lock().await;
        let id = Package::load(folder)?.manifest.id;
        let incoming = self.incoming_folder()?;
        Archive::from_folder(folder)?.unpack(&incoming.join(id.as_str()))?;
        let plugin = Incoming {
            id: &id,
            enabled: true,
            reviewed: false,
        };
        self.replace_all(&[plugin]).await?;
        Ok(id)
    }

    /// Like [`install`](Self::install), for a package that was opened to be
    /// shown to the user.
    pub async fn install_package(&self, package: &PackageFile) -> Result<Name, HostError> {
        let _operation = self.shared.operation.lock().await;
        let id = &package.manifest().id;
        let incoming = self.incoming_folder()?;
        package.archive.unpack(&incoming.join(id.as_str()))?;
        let plugin = Incoming {
            id,
            enabled: true,
            reviewed: self.is_reviewed(package),
        };
        self.replace_all(&[plugin]).await?;
        Ok(id.clone())
    }

    /// Whether a file is a package of the catalogue. If not, the user must be
    /// warned that nobody reviewed it.
    pub fn is_reviewed(&self, package: &PackageFile) -> bool {
        let index = self.shared.catalog.index();
        index.is_some_and(|index| {
            let release = index.release_of(&package.digest);
            release.is_some_and(|(id, _)| *id == package.manifest().id)
        })
    }

    /// Whether plugins can be installed from a catalogue.
    pub fn has_catalog(&self) -> bool {
        self.shared.catalog.is_open()
    }

    /// What the catalogue offers for this computer, from the last time it was
    /// read. `None` if it never was.
    pub fn offers(&self) -> Option<Vec<Offer>> {
        let index = self.shared.catalog.index()?;
        let state = self.shared.lock();
        let offers = index.plugins.iter().filter_map(|(id, entry)| {
            let installed = state.plugins.get(id);
            Some(Offer {
                plugin: id.clone(),
                repository: entry.repository.clone(),
                release: best(&index, id)?.clone(),
                installed: installed.map(|p| p.package.manifest.version.clone()),
                downloads: self.shared.catalog.downloads(id),
                cover: entry.cover.clone(),
            })
        });
        Some(offers.collect())
    }

    /// The README of the version that the catalogue offers here. `None` if it has
    /// none.
    pub async fn readme(&self, plugin: &Name) -> Result<Option<Readme>, HostError> {
        let catalog = &self.shared.catalog;
        let index = catalog.index().ok_or(CatalogError::None)?;
        let Some((entry, release)) = index.plugins.get(plugin).zip(best(&index, plugin)) else {
            return Ok(None);
        };
        let place = Place {
            repository: &entry.repository,
            commit: &release.commit,
            folder: entry.folder.as_deref(),
        };
        let presentation = catalog.presentation(plugin, release).await?;
        let readme = presentation.map(|presentation| presentation.read(place));
        Ok(readme.transpose().map_err(CatalogError::from)?)
    }

    /// The picture of a plugin in the catalogue, as a `data:` address. `None` if it
    /// has none.
    pub async fn cover(&self, plugin: &Name) -> Result<Option<String>, HostError> {
        let catalog = &self.shared.catalog;
        let index = catalog.index().ok_or(CatalogError::None)?;
        let entry = index.plugins.get(plugin);
        let Some(file) = entry.and_then(|entry| entry.cover.as_ref()) else {
            return Ok(None);
        };
        Ok(Some(catalog.cover(plugin, file).await?))
    }

    /// Reads the catalogue again and stops the plugins it withdrew. This also
    /// happens by itself, at the start and every six hours. Returns whether there
    /// was something new.
    pub async fn refresh_catalog(&self) -> Result<bool, HostError> {
        let is_new = self.shared.catalog.refresh_latest().await?;
        after_refresh(&self.shared, is_new).await;
        Ok(is_new)
    }

    /// Works out what installing or updating a plugin of the catalogue takes, to
    /// show it to the user. Changes nothing.
    pub fn plan(&self, plugin: &Name) -> Result<Plan, HostError> {
        let index = self.shared.catalog.index().ok_or(CatalogError::None)?;
        let resolution = self.shared.resolution.borrow().clone();
        let state = self.shared.lock();
        let installed = state.plugins.iter().map(|(id, plugin)| {
            let package = &plugin.package;
            let version = package.manifest.version.clone();
            let block = resolution.blocked.get(id);
            let provides = package.contracts.iter().map(|loaded| Provided {
                name: loaded.contract.name.clone(),
                version: loaded.contract.version,
            });
            let installed = Installed {
                enabled: plugin.enabled,
                reviewed: plugin.reviewed,
                blocked: block.is_some_and(|block| !matches!(block, Block::Missing { .. }))
                    || plugin.reviewed && index.revocation(id, &version).is_some(),
                links: Links {
                    uses: package.manifest.uses.clone(),
                    provides: provides.collect(),
                },
                version,
            };
            (id.clone(), installed)
        });
        Ok(plan(&index, &installed.collect(), plugin)?)
    }

    /// Installs what the user agreed to. Nothing changes if a package cannot be
    /// downloaded or is not the one that was reviewed.
    pub async fn install_plan(&self, plan: &Plan) -> Result<(), HostError> {
        let downloads = plan.install.iter().map(|step| {
            let catalog = &self.shared.catalog;
            catalog.download(&step.plugin, &step.release)
        });
        let packages = futures_util::future::try_join_all(downloads).await?;

        let _operation = self.shared.operation.lock().await;
        if self.plan(&plan.plugin)? != *plan {
            return Err(HostError::PlanChanged);
        }
        let incoming = self.incoming_folder()?;
        for (step, package) in plan.install.iter().zip(&packages) {
            package
                .archive
                .unpack(&incoming.join(step.plugin.as_str()))?;
        }
        let plugins: Vec<_> = plan
            .install
            .iter()
            .map(|step| Incoming {
                id: &step.plugin,
                enabled: step.enabled,
                reviewed: true,
            })
            .collect();
        self.check_incoming(&plugins)?;
        for plugin in &plan.enable {
            self.shared.registry.set_enabled(plugin, true)?;
            if let Some(plugin) = self.shared.lock().plugins.get_mut(plugin) {
                plugin.enabled = true;
            }
        }
        self.replace_all(&plugins).await
    }

    /// Uses a plugin from the folder where it is being written, without keeping
    /// it for the next launch.
    pub async fn load_from(&self, folder: &Path) -> Result<Name, HostError> {
        let _operation = self.shared.operation.lock().await;
        let package = Package::load(folder)?;
        let id = package.manifest.id.clone();
        self.stop_process(&id).await;
        insert(&self.shared, package, true, false);
        self.apply().await;
        Ok(id)
    }

    /// Reads a plugin again and restarts it. If its files hold a mistake, the
    /// version already loaded goes on.
    pub async fn reload(&self, plugin: &Name) -> Result<(), HostError> {
        let _operation = self.shared.operation.lock().await;
        let folder = {
            let state = self.shared.lock();
            let plugin = state
                .plugins
                .get(plugin)
                .ok_or_else(|| HostError::UnknownPlugin(plugin.clone()))?;
            plugin.package.folder.clone()
        };
        let package = Package::load(&folder)?;
        if package.manifest.id != *plugin {
            return Err(HostError::Renamed {
                from: plugin.clone(),
                to: package.manifest.id,
            });
        }
        let (enabled, reviewed) = {
            let state = self.shared.lock();
            let plugin = state.plugins.get(plugin);
            plugin.map_or((false, false), |p| (p.enabled, p.reviewed))
        };
        self.stop_process(plugin).await;
        insert(&self.shared, package, enabled, reviewed);
        self.apply().await;
        self.reload_pages(plugin);
        Ok(())
    }

    /// Turns a plugin on or off. Turning on a plugin that failed starts it
    /// again.
    pub async fn set_enabled(&self, plugin: &Name, enabled: bool) -> Result<(), HostError> {
        let _operation = self.shared.operation.lock().await;
        self.require(plugin)?;
        self.shared.registry.set_enabled(plugin, enabled)?;
        self.stop_process(plugin).await;
        if let Some(plugin) = self.shared.lock().plugins.get_mut(plugin) {
            plugin.enabled = enabled;
        }
        self.apply().await;
        Ok(())
    }

    /// Removes a plugin and everything it saved.
    pub async fn uninstall(&self, plugin: &Name) -> Result<(), HostError> {
        let _operation = self.shared.operation.lock().await;
        self.require(plugin)?;
        self.stop_process(plugin).await;
        {
            let mut state = self.shared.lock();
            state.plugins.remove(plugin);
            state.order.retain(|other| other != plugin);
            state.forget_tokens(plugin);
            state.proposed_accounts.remove(plugin);
            state.removers.retain(|(other, _), _| other != plugin);
        }
        self.apply().await;
        self.shared
            .close_sessions(|identity| identity.plugin == *plugin);

        self.shared.registry.remove(plugin)?;
        self.shared.storage.erase(plugin)?;
        remove_folder(&self.shared.data_folder.join("files").join(plugin.as_str()))?;
        // The folder of a plugin being written belongs to its author.
        remove_folder(&self.plugins_folder().join(plugin.as_str()))
    }

    /// The address of a panel, valid until the app closes.
    pub fn panel_url(&self, plugin: &Name, page: &str) -> Result<String, HostError> {
        self.shared.panel_url(plugin, page)
    }

    /// The address of a scene for OBS, which stays the same. A `variant` is one
    /// of [`PluginInfo::variants`].
    pub fn scene_url(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
    ) -> Result<String, HostError> {
        self.shared.scene_url(plugin, page, variant)
    }

    /// Has a plugin delete a variant, for a scene that is in
    /// [`PluginInfo::removable`]. Nothing can bring it back.
    pub async fn remove_variant(
        &self,
        plugin: &Name,
        page: &str,
        variant: &str,
    ) -> Result<(), HostError> {
        let removed = self.shared.remove_variant(plugin, page, variant).await;
        removed.map_err(|error| HostError::Plugin(error.message))
    }

    /// Gives a scene a new address, for when the old one was seen on stream.
    pub fn renew_scene_url(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
    ) -> Result<String, HostError> {
        self.shared.renew_scene_url(plugin, page, variant)
    }

    /// Adds a link to a scene, which can follow another game than the main one.
    /// Its `id` is not used.
    pub fn add_link(&self, plugin: &Name, link: SceneLink) -> Result<(), HostError> {
        self.shared.save_link(plugin, link, true)
    }

    /// Changes the name or the game of a link, whose address stays the same.
    pub fn change_link(&self, plugin: &Name, link: SceneLink) -> Result<(), HostError> {
        self.shared.save_link(plugin, link, false)
    }

    /// Removes a link that the user added.
    pub fn remove_link(&self, plugin: &Name, id: i64) -> Result<(), HostError> {
        self.shared.remove_link(plugin, id)
    }

    /// The address of a link that the user added, which stays the same. The one
    /// of the main link is [`scene_url`](Self::scene_url).
    pub fn link_url(&self, plugin: &Name, id: i64) -> Result<String, HostError> {
        self.shared.link_url(plugin, id)
    }

    /// Gives such a link a new address.
    pub fn renew_link_url(&self, plugin: &Name, id: i64) -> Result<String, HostError> {
        self.shared.renew_link_url(plugin, id)
    }

    /// The address of a scene or of a panel for the window above the game, valid
    /// until the app closes. It shows this game, or else the active one.
    pub fn in_game_url(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
        kind: PageKind,
        source: Option<&SourceId>,
    ) -> Result<String, HostError> {
        self.shared.in_game_url(plugin, page, variant, kind, source)
    }

    /// The keys to listen to, whichever window is in front. This changes with
    /// [`plugins`](Self::plugins).
    pub fn wanted_shortcuts(&self) -> Result<BTreeMap<Keys, ShortcutId>, HostError> {
        Ok(self.shared.wanted_shortcuts()?)
    }

    /// Says which shortcuts are really listened to, for the user and the plugins.
    pub fn set_working_shortcuts(&self, working: BTreeSet<ShortcutId>) {
        self.shared.set_working_shortcuts(working);
    }

    /// Changes the keys of a shortcut, or turns it off.
    pub fn choose_shortcut(&self, id: &ShortcutId, keys: Option<&Keys>) -> Result<(), HostError> {
        self.shared.choose_shortcut(id, keys)
    }

    /// Tells a plugin that the user pressed one of its shortcuts.
    pub fn press_shortcut(&self, id: ShortcutId) -> Result<(), HostError> {
        self.shared.press_shortcut(id)
    }

    /// Stops every plugin, giving them time to save their work.
    pub async fn stop(self) {
        // Or it could start a plugin again.
        self.refresher.abort();
        self.answerer.abort();
        self.learner.abort();
        let _operation = self.shared.operation.lock().await;
        let supervisors: Vec<_> = {
            let mut state = self.shared.lock();
            let plugins = state.plugins.values_mut();
            plugins.filter_map(|p| p.supervisor.take()).collect()
        };
        futures_util::future::join_all(supervisors.into_iter().map(Supervisor::stop)).await;
    }

    fn plugins_folder(&self) -> PathBuf {
        plugins_folder(&self.shared)
    }

    /// An empty folder, where plugins are prepared before they replace others.
    /// No plugin can have this name, since it has no dot inside.
    fn incoming_folder(&self) -> Result<PathBuf, HostError> {
        let folder = self.plugins_folder().join(".incoming");
        remove_folder(&folder)?;
        fs::create_dir_all(&folder).map_err(at(&folder))?;
        Ok(folder)
    }

    /// Checks the copies, which are what will run.
    fn check_incoming(&self, plugins: &[Incoming<'_>]) -> Result<(), HostError> {
        let incoming = self.plugins_folder().join(".incoming");
        for plugin in plugins {
            Package::load(&incoming.join(plugin.id.as_str()))?;
        }
        Ok(())
    }

    /// Puts prepared plugins in place, all together. Nothing changes if one of
    /// them is not right.
    async fn replace_all(&self, plugins: &[Incoming<'_>]) -> Result<(), HostError> {
        self.check_incoming(plugins)?;
        let mut result = Ok(());
        for plugin in plugins {
            result = self.replace(plugin).await;
            if result.is_err() {
                break;
            }
        }
        self.apply().await;
        for plugin in plugins {
            self.reload_pages(plugin.id);
        }
        result
    }

    /// If this fails, the version already installed stays.
    async fn replace(&self, plugin: &Incoming<'_>) -> Result<(), HostError> {
        let id = plugin.id;
        let plugins = self.plugins_folder();
        let (target, outgoing) = (plugins.join(id.as_str()), plugins.join(".outgoing"));
        remove_folder(&outgoing)?;
        // Windows does not let go of the files of a running program.
        self.stop_process(id).await;
        let replaces = target.exists();
        if replaces {
            fs::rename(&target, &outgoing).map_err(at(&target))?;
        }
        let source = plugins.join(".incoming").join(id.as_str());
        if let Err(error) = fs::rename(&source, &target) {
            if replaces && let Err(error) = fs::rename(&outgoing, &target) {
                tracing::error!(plugin = %id, %error, "the previous version cannot be put back");
            }
            return Err(at(&target)(error));
        }
        self.shared.registry.set_enabled(id, plugin.enabled)?;
        self.shared.registry.set_reviewed(id, plugin.reviewed)?;
        let package = Package::load(&target)?;
        insert(&self.shared, package, plugin.enabled, plugin.reviewed);
        if let Err(error) = remove_folder(&outgoing) {
            tracing::warn!(%error, "the previous version of {id} cannot be deleted");
        }
        Ok(())
    }

    async fn apply(&self) {
        apply(&self.shared).await;
    }

    async fn stop_process(&self, plugin: &Name) {
        let supervisor = {
            let mut state = self.shared.lock();
            state
                .plugins
                .get_mut(plugin)
                .and_then(|plugin| plugin.supervisor.take())
        };
        if let Some(supervisor) = supervisor {
            supervisor.stop().await;
        }
    }

    /// Asks open pages to load their files again.
    fn reload_pages(&self, plugin: &Name) {
        for session in &self.shared.lock().sessions {
            if session.identity.plugin == *plugin && session.identity.role != Role::Logic {
                session.notify("reload", Value::Null);
            }
        }
    }

    fn require(&self, plugin: &Name) -> Result<(), HostError> {
        let known = self.shared.lock().plugins.contains_key(plugin);
        known
            .then_some(())
            .ok_or_else(|| HostError::UnknownPlugin(plugin.clone()))
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.refresher.abort();
        self.answerer.abort();
        self.learner.abort();
        self.server.abort();
        // Supervisors hold what is shared, so they have to go first.
        for plugin in self.shared.lock().plugins.values_mut() {
            plugin.supervisor = None;
        }
        self.shared.close_sessions(|_| true);
    }
}

fn plugins_folder(shared: &Shared) -> PathBuf {
    shared.data_folder.join("plugins")
}

fn load_installed(shared: &Shared) -> Result<(), HostError> {
    for (id, enabled, reviewed) in shared.registry.plugins()? {
        let Ok(id) = id.parse::<Name>() else { continue };
        match Package::load(&plugins_folder(shared).join(id.as_str())) {
            Ok(package) if package.manifest.id == id => insert(shared, package, enabled, reviewed),
            Ok(_) => tracing::error!(plugin = %id, "its folder holds another plugin"),
            // One damaged plugin must not prevent the others from starting.
            Err(error) => tracing::error!(plugin = %id, %error, "the plugin cannot be read"),
        }
    }
    Ok(())
}

fn insert(shared: &Shared, mut package: Package, enabled: bool, reviewed: bool) {
    let id = package.manifest.id.clone();
    let mut state = shared.lock();
    state.loads += 1;
    package.load = state.loads;
    if !state.order.contains(&id) {
        state.order.push(id.clone());
    }
    let package = Arc::new(package);
    match state.plugins.get_mut(&id) {
        Some(plugin) => {
            plugin.package = package;
            plugin.enabled = enabled;
            plugin.reviewed = reviewed;
        }
        None => {
            let plugin = Plugin {
                package,
                enabled,
                reviewed,
                status: Status::Disabled,
                ready: watch::Sender::default(),
                supervisor: None,
            };
            state.plugins.insert(id, plugin);
        }
    }
}

/// Starts and stops plugins so that reality matches what is asked.
async fn apply(shared: &Arc<Shared>) {
    let index = shared.catalog.index();
    let mut revoked = BTreeMap::new();
    let enabled: Vec<_> = {
        let state = shared.lock();
        let plugins = state.order.iter().filter_map(|id| state.plugins.get(id));
        plugins
            .filter(|plugin| plugin.enabled)
            .map(|plugin| {
                let Manifest { id, version, .. } = &plugin.package.manifest;
                // The catalogue only knows its own versions.
                let index = index.as_ref().filter(|_| plugin.reviewed);
                if let Some(found) = index.and_then(|index| index.revocation(id, version)) {
                    revoked.insert(id.clone(), found.reason.clone());
                }
                Arc::clone(&plugin.package)
            })
            .collect()
    };
    let resolution = Arc::new(resolve(&enabled, &revoked));

    let mut to_stop = Vec::new();
    let mut inactive = Vec::new();
    {
        let mut state = shared.lock();
        for (id, plugin) in &mut state.plugins {
            plugin.status = if !plugin.enabled {
                Status::Disabled
            } else if let Some(block) = resolution.blocked.get(id) {
                Status::Blocked(block.clone())
            } else if plugin.package.manifest.logic.is_none() {
                Status::Running
            } else {
                continue;
            };
            to_stop.extend(plugin.supervisor.take());
            if plugin.status != Status::Running {
                inactive.push(id.clone());
            }
        }
    }
    // Those that lost what they need stop before the others learn about it.
    futures_util::future::join_all(to_stop.into_iter().map(Supervisor::stop)).await;
    shared.close_sessions(|identity| inactive.contains(&identity.plugin));

    shared.resolution.send_replace(Arc::clone(&resolution));
    shared.forget_orphan_data();
    {
        let mut state = shared.lock();
        for (id, plugin) in &mut state.plugins {
            let runs = plugin.enabled
                && plugin.package.manifest.logic.is_some()
                && !resolution.blocked.contains_key(id);
            if runs && plugin.supervisor.is_none() {
                plugin.status = Status::Starting;
                plugin.supervisor = Some(Supervisor::start(
                    Arc::clone(shared),
                    Arc::clone(&plugin.package),
                ));
            }
        }
    }
    shared.changed();
}

/// Applies the index that was just read, if it is new, and counts the downloads.
async fn after_refresh(shared: &Arc<Shared>, is_new: bool) {
    if is_new {
        let _operation = shared.operation.lock().await;
        apply(shared).await;
    }
    // Only for information, so the catalogue works without it.
    match shared.catalog.refresh_downloads().await {
        Ok(true) => shared.changed(),
        Ok(false) => {}
        Err(error) => tracing::debug!(%error, "the downloads were not counted"),
    }
}

async fn refresh_regularly(shared: Arc<Shared>) {
    while shared.catalog.is_open() {
        match shared.catalog.refresh().await {
            Ok(is_new) => after_refresh(&shared, is_new).await,
            Err(error) => tracing::warn!(%error, "the catalogue was not read"),
        }
        tokio::time::sleep(CATALOG_PERIOD).await;
    }
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> HostError {
    let path = path.to_owned();
    |source| HostError::Io { path, source }
}

fn remove_folder(path: &Path) -> Result<(), HostError> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(at(path)(error)),
        _ => Ok(()),
    }
}
