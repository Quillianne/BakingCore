//! What plugins ask of each other from one PC to another.
//!
//! The core only passes it on, between those who run the plugins of this PC and
//! those who reach the other ones.

use std::collections::BTreeSet;

use bakingcore_api::{
    names::{ContractVersion, ItemId, Name},
    rpc::{Role, RpcError, code},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;

/// A call to a function of a plugin of another PC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCall {
    pub item: ItemId,
    /// The oldest version of the contract that suits the caller.
    pub version: ContractVersion,
    #[serde(default)]
    pub input: Value,
    pub timeout_ms: u64,
    /// The plugin that calls, and which part of it.
    pub plugin: Name,
    pub role: Role,
}

/// A question to the PC of a game that a [`Feed`](crate::Feed) describes.
#[derive(Debug)]
pub enum PcRequest {
    Call(RemoteCall, PcAnswer<Value>),
    /// Asks the user of that PC to install a plugin and to let this PC use it.
    Propose(Name, PcAnswer<()>),
}

impl PcRequest {
    pub fn fail(self, error: RpcError) {
        match self {
            Self::Call(_, answer) => answer.give(Err(error)),
            Self::Propose(_, answer) => answer.give(Err(error)),
        }
    }

    /// Nobody waits for the answer any more.
    pub fn is_abandoned(&self) -> bool {
        match self {
            Self::Call(_, answer) => answer.0.is_closed(),
            Self::Propose(_, answer) => answer.0.is_closed(),
        }
    }
}

/// Without an answer, those who asked are told that the PC is not connected.
#[derive(Debug)]
pub struct PcAnswer<T>(pub(crate) oneshot::Sender<Result<T, RpcError>>);

impl<T> PcAnswer<T> {
    pub fn give(self, outcome: Result<T, RpcError>) {
        let _ = self.0.send(outcome);
    }
}

/// Who calls from another PC, and what its user lets it do here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCaller {
    /// Name of that PC, as shown here.
    pub pc: String,
    /// It controls the game of this PC, so it can use every plugin.
    pub trusted: bool,
    /// The plugins that it can use otherwise.
    pub plugins: BTreeSet<Name>,
}

impl RemoteCaller {
    pub fn may_use(&self, plugin: &Name) -> bool {
        self.trusted || self.plugins.contains(plugin)
    }
}

/// A call from another PC, for whoever runs the plugins of this one.
#[derive(Debug)]
pub struct IncomingCall {
    pub call: RemoteCall,
    pub caller: RemoteCaller,
    pub answer: PcAnswer<Value>,
}

pub(crate) fn not_connected() -> RpcError {
    RpcError::new(code::NO_GAME, "the PC of this game is not connected")
}
