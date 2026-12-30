//! Runs plugins, and connects them to the game and to each other.

mod accounts;
mod catalog;
mod host;
mod links;
mod package;
mod pages;
mod plan;
mod process;
mod resolve;
mod secrets;
mod server;
mod session;
mod shared;
mod shortcuts;
mod store;

pub use accounts::{Account, AccountProposal, Accounts};
pub use bakingcore_catalog::{archive::ArchiveError, index, presentation};
pub use catalog::{Catalog, CatalogError, CatalogSource};
pub use host::{DEFAULT_PORT, Host, HostError, HostOptions, Offer, PluginInfo};
pub use links::SceneLink;
pub use package::{LoadedContract, Package, PackageError, PackageFile};
pub use plan::{Plan, PlanError, Step};
#[cfg(target_os = "linux")]
pub use process::leave_app_image;
pub use resolve::Block;
pub use secrets::KeyStore;
pub use shared::Status;
pub use shortcuts::ShortcutId;
pub use store::StoreError;
