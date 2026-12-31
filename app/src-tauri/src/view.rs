//! What the interface receives.

use std::collections::BTreeMap;

use bakingcore::model::{GameEvent, GameState, SourceId, SourceInfo};
use bakingcore_api::manifest::{Manifest, PageKind, Use};
use bakingcore_api::names::Name;
use bakingcore_api::text::Text;
use bakingcore_host::{
    Account, Accounts, Block, Host, Offer, Plan, PluginInfo, SceneLink, Status, index::Release,
};
use serde::{Deserialize, Serialize};

use crate::{
    game::Installation,
    in_game::{InGame, InGameSettings, SceneId},
    journal::Entry,
    pcs::{NearbyPc, Pcs},
    problem::Problem,
    settings::Settings,
    update::UpdateView,
};

/// Everything the interface shows when it opens.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub version: String,
    pub system: String,
    /// Why there are no plugins, if the app could not start.
    pub problem: Option<Problem>,
    pub settings: Settings,
    pub games: Vec<GameView>,
    /// The games that can be followed, here and on other PCs.
    pub sources: Vec<SourceInfo>,
    /// Absent if the app could not start.
    pub pcs: Option<Pcs>,
    /// The window that shows a scene above the game.
    pub in_game: InGame,
    pub simulation: Option<Simulation>,
    /// Matches that can be simulated.
    pub scenarios: Vec<String>,
    pub plugins: Vec<PluginView>,
    pub catalog: CatalogView,
    pub accounts: AccountsView,
    pub journal: Vec<Entry>,
    pub update: UpdateView,
}

/// The state of one of the games.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    pub source: String,
    pub state: GameState,
}

/// What happened in one of the games.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct EventView {
    pub source: String,
    pub event: GameEvent,
}

/// What changes afterwards.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum News {
    Game(GameView),
    Event(EventView),
    Plugins(Vec<PluginView>),
    Catalog(CatalogView),
    Accounts(AccountsView),
    Sources(Vec<SourceInfo>),
    Pcs(Option<Pcs>),
    /// PCs found on the network during a search.
    Nearby(Vec<NearbyPc>),
    InGame(InGame),
    /// The menu above the game can change these too.
    InGameSettings(InGameSettings),
    Journal(Vec<Entry>),
    Update(UpdateView),
    Installations(Vec<Installation>),
    /// A page saved a file in the downloads folder, or failed to.
    Downloaded(bool),
    /// The browser did not open for a link of a page.
    LinkFailed,
    /// A plugin wants to show one of its panels.
    OpenPanel(PanelId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PanelId {
    #[cfg_attr(test, ts(type = "string"))]
    pub plugin: Name,
    pub page: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Simulation {
    pub scenario: String,
    pub speed: f64,
}

/// The plugins that someone reviewed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    /// There is a catalogue to read.
    pub open: bool,
    /// What works on this computer. Absent if it was never read.
    pub offers: Option<Vec<OfferView>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub details: PluginDetails,
    /// Where its source code is.
    pub repository: String,
    /// Of all its versions, updates included. Absent if it is not known.
    pub downloads: Option<u64>,
    /// Digest of its picture, which `plugin_cover` gives. Absent if it has none.
    pub cover: Option<String>,
}

/// The game accounts that the user plays with.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AccountsView {
    pub mine: Vec<AccountView>,
    /// The user said that these are of someone else.
    pub removed: Vec<AccountView>,
    /// What plugins ask the user to confirm.
    pub proposed: Vec<AccountProposalView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    /// `Platform|Uid`, as the game writes it.
    pub id: String,
    /// Absent until it is known.
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AccountProposalView {
    pub plugin: String,
    pub account: AccountView,
}

impl From<Account> for AccountView {
    fn from(Account { id, name }: Account) -> Self {
        Self { id, name }
    }
}

impl From<Accounts> for AccountsView {
    fn from(accounts: Accounts) -> Self {
        let views = |list: Vec<Account>| list.into_iter().map(AccountView::from).collect();
        let proposed = accounts.proposed.into_iter();
        Self {
            mine: views(accounts.mine),
            removed: views(accounts.removed),
            proposed: proposed
                .map(|proposal| AccountProposalView {
                    plugin: proposal.plugin.to_string(),
                    account: proposal.account.into(),
                })
                .collect(),
        }
    }
}

/// What installing or updating a plugin will do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlanView {
    /// The plugin that was asked for, then those it needs.
    pub install: Vec<StepView>,
    /// Installed plugins to turn on.
    pub enable: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub details: PluginDetails,
    /// The version it takes the place of.
    pub replaces: Option<String>,
}

/// A plugin in a file or a folder, to show before it is installed.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChosenView {
    pub details: PluginDetails,
    pub reviewed: bool,
}

/// A plugin, installed or about to be.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PluginDetails {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    /// What it says it uses on the computer, and why.
    pub access: Vec<Access>,
    /// It has a program of its own, and not only pages.
    pub has_process: bool,
    pub pages: Vec<PageView>,
    /// Contracts it needs.
    pub uses: Vec<UseView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub what: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct UseView {
    pub contract: String,
    pub version: String,
    pub optional: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub name: String,
    #[cfg_attr(test, ts(type = "string | Record<string, string>"))]
    pub title: Text,
    pub kind: PageKindView,
    /// What the user made of a scene, in an editor for example. These are what
    /// to offer for OBS, rather than the scene itself.
    pub variants: Vec<VariantView>,
    /// The links that the user added to a scene, and the main ones that follow a
    /// game of their own.
    pub links: Vec<LinkView>,
    /// Without variants, there is nothing to offer.
    pub only_variants: bool,
    /// The user can delete its variants from the app.
    pub removable: bool,
    /// The panel where the user edits this scene.
    pub editor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VariantView {
    pub id: String,
    pub title: String,
}

/// An address that shows a scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    /// The main link of a scene has none.
    pub id: Option<i64>,
    pub variant: Option<String>,
    /// Empty for the main link.
    pub name: String,
    /// The game that it follows, or else the main one.
    pub source: Option<String>,
}

impl LinkView {
    /// The same for the host, whatever scene the link says.
    pub fn of(self, scene: SceneId) -> SceneLink {
        SceneLink {
            page: scene.page,
            variant: scene.variant,
            id: self.id,
            name: self.name,
            source: self.source.map(SourceId),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum PageKindView {
    Panel,
    Settings,
    Scene,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PluginView {
    pub details: PluginDetails,
    pub enabled: bool,
    /// It comes from the catalogue. If not, nobody reviewed it.
    pub reviewed: bool,
    /// The newer version that the catalogue offers.
    pub update: Option<String>,
    pub status: StatusView,
    /// What does not work, without preventing the rest.
    pub problems: Vec<String>,
    pub shortcuts: Vec<ShortcutView>,
}

/// A shortcut that works whichever window is in front.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ShortcutView {
    pub name: String,
    #[cfg_attr(test, ts(type = "string | Record<string, string>"))]
    pub title: Text,
    /// Absent if the user wants none.
    pub keys: Option<String>,
    /// The app listens to these keys. It cannot if something else uses them.
    pub works: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StatusView {
    Disabled,
    /// It needs a contract that no active plugin provides.
    Missing {
        contract: String,
        version: String,
    },
    /// Another plugin already provides the same contract.
    Conflict {
        contract: String,
        with: String,
    },
    /// It has no program for this system.
    WrongSystem,
    /// The catalogue withdrew this version. The reason is for the user.
    Revoked {
        reason: String,
    },
    Starting,
    Running,
    Restarting {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

impl From<&Host> for CatalogView {
    fn from(host: &Host) -> Self {
        Self {
            open: host.has_catalog(),
            offers: host
                .offers()
                .map(|offers| offers.into_iter().map(OfferView::from).collect()),
        }
    }
}

impl From<Offer> for OfferView {
    fn from(offer: Offer) -> Self {
        Self {
            details: PluginDetails::of_release(&offer.plugin, &offer.release),
            repository: offer.repository,
            downloads: offer.downloads,
            cover: offer.cover.map(|cover| cover.sha256),
        }
    }
}

impl From<&Plan> for PlanView {
    fn from(plan: &Plan) -> Self {
        let steps = plan.install.iter().map(|step| StepView {
            details: PluginDetails::of_release(&step.plugin, &step.release),
            replaces: step.replaces.as_ref().map(ToString::to_string),
        });
        Self {
            install: steps.collect(),
            enable: plan.enable.iter().map(ToString::to_string).collect(),
        }
    }
}

fn accesses(access: &BTreeMap<String, String>) -> Vec<Access> {
    let access = access.iter();
    access
        .map(|(what, why)| Access {
            what: what.clone(),
            why: why.clone(),
        })
        .collect()
}

fn uses(uses: &BTreeMap<Name, Use>) -> Vec<UseView> {
    let uses = uses.iter();
    uses.map(|(contract, used)| UseView {
        contract: contract.to_string(),
        version: used.version.to_string(),
        optional: used.optional,
    })
    .collect()
}

impl PluginDetails {
    /// A release of the catalogue does not list the pages.
    fn of_release(id: &Name, release: &Release) -> Self {
        Self {
            id: id.to_string(),
            name: release.name.clone(),
            version: release.version.to_string(),
            description: release.description.clone(),
            author: release.author.clone(),
            license: release.license.clone(),
            access: accesses(&release.access),
            has_process: release.process,
            pages: Vec::new(),
            uses: uses(&release.uses),
        }
    }
}

impl From<&Manifest> for PluginDetails {
    fn from(manifest: &Manifest) -> Self {
        Self {
            id: manifest.id.to_string(),
            name: manifest.name.clone(),
            version: manifest.version.to_string(),
            description: manifest.description.clone(),
            author: manifest.author.clone(),
            license: manifest.license.clone(),
            access: accesses(&manifest.access),
            has_process: manifest.logic.is_some(),
            pages: manifest
                .pages
                .iter()
                .map(|(name, page)| PageView {
                    name: name.clone(),
                    title: page.title.clone(),
                    kind: match page.kind {
                        PageKind::Panel => PageKindView::Panel,
                        PageKind::Settings => PageKindView::Settings,
                        PageKind::Scene => PageKindView::Scene,
                    },
                    variants: Vec::new(),
                    links: Vec::new(),
                    only_variants: page.only_variants,
                    removable: false,
                    editor: page.editor.clone(),
                })
                .collect(),
            uses: uses(&manifest.uses),
        }
    }
}

impl From<PluginInfo> for PluginView {
    fn from(mut plugin: PluginInfo) -> Self {
        let mut details = PluginDetails::from(&plugin.manifest);
        for page in &mut details.pages {
            let variants = plugin.variants.remove(&page.name).unwrap_or_default();
            page.variants = variants
                .into_iter()
                .map(|variant| VariantView {
                    id: variant.id,
                    title: variant.title,
                })
                .collect();
            page.removable = plugin.removable.contains(&page.name);
            let links = plugin.links.extract_if(.., |link| link.page == page.name);
            page.links = links
                .map(|link| LinkView {
                    id: link.id,
                    variant: link.variant,
                    name: link.name,
                    source: link.source.map(|source| source.0),
                })
                .collect();
        }
        Self {
            details,
            enabled: plugin.enabled,
            reviewed: plugin.reviewed,
            update: plugin.update.map(|version| version.to_string()),
            status: plugin.status.into(),
            problems: plugin.problems,
            shortcuts: plugin
                .shortcuts
                .into_iter()
                .map(|shortcut| ShortcutView {
                    // The manifest has it in every language.
                    title: match plugin.manifest.shortcuts.get(&shortcut.name) {
                        Some(written) => written.title.clone(),
                        None => shortcut.title.as_str().into(),
                    },
                    name: shortcut.name,
                    keys: shortcut.keys.map(String::from),
                    works: shortcut.works,
                })
                .collect(),
        }
    }
}

impl From<Status> for StatusView {
    fn from(status: Status) -> Self {
        match status {
            Status::Disabled => Self::Disabled,
            Status::Blocked(Block::Missing { contract, wanted }) => Self::Missing {
                contract: contract.to_string(),
                version: wanted.to_string(),
            },
            Status::Blocked(Block::Conflict { contract, with }) => Self::Conflict {
                contract: contract.to_string(),
                with: with.to_string(),
            },
            Status::Blocked(Block::WrongSystem) => Self::WrongSystem,
            Status::Blocked(Block::Revoked { reason }) => Self::Revoked { reason },
            Status::Starting => Self::Starting,
            Status::Running => Self::Running,
            Status::Restarting { reason } => Self::Restarting { reason },
            Status::Failed { reason } => Self::Failed { reason },
        }
    }
}
