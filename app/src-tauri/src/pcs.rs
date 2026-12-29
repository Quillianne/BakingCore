//! Other PCs, as the interface receives them.

use bakingcore_api::{names::Name, rpc::SuggestedPc};
use bakingcore_link::{
    Link, LinkError, Listening, Nearby, Network, PairError, Peer, PeerStatus, Permissions,
    interfaces,
};
use serde::{Deserialize, Serialize};

use crate::problem::{Code, Problem};

/// This PC and those linked to it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Pcs {
    /// Name of this PC, as the others see it.
    pub name: String,
    /// The user stopped every connection. The PCs stay linked.
    pub paused: bool,
    /// From where other PCs can reach this one. Nothing is open without it.
    pub reach: Option<Reach>,
    /// To type on the other PC.
    pub addresses: Vec<String>,
    /// Why the others cannot reach this PC, although it was asked.
    pub reach_problem: Option<String>,
    pub networks: Vec<NetworkView>,
    /// To type on the other PC too, while it is shown.
    pub code: Option<PairingCode>,
    pub linked: Vec<Pc>,
    /// PCs that plugins know. The user still has to type their code.
    pub suggested: Vec<SuggestedPcView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SuggestedPcView {
    /// Which plugin suggests it.
    pub plugin: String,
    pub name: String,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Reach {
    All,
    Tailscale,
    /// One network, by its name.
    Network {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NetworkView {
    pub name: String,
    pub tailscale: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub code: String,
    /// Milliseconds since the Unix epoch.
    pub expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Pc {
    pub id: String,
    /// How its game is called among the others.
    pub source: String,
    pub name: String,
    /// Without one, the other PC is the one that connects.
    pub address: Option<String>,
    pub allowed: Allowed,
    /// The plugins of this PC that the user let it use, by their identifiers.
    pub plugins: Vec<String>,
    /// Those that it asks to install here, until the user chooses.
    pub proposed: Vec<String>,
    pub status: PcStatus,
}

/// What this PC and another do for each other. Each decides for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Allowed {
    /// The other PC receives the match played here.
    pub share_game: bool,
    /// It can also send commands to the game.
    pub accept_commands: bool,
    /// This PC receives the match played there.
    pub follow_game: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PcStatus {
    Connected {
        /// The other PC lets this one follow its match.
        shares_game: bool,
        /// It also lets this one control its game.
        accepts_commands: bool,
    },
    Waiting,
    Unreachable,
    /// Another PC answers at this address.
    WrongPc,
    /// The other PC no longer knows this one.
    Forgotten,
    WrongVersion,
}

/// A PC seen on the same network, not linked yet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct NearbyPc {
    pub id: String,
    pub name: String,
    pub address: String,
}

pub fn describe(link: &Link, suggested: Vec<(Name, SuggestedPc)>) -> Pcs {
    let status = link.listening();
    Pcs {
        name: link.name(),
        paused: link.paused(),
        reach: status.listening.map(|listening| listening.network.into()),
        addresses: status.addresses.iter().map(ToString::to_string).collect(),
        reach_problem: status.problem,
        networks: interfaces()
            .into_iter()
            .map(|network| NetworkView {
                name: network.name,
                tailscale: network.tailscale,
            })
            .collect(),
        code: link.pairing().map(|pairing| PairingCode {
            code: pairing.code,
            expires_at: pairing.expires_at,
        }),
        linked: link.peers().into_iter().map(Pc::from).collect(),
        suggested: suggested
            .into_iter()
            .map(|(plugin, pc)| SuggestedPcView {
                plugin: plugin.to_string(),
                name: pc.name,
                address: pc.address,
            })
            .collect(),
    }
}

impl From<Network> for Reach {
    fn from(network: Network) -> Self {
        match network {
            Network::All => Self::All,
            Network::Tailscale => Self::Tailscale,
            Network::Interface(name) => Self::Network { name },
            // The interface never asks for this one.
            Network::Address(address) => Self::Network {
                name: address.to_string(),
            },
        }
    }
}

impl From<Reach> for Listening {
    fn from(reach: Reach) -> Self {
        Self::on(match reach {
            Reach::All => Network::All,
            Reach::Tailscale => Network::Tailscale,
            Reach::Network { name } => Network::Interface(name),
        })
    }
}

impl From<Permissions> for Allowed {
    fn from(permissions: Permissions) -> Self {
        Self {
            share_game: permissions.share_game,
            accept_commands: permissions.accept_commands,
            follow_game: permissions.follow_game,
        }
    }
}

impl From<Allowed> for Permissions {
    fn from(allowed: Allowed) -> Self {
        Self {
            share_game: allowed.share_game,
            accept_commands: allowed.accept_commands,
            follow_game: allowed.follow_game,
        }
    }
}

impl From<Peer> for Pc {
    fn from(peer: Peer) -> Self {
        use bakingcore_link::Problem as Reason;
        Self {
            id: peer.id.as_str().into(),
            source: peer.source.0,
            name: peer.name,
            address: peer.address,
            allowed: peer.permissions.into(),
            plugins: peer.plugins.iter().map(ToString::to_string).collect(),
            proposed: peer.proposed.iter().map(ToString::to_string).collect(),
            status: match peer.status {
                PeerStatus::Connected {
                    shares_game,
                    accepts_commands,
                    ..
                } => PcStatus::Connected {
                    shares_game,
                    accepts_commands,
                },
                PeerStatus::Offline { problem: None } => PcStatus::Waiting,
                PeerStatus::Offline {
                    problem: Some(reason),
                } => match reason {
                    Reason::Unreachable(_) | Reason::Lost(_) => PcStatus::Unreachable,
                    Reason::WrongPc => PcStatus::WrongPc,
                    Reason::NotPaired => PcStatus::Forgotten,
                    Reason::Version => PcStatus::WrongVersion,
                },
            },
        }
    }
}

impl NearbyPc {
    pub fn read(nearby: Nearby) -> Option<Self> {
        Some(Self {
            id: nearby.id.as_str().into(),
            name: nearby.name,
            address: nearby.addresses.into_iter().next()?,
        })
    }
}

impl From<LinkError> for Problem {
    fn from(error: LinkError) -> Self {
        let code = match error {
            LinkError::Address(_) => Code::PcAddress,
            LinkError::Store(_) => Code::File,
            _ => Code::Other,
        };
        Self::new(code, error)
    }
}

impl From<PairError> for Problem {
    fn from(error: PairError) -> Self {
        let code = match error {
            PairError::Address(_) => Code::PcAddress,
            PairError::InvalidCode | PairError::WrongCode => Code::PcCodeRefused,
            PairError::Unreachable(_) => Code::PcUnreachable,
            PairError::NotPairing => Code::PcNotPairing,
            PairError::SamePc => Code::PcItself,
            PairError::Version => Code::PcVersion,
            PairError::Store(_) => Code::File,
        };
        Self::new(code, error)
    }
}
