//! Messages between BakingCore and a plugin, or one of its pages.
//!
//! Both sides talk JSON-RPC 2.0 over a local WebSocket, one message per frame.
//! `docs/plugin-protocol.md` explains the whole exchange.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    command::Command,
    keys::Keys,
    names::{ItemId, Name},
    rl::{GameEvent, GameState, SourceId, SourceInfo},
};

/// Version of this protocol.
pub const PROTOCOL: u32 = 1;
/// Path of the WebSocket on the local server.
pub const PATH: &str = "/api";
/// Set for a plugin's process: the address of the WebSocket.
pub const ENV_URL: &str = "BAKING_URL";
/// Set for a plugin's process: what to give to `hello`.
pub const ENV_TOKEN: &str = "BAKING_TOKEN";
/// Set for a plugin's process: a folder of its own, kept between updates.
pub const ENV_DATA: &str = "BAKING_DATA";

/// Any message, in either direction.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Packet {
    /// Present on requests and on their answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    /// Present on requests and notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub params: Value,
    /// An absent result and a `null` one are different things.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

impl Packet {
    pub fn request(id: u64, method: &str, params: Value) -> Self {
        Self {
            id: Some(id.into()),
            ..Self::notification(method, params)
        }
    }

    pub fn notification(method: &str, params: Value) -> Self {
        Self {
            method: Some(method.into()),
            params,
            ..Self::default()
        }
    }

    pub fn answer(id: Value, outcome: Result<Value, RpcError>) -> Self {
        let (result, error) = match outcome {
            Ok(result) => (Some(result), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            id: Some(id),
            result,
            error,
            ..Self::default()
        }
    }

    pub fn encode(&self) -> String {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        value["jsonrpc"] = json!("2.0");
        value.to_string()
    }

    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

/// Codes of the errors that BakingCore gives.
pub mod code {
    pub const INVALID_REQUEST: i64 = -32600;
    pub const UNKNOWN_METHOD: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL: i64 = -32603;
    /// This page or plugin is not allowed to do this.
    pub const FORBIDDEN: i64 = 1;
    /// The contract is not declared in the manifest, or has no such item.
    pub const UNKNOWN_ITEM: i64 = 2;
    /// Nobody provides it at the moment.
    pub const UNAVAILABLE: i64 = 3;
    /// The other plugin did not answer in time.
    pub const TIMEOUT: i64 = 4;
    /// The value does not match the contract.
    pub const CONTRACT: i64 = 5;
    /// The other plugin answered with an error.
    pub const FAILED: i64 = 6;
    /// The game is not connected.
    pub const NO_GAME: i64 = 7;
    /// The user of the other PC does not let this one use the plugin.
    pub const REFUSED_THERE: i64 = 8;
    /// The other PC does not have the plugin, or has too old a version.
    pub const MISSING_THERE: i64 = 9;
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Reads the parameters of a call.
pub fn params<T: DeserializeOwned>(value: Value) -> Result<T, RpcError> {
    let value = if value.is_null() { json!({}) } else { value };
    serde_json::from_value(value)
        .map_err(|error| RpcError::new(code::INVALID_PARAMS, error.to_string()))
}

/// Declares the parameters or results of a method.
macro_rules! shapes {
    ($( $(#[$meta:meta])* $name:ident { $( $(#[$field_meta:meta])* $field:ident: $type:ty, )* } )*) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $name { $( $(#[$field_meta])* pub $field: $type, )* }
    )*};
}

/// Who is at the other end of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// The plugin's process.
    Logic,
    Panel,
    Scene,
}

shapes! {
    /// `hello`, the first message of a connection.
    Hello {
        token: String,
        protocol: u32,
    }

    /// Answer to `hello`.
    Welcome {
        plugin: Name,
        role: Role,
        /// Version of BakingCore.
        version: String,
        /// Which variant of a scene this is, see [`PageVariants`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<String>,
    }

    /// `game.subscribe`
    GameSubscribe {
        /// `active`, `all`, or the identifier of a source.
        #[serde(default = "active")]
        source: String,
        /// The most states per second. All of them if absent, none if zero.
        #[serde(default)]
        max_rate: Option<f64>,
        /// Also receive the messages exactly as the game sent them.
        #[serde(default)]
        raw: bool,
    }

    /// Answer to every method that subscribes, and parameters of `unsubscribe`.
    Subscribed {
        subscription: u64,
    }

    /// `game.send`
    GameSend {
        /// The active game if absent.
        #[serde(default)]
        source: Option<SourceId>,
        command: Command,
    }

    /// `game.state`, a notification.
    GameStateChanged {
        subscription: u64,
        source: SourceId,
        state: GameState,
    }

    /// `game.event`, a notification.
    GameHappened {
        subscription: u64,
        source: SourceId,
        event: GameEvent,
    }

    /// `game.raw`, a notification.
    GameRaw {
        subscription: u64,
        source: SourceId,
        event: String,
        data: Value,
    }

    /// `game.lost`, a notification: the reader was too slow.
    GameLost {
        subscription: u64,
        count: u64,
    }

    /// `sources.changed`, a notification. Begins with the current list.
    SourcesChanged {
        subscription: u64,
        sources: Vec<SourceInfo>,
    }

    /// `pcs.suggest`. Replaces what this plugin suggested before.
    PcsSuggest {
        pcs: Vec<SuggestedPc>,
    }

    /// A PC that the user may want to pair with.
    SuggestedPc {
        name: String,
        /// Name on the network or IP address, with a port if it is not the usual
        /// one.
        address: String,
    }

    /// `pcs.propose`: asks the user of the PC of a game to install this plugin
    /// there, and to let this PC use it. They choose later.
    PcsPropose {
        source: SourceId,
    }

    /// `data.publish`
    DataPublish {
        item: ItemId,
        value: Value,
    }

    /// `data.subscribe`
    DataSubscribe {
        item: ItemId,
        /// See [`FunctionCall::on_behalf_of`].
        #[serde(default, rename = "for", skip_serializing_if = "Option::is_none")]
        on_behalf_of: Option<Name>,
    }

    /// `data.changed`, a notification. Begins with the last known value.
    DataChanged {
        subscription: u64,
        item: ItemId,
        value: Value,
    }

    /// `functions.call`
    FunctionCall {
        item: ItemId,
        #[serde(default)]
        input: Value,
        /// Ten seconds if absent, one minute at most.
        #[serde(default)]
        timeout_ms: Option<u64>,
        /// The plugin whose element needs this, when it runs in the page of
        /// another one. That plugin must extend a place opened by the caller,
        /// and its own manifest must mention the contract.
        #[serde(default, rename = "for", skip_serializing_if = "Option::is_none")]
        on_behalf_of: Option<Name>,
        /// Calls the plugin of the PC where this game runs, rather than the one
        /// of this PC. `active` is the active game.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<SourceId>,
    }

    /// `functions.invoke`, a request from BakingCore to the provider.
    FunctionInvoke {
        item: ItemId,
        #[serde(default)]
        input: Value,
        caller: Caller,
    }

    Caller {
        plugin: Name,
        role: Role,
        /// The plugin whose element made the call, if any.
        #[serde(default, rename = "for", skip_serializing_if = "Option::is_none")]
        on_behalf_of: Option<Name>,
        /// Name of the PC that the call comes from, if it is another one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pc: Option<String>,
    }

    /// `extensions.subscribe`
    ExtensionsSubscribe {
        point: ItemId,
    }

    /// `extensions.changed`, a notification with all the entries.
    ExtensionsChanged {
        subscription: u64,
        point: ItemId,
        entries: Vec<ExtensionEntry>,
    }

    ExtensionEntry {
        plugin: Name,
        /// Shown to users.
        plugin_name: String,
        plugin_version: String,
        /// Where the plugin's `web` folder is served, ending with `/`. Changes
        /// each time the plugin is loaded.
        base_url: String,
        entry: Value,
    }

    /// `shortcuts.changed`, a notification with all the shortcuts of the plugin.
    ShortcutsChanged {
        subscription: u64,
        shortcuts: Vec<ShortcutInfo>,
    }

    ShortcutInfo {
        /// The one of the manifest.
        name: String,
        /// In English when the manifest has several languages. The plugin knows
        /// its other texts by the name of the shortcut.
        title: String,
        /// The user may have chosen others, or none.
        keys: Option<Keys>,
        /// The app listens to these keys. It cannot if something else uses them.
        works: bool,
    }

    /// `shortcuts.pressed`, a notification.
    ShortcutPressed {
        subscription: u64,
        shortcut: String,
    }

    /// `storage.get` and `storage.delete`
    StorageKey {
        key: String,
    }

    /// `storage.set`
    StorageSet {
        key: String,
        value: Value,
    }

    /// `storage.keys`
    StorageKeys {
        #[serde(default)]
        prefix: String,
    }

    /// `secrets.get` and `secrets.delete`
    SecretKey {
        key: String,
    }

    /// `secrets.set`
    SecretSet {
        key: String,
        value: String,
    }

    /// `pages.setVariants`: the scenes that the user made from a single page.
    /// Each has its own address, and those that stay in the list keep theirs.
    PageVariants {
        page: String,
        variants: Vec<Variant>,
        /// A function of a contract that this plugin provides. It deletes the
        /// variant whose `id` it gets, once the user agreed to it in the app.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remove: Option<ItemId>,
    }

    Variant {
        id: String,
        /// Shown to users.
        title: String,
    }

    /// `pages.address` and `pages.renewAddress`
    PageAddress {
        /// A scene of the plugin.
        page: String,
        #[serde(default)]
        variant: Option<String>,
    }

    /// `pages.open`: shows a panel of the plugin to the user, if they are looking
    /// at the app or at the menu above the game.
    PageOpen {
        page: String,
    }

    /// `log`
    Log {
        level: LogLevel,
        message: String,
    }
}

fn active() -> String {
    "active".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_null_result_from_none() {
        let answer = Packet::answer(1.into(), Ok(Value::Null));
        let read = Packet::parse(&answer.encode()).unwrap();
        assert_eq!(read.result, Some(Value::Null));
        assert_eq!(read, answer);

        let request = Packet::parse(r#"{"jsonrpc":"2.0","id":"a","method":"ready"}"#).unwrap();
        assert_eq!(request.result, None);
        assert_eq!(request.id, Some("a".into()));
    }
}
