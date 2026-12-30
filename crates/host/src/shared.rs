//! What the parts of the host know in common.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use bakingcore::{Core, model::SourceId};
use bakingcore_api::{
    manifest::PageKind,
    names::{ContractId, ContractVersion, ItemId, Name},
    rpc::{Role, RpcError, SuggestedPc, code},
};
use serde_json::Value;
use tokio::sync::{broadcast, watch};

use crate::{
    accounts::Account,
    catalog::Catalog,
    package::{LoadedContract, Package},
    process::Supervisor,
    resolve::Resolution,
    secrets::Secrets,
    session::Session,
    shortcuts::ShortcutId,
    store::{Registry, Storage},
};

/// What a plugin is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Disabled,
    /// It is enabled, but something it needs is not there.
    Blocked(crate::Block),
    Starting,
    Running,
    /// It stopped by itself and will be started again.
    Restarting {
        reason: String,
    },
    /// It stopped too many times in a row, and waits for the user.
    Failed {
        reason: String,
    },
}

pub(crate) struct Shared {
    pub(crate) core: Core,
    pub(crate) registry: Registry,
    pub(crate) catalog: Catalog,
    pub(crate) storage: Storage,
    pub(crate) secrets: Secrets,
    /// Those of the simulator count too, to try plugins.
    pub(crate) simulated_accounts: bool,
    pub(crate) data_folder: PathBuf,
    pub(crate) node: PathBuf,
    pub(crate) port: u16,
    pub(crate) resolution: watch::Sender<Arc<Resolution>>,
    /// Counts changes to the list of plugins or to their status.
    pub(crate) changes: watch::Sender<u64>,
    pub(crate) presses: broadcast::Sender<ShortcutId>,
    /// Panels that plugins want to show.
    pub(crate) openings: broadcast::Sender<(Name, String)>,
    /// Held while plugins change, so that two changes never mix.
    pub(crate) operation: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) plugins: BTreeMap<Name, Plugin>,
    /// Priority in case of conflict.
    pub(crate) order: Vec<Name>,
    pub(crate) sessions: Vec<Arc<Session>>,
    /// How many times a plugin was loaded, all plugins together.
    pub(crate) loads: u64,
    /// Those of processes and panels, which last until the app closes.
    tokens: HashMap<String, Identity>,
    /// Other PCs that plugins found, until their process ends.
    pub(crate) suggested_pcs: BTreeMap<Name, Vec<SuggestedPc>>,
    /// The last account that each plugin asked the user about.
    pub(crate) proposed_accounts: BTreeMap<Name, Account>,
    /// Those whose keys the app listens to.
    pub(crate) working_shortcuts: BTreeSet<ShortcutId>,
    /// The functions that delete the variants of a scene, by plugin and page.
    pub(crate) removers: BTreeMap<(Name, String), ItemId>,
    data: HashMap<ItemId, watch::Sender<Option<Arc<Value>>>>,
}

pub(crate) struct Plugin {
    pub(crate) package: Arc<Package>,
    pub(crate) enabled: bool,
    /// It comes from the catalogue.
    pub(crate) reviewed: bool,
    pub(crate) status: Status,
    /// The process, once it said that it is ready.
    pub(crate) ready: watch::Sender<Option<Arc<Session>>>,
    pub(crate) supervisor: Option<Supervisor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) plugin: Name,
    pub(crate) role: Role,
    /// For a panel or a scene.
    pub(crate) page: Option<String>,
    /// For a scene that has several.
    pub(crate) variant: Option<String>,
    pub(crate) link: Opened,
    /// The game that it takes for the active one, if not the real one.
    pub(crate) source: Option<SourceId>,
}

/// What a page was opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opened {
    /// The `id` of a link of a scene, or the main one. Also for everything that
    /// is not a scene.
    Link(Option<i64>),
    /// The window above the game.
    InGame,
}

impl Shared {
    pub(crate) fn new(
        core: Core,
        registry: Registry,
        catalog: Catalog,
        secrets: Secrets,
        data_folder: PathBuf,
        node: PathBuf,
        port: u16,
    ) -> Self {
        Self {
            core,
            registry,
            catalog,
            storage: Storage::new(data_folder.join("storage")),
            secrets,
            simulated_accounts: false,
            data_folder,
            node,
            port,
            resolution: watch::Sender::default(),
            changes: watch::Sender::default(),
            presses: broadcast::Sender::new(32),
            openings: broadcast::Sender::new(8),
            operation: tokio::sync::Mutex::default(),
            state: Mutex::default(),
        }
    }

    /// The content stays coherent even if a thread panicked while holding it.
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn changed(&self) {
        self.changes.send_modify(|count| *count += 1);
    }

    pub(crate) fn set_status(&self, plugin: &Name, status: Status) {
        if let Some(plugin) = self.lock().plugins.get_mut(plugin) {
            plugin.status = status;
        }
        self.changed();
    }

    pub(crate) fn issue_token(&self, identity: Identity) -> String {
        let token = new_token();
        self.lock().tokens.insert(token.clone(), identity);
        token
    }

    pub(crate) fn revoke_token(&self, token: &str) {
        self.lock().tokens.remove(token);
    }

    /// Who a token belongs to, provided their plugin is active.
    pub(crate) fn identify(&self, token: &str) -> Option<Identity> {
        let known = self.lock().tokens.get(token).cloned();
        let identity = known.or_else(|| {
            let (plugin, link) = self.registry.scene(token).ok()??;
            Some(Identity {
                plugin: plugin.parse().ok()?,
                role: Role::Scene,
                page: Some(link.page),
                variant: link.variant,
                link: Opened::Link(link.id),
                source: link.source,
            })
        })?;

        let state = self.lock();
        let plugin = state.plugins.get(&identity.plugin)?;
        if matches!(plugin.status, Status::Disabled | Status::Blocked(_)) {
            return None;
        }
        // An update may have removed the page or changed its kind.
        if let Some(page) = &identity.page {
            let kind = plugin.package.manifest.pages.get(page)?.kind;
            let expected = match identity.role {
                Role::Scene => PageKind::Scene,
                _ => PageKind::Panel,
            };
            (kind == expected).then_some(())?;
        }
        Some(identity)
    }

    /// Finds who provides a contract, for a plugin whose manifest mentions it.
    /// With `on_behalf_of`, that other plugin must mention it instead.
    pub(crate) fn provider(
        &self,
        caller: &Name,
        on_behalf_of: Option<&Name>,
        contract: &ContractId,
    ) -> Result<Option<(Name, Arc<LoadedContract>)>, RpcError> {
        if let Some(other) = on_behalf_of
            && !self.hosts_elements_of(caller, other)
        {
            return Err(RpcError::new(
                code::FORBIDDEN,
                format!("{other} extends nothing that {caller} provides"),
            ));
        }
        let plugin = on_behalf_of.unwrap_or(caller);
        let declared = self.lock().plugins.get(plugin).is_some_and(|plugin| {
            let package = &plugin.package;
            let uses = package.manifest.uses.get(&contract.name);
            uses.is_some_and(|used| used.version.major == contract.major)
                || package
                    .contracts
                    .iter()
                    .any(|c| c.contract.id() == *contract)
        });
        if !declared {
            return Err(RpcError::new(
                code::UNKNOWN_ITEM,
                format!("the manifest of {plugin} does not mention {contract}"),
            ));
        }
        Ok(self.resolution.borrow().providers.get(contract).cloned())
    }

    /// The contract of a function that a plugin provides itself.
    pub(crate) fn provided_by(
        &self,
        plugin: &Name,
        function: &ItemId,
    ) -> Result<Arc<LoadedContract>, RpcError> {
        let resolution = self.resolution.borrow();
        resolution
            .providers
            .get(&function.contract)
            .filter(|(provider, contract)| {
                provider == plugin && contract.contract.functions.contains_key(&function.item)
            })
            .map(|(_, contract)| Arc::clone(contract))
            .ok_or_else(|| {
                RpcError::new(
                    code::UNKNOWN_ITEM,
                    format!("{plugin} does not provide the function {function}"),
                )
            })
    }

    /// The version of a contract that a plugin was made for.
    pub(crate) fn version_known_to(
        &self,
        plugin: &Name,
        contract: &ContractId,
    ) -> Result<ContractVersion, RpcError> {
        let state = self.lock();
        let package = state.plugins.get(plugin).map(|plugin| &plugin.package);
        let version = package.and_then(|package| {
            let used = package.manifest.uses.get(&contract.name);
            let used = used.map(|used| used.version);
            used.filter(|version| version.major == contract.major)
                .or_else(|| {
                    let mut own = package.contracts.iter();
                    let own = own.find(|own| own.contract.id() == *contract)?;
                    Some(own.contract.version)
                })
        });
        version.ok_or_else(|| {
            RpcError::new(
                code::UNKNOWN_ITEM,
                format!("the manifest of {plugin} does not mention {contract}"),
            )
        })
    }

    /// Has the app show a panel, if the user is looking at it.
    pub(crate) fn open_page(&self, plugin: &Name, page: &str) -> Result<(), RpcError> {
        let is_panel = self.lock().plugins.get(plugin).is_some_and(|plugin| {
            let page = plugin.package.manifest.pages.get(page);
            page.is_some_and(|page| page.kind == PageKind::Panel)
        });
        if !is_panel {
            return Err(RpcError::new(
                code::UNKNOWN_ITEM,
                format!("{plugin} has no panel named `{page}`"),
            ));
        }
        let _ = self.openings.send((plugin.clone(), page.into()));
        Ok(())
    }

    /// Whether a plugin added something to a place that `host` opened.
    fn hosts_elements_of(&self, host: &Name, plugin: &Name) -> bool {
        let resolution = self.resolution.borrow();
        resolution.extensions.iter().any(|(point, entries)| {
            let provider = resolution.providers.get(&point.contract);
            provider.is_some_and(|(provider, _)| provider == host)
                && entries.iter().any(|entry| entry.plugin == *plugin)
        })
    }

    /// The last value of an item, and those to come.
    pub(crate) fn data<T>(
        &self,
        item: &ItemId,
        action: impl FnOnce(&watch::Sender<Option<Arc<Value>>>) -> T,
    ) -> T {
        action(self.lock().data.entry(item.clone()).or_default())
    }

    /// Forgets the values of contracts that nobody provides any more.
    pub(crate) fn forget_orphan_data(&self) {
        let resolution = self.resolution.borrow().clone();
        for (item, value) in &self.lock().data {
            if !resolution.providers.contains_key(&item.contract) {
                value.send_replace(None);
            }
        }
    }

    pub(crate) fn close_sessions(&self, which: impl Fn(&Identity) -> bool) {
        for session in &self.lock().sessions {
            if which(&session.identity) {
                session.close();
            }
        }
    }
}

impl State {
    pub(crate) fn forget_tokens(&mut self, plugin: &Name) {
        self.tokens.retain(|_, identity| identity.plugin != *plugin);
    }

    /// The token already given to a page, so that its address stays the same.
    pub(crate) fn token_of(&self, identity: &Identity) -> Option<String> {
        self.tokens
            .iter()
            .find(|(_, known)| *known == identity)
            .map(|(token, _)| token.clone())
    }
}

/// 256 random bits, impossible to guess.
pub(crate) fn new_token() -> String {
    let mut bytes = [0_u8; 32];
    // Without randomness the server would be open to anyone: better to stop.
    getrandom::fill(&mut bytes).expect("the system gives no random numbers");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
