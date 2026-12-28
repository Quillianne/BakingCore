//! The part of the host that the app drives.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use bakingcore::Core;
use bakingcore_api::{
    manifest::{Manifest, PageKind},
    names::Name,
    rpc::{Role, SuggestedPc},
};
use serde_json::Value;
use tokio::{net::TcpListener, sync::watch, task::JoinHandle};

use crate::{
    package::{Package, PackageError},
    process::Supervisor,
    resolve::resolve,
    server,
    shared::{Identity, Plugin, Shared, Status, new_token},
    store::{Registry, StoreError},
};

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
}

impl HostOptions {
    pub fn new(data_folder: impl Into<PathBuf>) -> Self {
        Self {
            data_folder: data_folder.into(),
            port: DEFAULT_PORT,
            node: "node".into(),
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
    Store(#[from] StoreError),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{0} contains a link to another place, which a plugin cannot have")]
    Link(PathBuf),
    #[error("there is no plugin {0}")]
    UnknownPlugin(Name),
    #[error("{from} is now called {to}, which makes it another plugin")]
    Renamed { from: Name, to: Name },
    #[error("{plugin} has no {} named `{page}`", match .kind { PageKind::Panel => "panel", PageKind::Scene => "scene" })]
    UnknownPage {
        plugin: Name,
        page: String,
        kind: PageKind,
    },
}

/// A plugin, as shown to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginInfo {
    pub manifest: Manifest,
    pub folder: PathBuf,
    pub enabled: bool,
    pub status: Status,
    /// What does not work, without preventing the rest.
    pub problems: Vec<String>,
}

/// Runs plugins until it is stopped or dropped.
pub struct Host {
    shared: Arc<Shared>,
    server: JoinHandle<()>,
    /// Held while plugins change, so that two changes never mix.
    operation: tokio::sync::Mutex<()>,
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

        let shared = Arc::new(Shared::new(
            core,
            registry,
            options.data_folder,
            options.node,
            port,
        ));
        let router = server::router(Arc::clone(&shared));
        let server = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::error!(%error, "the local server stopped");
            }
        });
        let host = Self {
            shared,
            server,
            operation: tokio::sync::Mutex::default(),
        };
        host.load_installed()?;
        host.apply().await;
        Ok(host)
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    pub fn plugins(&self) -> Vec<PluginInfo> {
        let resolution = self.shared.resolution.borrow().clone();
        let state = self.shared.lock();
        state
            .order
            .iter()
            .filter_map(|id| Some((id, state.plugins.get(id)?)))
            .map(|(id, plugin)| PluginInfo {
                manifest: plugin.package.manifest.clone(),
                folder: plugin.package.folder.clone(),
                enabled: plugin.enabled,
                status: plugin.status.clone(),
                problems: resolution.problems.get(id).cloned().unwrap_or_default(),
            })
            .collect()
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

    /// Wakes up each time [`plugins`](Self::plugins) or
    /// [`suggested_pcs`](Self::suggested_pcs) has something new to say.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.shared.changes.subscribe()
    }

    /// Copies a plugin into the app and enables it. Replaces the version already
    /// installed, if any, and keeps its data.
    pub async fn install(&self, folder: &Path) -> Result<Name, HostError> {
        let _operation = self.operation.lock().await;
        let id = Package::load(folder)?.manifest.id;
        let plugins = self.plugins_folder();
        let target = plugins.join(id.as_str());
        // No plugin can have this name, since it has no dot inside.
        let temporary = plugins.join(".incoming");

        remove_folder(&temporary)?;
        copy_folder(folder, &temporary)?;
        // Checks the copy, which is what will run.
        Package::load(&temporary)?;

        // Windows does not let go of the files of a running program.
        self.stop_process(&id).await;
        remove_folder(&target)?;
        fs::rename(&temporary, &target).map_err(at(&target))?;
        self.shared.registry.set_enabled(&id, true)?;
        self.insert(Package::load(&target)?, true);
        self.apply().await;
        self.reload_pages(&id);
        Ok(id)
    }

    /// Uses a plugin from the folder where it is being written, without keeping
    /// it for the next launch.
    pub async fn load_from(&self, folder: &Path) -> Result<Name, HostError> {
        let _operation = self.operation.lock().await;
        let package = Package::load(folder)?;
        let id = package.manifest.id.clone();
        self.stop_process(&id).await;
        self.insert(package, true);
        self.apply().await;
        Ok(id)
    }

    /// Reads a plugin again and restarts it. If its files hold a mistake, the
    /// version already loaded goes on.
    pub async fn reload(&self, plugin: &Name) -> Result<(), HostError> {
        let _operation = self.operation.lock().await;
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
        let enabled = self.is_enabled(plugin);
        self.stop_process(plugin).await;
        self.insert(package, enabled);
        self.apply().await;
        self.reload_pages(plugin);
        Ok(())
    }

    /// Turns a plugin on or off. Turning on a plugin that failed starts it
    /// again.
    pub async fn set_enabled(&self, plugin: &Name, enabled: bool) -> Result<(), HostError> {
        let _operation = self.operation.lock().await;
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
        let _operation = self.operation.lock().await;
        self.require(plugin)?;
        self.stop_process(plugin).await;
        {
            let mut state = self.shared.lock();
            state.plugins.remove(plugin);
            state.order.retain(|other| other != plugin);
            state.forget_tokens(plugin);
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
        let file = self.page_file(plugin, page, PageKind::Panel)?;
        let known = self.shared.lock().panel_token(plugin, page);
        let token = known.unwrap_or_else(|| {
            self.shared.issue_token(Identity {
                plugin: plugin.clone(),
                role: Role::Panel,
                page: Some(page.into()),
            })
        });
        Ok(self.page_url(plugin, &file, &token))
    }

    /// The address of a scene for OBS, which stays the same.
    pub fn scene_url(&self, plugin: &Name, page: &str) -> Result<String, HostError> {
        let file = self.page_file(plugin, page, PageKind::Scene)?;
        let token = match self.shared.registry.scene_token(plugin, page)? {
            Some(token) => token,
            None => {
                let token = new_token();
                self.shared.registry.set_scene_token(plugin, page, &token)?;
                token
            }
        };
        Ok(self.page_url(plugin, &file, &token))
    }

    /// Gives a scene a new address, for when the old one was seen on stream.
    pub fn renew_scene_url(&self, plugin: &Name, page: &str) -> Result<String, HostError> {
        self.page_file(plugin, page, PageKind::Scene)?;
        self.shared
            .registry
            .set_scene_token(plugin, page, &new_token())?;
        self.shared.close_sessions(|identity| {
            identity.role == Role::Scene
                && identity.plugin == *plugin
                && identity.page.as_deref() == Some(page)
        });
        self.scene_url(plugin, page)
    }

    /// Stops every plugin, giving them time to save their work.
    pub async fn stop(self) {
        let _operation = self.operation.lock().await;
        let supervisors: Vec<_> = {
            let mut state = self.shared.lock();
            let plugins = state.plugins.values_mut();
            plugins.filter_map(|p| p.supervisor.take()).collect()
        };
        futures_util::future::join_all(supervisors.into_iter().map(Supervisor::stop)).await;
    }

    fn plugins_folder(&self) -> PathBuf {
        self.shared.data_folder.join("plugins")
    }

    fn load_installed(&self) -> Result<(), HostError> {
        for (id, enabled) in self.shared.registry.plugins()? {
            let Ok(id) = id.parse::<Name>() else { continue };
            match Package::load(&self.plugins_folder().join(id.as_str())) {
                Ok(package) if package.manifest.id == id => self.insert(package, enabled),
                Ok(_) => tracing::error!(plugin = %id, "its folder holds another plugin"),
                // One damaged plugin must not prevent the others from starting.
                Err(error) => tracing::error!(plugin = %id, %error, "the plugin cannot be read"),
            }
        }
        Ok(())
    }

    fn insert(&self, package: Package, enabled: bool) {
        let id = package.manifest.id.clone();
        let mut state = self.shared.lock();
        if !state.order.contains(&id) {
            state.order.push(id.clone());
        }
        let package = Arc::new(package);
        match state.plugins.get_mut(&id) {
            Some(plugin) => {
                plugin.package = package;
                plugin.enabled = enabled;
            }
            None => {
                let plugin = Plugin {
                    package,
                    enabled,
                    status: Status::Disabled,
                    ready: watch::Sender::default(),
                    supervisor: None,
                };
                state.plugins.insert(id, plugin);
            }
        }
    }

    /// Starts and stops plugins so that reality matches what is asked.
    async fn apply(&self) {
        let enabled: Vec<_> = {
            let state = self.shared.lock();
            let plugins = state.order.iter().filter_map(|id| state.plugins.get(id));
            plugins
                .filter(|plugin| plugin.enabled)
                .map(|plugin| Arc::clone(&plugin.package))
                .collect()
        };
        let resolution = Arc::new(resolve(&enabled));

        let mut to_stop = Vec::new();
        let mut inactive = Vec::new();
        {
            let mut state = self.shared.lock();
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
        self.shared
            .close_sessions(|identity| inactive.contains(&identity.plugin));

        self.shared.resolution.send_replace(Arc::clone(&resolution));
        self.shared.forget_orphan_data();
        {
            let mut state = self.shared.lock();
            for (id, plugin) in &mut state.plugins {
                let runs = plugin.enabled
                    && plugin.package.manifest.logic.is_some()
                    && !resolution.blocked.contains_key(id);
                if runs && plugin.supervisor.is_none() {
                    plugin.status = Status::Starting;
                    plugin.supervisor = Some(Supervisor::start(
                        Arc::clone(&self.shared),
                        Arc::clone(&plugin.package),
                    ));
                }
            }
        }
        self.shared.changed();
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

    fn is_enabled(&self, plugin: &Name) -> bool {
        let state = self.shared.lock();
        state.plugins.get(plugin).is_some_and(|p| p.enabled)
    }

    fn page_file(&self, plugin: &Name, page: &str, kind: PageKind) -> Result<String, HostError> {
        self.require(plugin)?;
        let state = self.shared.lock();
        state
            .plugins
            .get(plugin)
            .and_then(|plugin| plugin.package.manifest.pages.get(page))
            .filter(|page| page.kind == kind)
            .map(|page| page.file.to_string())
            .ok_or_else(|| HostError::UnknownPage {
                plugin: plugin.clone(),
                page: page.into(),
                kind,
            })
    }

    /// The token comes after `#`, so the browser never sends it to a server.
    fn page_url(&self, plugin: &Name, file: &str, token: &str) -> String {
        let port = self.shared.port;
        format!("http://127.0.0.1:{port}/plugins/{plugin}/{file}#token={token}")
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.server.abort();
        // Supervisors hold what is shared, so they have to go first.
        for plugin in self.shared.lock().plugins.values_mut() {
            plugin.supervisor = None;
        }
        self.shared.close_sessions(|_| true);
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

fn copy_folder(from: &Path, to: &Path) -> Result<(), HostError> {
    fs::create_dir_all(to).map_err(at(to))?;
    for entry in fs::read_dir(from).map_err(at(from))? {
        let entry = entry.map_err(at(from))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().map_err(at(&source))?;
        if kind.is_symlink() {
            return Err(HostError::Link(source));
        } else if kind.is_dir() {
            copy_folder(&source, &target)?;
        } else {
            fs::copy(&source, &target).map_err(at(&source))?;
        }
    }
    Ok(())
}
