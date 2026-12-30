//! The core of BakingCore: it follows Rocket League and shares what it learns.
//!
//! The core has no window and depends on no user interface.
//!
//! ```no_run
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! use bakingcore::{Core, GameAddress, SubscribeOptions, Update, model::SourceId};
//!
//! let core = Core::new();
//! core.follow(SourceId::local(), GameAddress::default())?;
//!
//! let mut updates = core.subscribe(SubscribeOptions::default());
//! while let Some(update) = updates.next().await {
//!     if let Update::Event { event, .. } = update {
//!         println!("{:?}", event.kind);
//!     }
//! }
//! # Ok(())
//! # }
//! ```

mod connection;
mod engine;
mod feed;
pub mod game_config;
mod pcs;
mod subscription;
mod tracker;

pub use bakingcore_api::rl as model;
pub use connection::GameAddress;
pub use engine::{CommandError, CommandRequest, Core, FollowError};
pub use feed::Feed;
pub use pcs::{IncomingCall, PcAnswer, PcRequest, RemoteCall, RemoteCaller};
pub use subscription::{Sources, SubscribeOptions, Subscription, Update};
pub use tracker::Tracker;
