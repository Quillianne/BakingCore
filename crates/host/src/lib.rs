//! Runs plugins, and connects them to the game and to each other.

mod package;
mod resolve;
mod store;

pub use package::{LoadedContract, Package, PackageError};
pub use resolve::Block;
pub use store::StoreError;
