//! What Rocket League says on its Stats API sockets, and what it accepts.
//!
//! This crate knows the wire format and nothing else. It opens no connection
//! and keeps no state, so the core and the simulator can share it.
//!
//! Reference: <https://www.rocketleague.com/en/developer/stats-api>

mod envelope;
mod framing;
pub mod message;
pub mod recording;

pub use bakingcore_api::command::{self, Command};
pub use envelope::{DataEncoding, EnvelopeError, RawMessage};
pub use framing::FrameDecoder;
pub use message::Message;

/// Port of the plain TCP socket, unless the game's configuration says otherwise.
pub const DEFAULT_TCP_PORT: u16 = 49123;
/// Port of the WebSocket, unless the game's configuration says otherwise.
pub const DEFAULT_WEBSOCKET_PORT: u16 = 49124;
/// The game never sends more states per second than this.
pub const MAX_PACKET_SEND_RATE: u32 = 120;
