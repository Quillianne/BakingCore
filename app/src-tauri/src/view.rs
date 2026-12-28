//! What the interface receives.

use bakingcore::model::{GameEvent, GameState, SourceInfo};
use bakingcore_api::manifest::{Manifest, PageKind};
use bakingcore_host::{Block, Package, PluginInfo, Status};
use serde::{Deserialize, Serialize};

use crate::{
    journal::Entry,
    pcs::{NearbyPc, Pcs},
    problem::Problem,
    settings::Settings,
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
    pub game: GameState,
    /// The games that can be followed, here and on other PCs.
    pub sources: Vec<SourceInfo>,
    /// Absent if the app could not start.
    pub pcs: Option<Pcs>,
    pub simulation: Option<Simulation>,
    /// Matches that can be simulated.
    pub scenarios: Vec<String>,
    pub plugins: Vec<PluginView>,
    pub journal: Vec<Entry>,
}

/// What changes afterwards.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum News {
    Game(GameState),
    Event(GameEvent),
    Plugins(Vec<PluginView>),
    Sources(Vec<SourceInfo>),
    Pcs(Option<Pcs>),
    /// PCs found on the network during a search.
    Nearby(Vec<NearbyPc>),
    Journal(Vec<Entry>),
    /// A page saved a file in the downloads folder, or failed to.
    Downloaded(bool),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Simulation {
    pub scenario: String,
    pub speed: f64,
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
    pub title: String,
    pub kind: PageKindView,
    /// What the user made of a scene, in an editor for example. These are what
    /// to offer for OBS, rather than the scene itself.
    pub variants: Vec<VariantView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VariantView {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum PageKindView {
    Panel,
    Scene,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PluginView {
    pub details: PluginDetails,
    pub enabled: bool,
    pub status: StatusView,
    /// What does not work, without preventing the rest.
    pub problems: Vec<String>,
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

impl From<&Package> for PluginDetails {
    fn from(package: &Package) -> Self {
        Self::from(&package.manifest)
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
            access: manifest
                .access
                .iter()
                .map(|(what, why)| Access {
                    what: what.clone(),
                    why: why.clone(),
                })
                .collect(),
            has_process: manifest.logic.is_some(),
            pages: manifest
                .pages
                .iter()
                .map(|(name, page)| PageView {
                    name: name.clone(),
                    title: page.title.clone(),
                    kind: match page.kind {
                        PageKind::Panel => PageKindView::Panel,
                        PageKind::Scene => PageKindView::Scene,
                    },
                    variants: Vec::new(),
                })
                .collect(),
            uses: manifest
                .uses
                .iter()
                .map(|(contract, used)| UseView {
                    contract: contract.to_string(),
                    version: used.version.to_string(),
                    optional: used.optional,
                })
                .collect(),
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
        }
        Self {
            details,
            enabled: plugin.enabled,
            status: plugin.status.into(),
            problems: plugin.problems,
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
