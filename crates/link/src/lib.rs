//! Shares games between PCs, at home or far away.
//!
//! Each PC runs its own BakingCore and its own plugins. Once two PCs are paired,
//! the game of one becomes a source for the other, next to its own. Only the
//! state of the match, its events and the commands of the game travel, and only
//! if the user of each PC allows it.
//!
//! ```no_run
//! # async fn example(core: bakingcore::Core) -> Result<(), Box<dyn std::error::Error>> {
//! use bakingcore_link::{Link, Listening, Network, Permissions};
//!
//! let link = Link::start(core, "data".as_ref())?;
//!
//! // On the PC of the game: shows a code.
//! link.listen(Some(Listening::on(Network::All)))?;
//! let share = Permissions { share_game: true, ..Permissions::default() };
//! println!("{}", link.open_pairing(share)?.code);
//!
//! // On the other one: takes the address and the code that the user typed.
//! let follow = Permissions { follow_game: true, ..Permissions::default() };
//! link.pair("gaming-pc", "1234-5678", follow).await?;
//! # Ok(())
//! # }
//! ```

mod address;
mod connect;
mod discovery;
mod identity;
mod link;
mod listen;
mod network;
mod pairing;
mod session;
mod store;
mod wire;

pub use address::{Address, DEFAULT_PORT, InvalidAddress};
pub use discovery::{Discovery, DiscoveryError, Nearby};
pub use identity::PeerId;
pub use link::{
    Link, LinkError, ListenStatus, PairError, PairingCode, Peer, PeerStatus, Permissions, Problem,
};
pub use network::{Interface, Listening, Network, interfaces};
pub use store::StoreError;
