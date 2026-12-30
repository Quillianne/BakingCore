//! Write plugins for BakingCore in Rust.
//!
//! ```no_run
//! use bakingcore_sdk::{Baking, GameOptions, GameUpdate, rl::EventKind};
//!
//! # async fn example() -> Result<(), bakingcore_sdk::Error> {
//! let baking = Baking::connect().await?;
//! let mut game = baking.game(GameOptions::default()).await?;
//! baking.ready().await?;
//!
//! while let Some(update) = game.next().await {
//!     if let GameUpdate::Event { event, .. } = update
//!         && let EventKind::GoalScored(goal) = event.kind
//!     {
//!         baking.info(format!("Goal at {:.0} km/h", goal.speed));
//!     }
//! }
//! # Ok(())
//! # }
//! ```

use std::{
    collections::HashMap,
    env,
    marker::PhantomData,
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

pub use bakingcore_api::{
    command,
    keys::Keys,
    rl::{self, GameEvent, GameState, SourceId, SourceInfo},
    rpc::{
        Caller, ExtensionEntry, LogLevel, Role, RpcError, ShortcutInfo, SuggestedPc, Variant, code,
    },
};
use bakingcore_api::{
    names::{InvalidName, ItemId},
    rpc::{
        DataChanged, DataPublish, ENV_DATA, ENV_TOKEN, ENV_URL, ExtensionsChanged,
        ExtensionsSubscribe, FunctionCall, FunctionInvoke, GameHappened, GameLost, GameRaw,
        GameSend, GameStateChanged, GameSubscribe, Hello, Log, PROTOCOL, Packet, PcsSuggest,
        ShortcutPressed, ShortcutsChanged, SourcesChanged, Subscribed, Welcome,
    },
};
use futures_util::{SinkExt, StreamExt};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this program must be started by BakingCore")]
    NotAPlugin,
    #[error("BakingCore does not answer: {0}")]
    Connection(#[from] Box<tokio_tungstenite::tungstenite::Error>),
    #[error("BakingCore is gone")]
    Closed,
    /// BakingCore or another plugin refused. See [`code`] for the reasons.
    #[error(transparent)]
    Refused(#[from] RpcError),
    #[error(transparent)]
    Name(#[from] InvalidName),
    #[error("unexpected content: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

type Answer = std::result::Result<Value, RpcError>;
type Handler =
    Arc<dyn Fn(Value, Caller) -> Pin<Box<dyn Future<Output = Answer> + Send>> + Send + Sync>;

/// The connection of a plugin to BakingCore. Cheap to clone.
#[derive(Clone)]
pub struct Baking {
    inner: Arc<Inner>,
}

struct Inner {
    plugin: String,
    /// Dropping it ends the connection.
    outgoing: mpsc::UnboundedSender<Packet>,
    routes: Arc<Routes>,
    next_id: AtomicU64,
    stopping: watch::Receiver<bool>,
}

/// Where to send what arrives.
#[derive(Default)]
struct Routes {
    /// `None` once the connection is over.
    calls: Mutex<Option<HashMap<u64, Waiting>>>,
    subscriptions: Mutex<HashMap<u64, mpsc::UnboundedSender<Packet>>>,
    handlers: Mutex<HashMap<String, Handler>>,
}

enum Waiting {
    Call(oneshot::Sender<Answer>),
    /// The first update may follow the answer at once, so the route has to
    /// exist before anyone reads the answer.
    Subscription(oneshot::Sender<Answer>, mpsc::UnboundedSender<Packet>),
}

/// The content stays coherent even if a thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Baking {
    /// Connects a program that BakingCore started. Call this once, set the
    /// plugin up, then call [`ready`](Self::ready).
    pub async fn connect() -> Result<Self> {
        let variable = |name| env::var(name).map_err(|_| Error::NotAPlugin);
        Self::open(&variable(ENV_URL)?, variable(ENV_TOKEN)?).await
    }

    async fn open(url: &str, token: String) -> Result<Self> {
        let (socket, _) = connect_async(url).await.map_err(Box::new)?;
        let (mut sink, mut stream) = socket.split();
        let hello = json!(Hello {
            token,
            protocol: PROTOCOL
        });
        let hello = Packet::request(0, "hello", hello).encode();
        sink.send(Message::text(hello)).await.map_err(Box::new)?;
        let welcome: Welcome = loop {
            match stream.next().await {
                Some(Ok(Message::Text(text))) => {
                    let packet = Packet::parse(&text)?;
                    if let Some(error) = packet.error {
                        return Err(error.into());
                    }
                    break serde_json::from_value(packet.result.unwrap_or_default())?;
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(Box::new(error).into()),
                None => return Err(Error::Closed),
            }
        };

        let (outgoing, mut queue) = mpsc::unbounded_channel::<Packet>();
        let (stop, stopping) = watch::channel(false);
        let routes = Arc::new(Routes {
            calls: Mutex::new(Some(HashMap::new())),
            ..Routes::default()
        });
        let reader = Reader {
            routes: Arc::clone(&routes),
            answers: outgoing.downgrade(),
            stop,
        };
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    packet = queue.recv() => {
                        let Some(packet) = packet else { break };
                        if sink.send(Message::text(packet.encode())).await.is_err() {
                            break;
                        }
                    }
                    message = stream.next() => match message {
                        Some(Ok(Message::Text(text))) => {
                            if let Ok(packet) = Packet::parse(&text) {
                                reader.receive(packet);
                            }
                        }
                        Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                        // Pings are answered by the library, at the next write.
                        Some(Ok(_)) => {
                            let _ = sink.flush().await;
                        }
                    }
                }
            }
            reader.end();
        });
        Ok(Self {
            inner: Arc::new(Inner {
                plugin: welcome.plugin.to_string(),
                outgoing,
                routes,
                next_id: AtomicU64::new(1),
                stopping,
            }),
        })
    }

    /// Identifier of this plugin.
    pub fn plugin(&self) -> &str {
        &self.inner.plugin
    }

    /// A folder for the plugin's files, kept between updates.
    pub fn data_folder(&self) -> Option<PathBuf> {
        env::var_os(ENV_DATA).map(PathBuf::from)
    }

    /// Says that the plugin is set up. Until then, calls to its functions wait.
    /// A program that does not call this is stopped after 20 seconds.
    pub async fn ready(&self) -> Result<()> {
        self.request("ready", Value::Null).await.map(drop)
    }

    /// Waits until the app asks the plugin to stop, or closes. The program then
    /// has three seconds to save its work and end.
    pub async fn stopped(&self) {
        let _ = self.inner.stopping.clone().wait_for(|stop| *stop).await;
    }

    /// Follows the game. The first update is its current state.
    ///
    /// Updates wait in memory until they are read, so read them without delay.
    pub async fn game(&self, options: GameOptions) -> Result<Updates<GameUpdate>> {
        let params = json!(GameSubscribe {
            source: options.source.unwrap_or_else(|| "active".into()),
            max_rate: options.max_rate,
            raw: options.raw,
        });
        self.subscribe("game.subscribe", params, |packet| {
            let params = packet.params;
            Ok(match packet.method.as_deref() {
                Some("game.state") => {
                    let changed: GameStateChanged = serde_json::from_value(params)?;
                    Some(GameUpdate::State {
                        source: changed.source,
                        state: changed.state,
                    })
                }
                Some("game.event") => {
                    let happened: GameHappened = serde_json::from_value(params)?;
                    Some(GameUpdate::Event {
                        source: happened.source,
                        event: happened.event,
                    })
                }
                Some("game.raw") => {
                    let raw: GameRaw = serde_json::from_value(params)?;
                    Some(GameUpdate::Raw {
                        source: raw.source,
                        event: raw.event,
                        data: raw.data,
                    })
                }
                Some("game.lost") => {
                    let lost: GameLost = serde_json::from_value(params)?;
                    Some(GameUpdate::Lost(lost.count))
                }
                _ => None,
            })
        })
        .await
    }

    /// Receives the list of followed games, at each change. There is one for each
    /// PC.
    pub async fn sources(&self) -> Result<Updates<Vec<SourceInfo>>> {
        self.subscribe("sources.subscribe", Value::Null, |packet| {
            let changed: SourcesChanged = serde_json::from_value(packet.params)?;
            Ok(Some(changed.sources))
        })
        .await
    }

    /// Sends a command to a game, the active one if `source` is `None`. The
    /// game gives no answer: success means that the command was sent.
    pub async fn send(&self, source: Option<SourceId>, command: command::Command) -> Result<()> {
        let params = json!(GameSend { source, command });
        self.request("game.send", params).await.map(drop)
    }

    /// Suggests other PCs to pair with, for instance those of a VPN, in place of
    /// the previous ones. The user still chooses one and types its code.
    pub async fn suggest_pcs(&self, pcs: Vec<SuggestedPc>) -> Result<()> {
        let params = json!(PcsSuggest { pcs });
        self.request("pcs.suggest", params).await.map(drop)
    }

    /// Publishes a value of a contract that this plugin provides.
    pub async fn publish(&self, item: &str, value: &impl Serialize) -> Result<()> {
        let params = json!(DataPublish {
            item: item.parse()?,
            value: serde_json::to_value(value)?,
        });
        self.request("data.publish", params).await.map(drop)
    }

    /// Receives a published value, starting with the last one if there is one.
    pub async fn watch<T: DeserializeOwned>(&self, item: &str) -> Result<Updates<T>> {
        let item: ItemId = item.parse()?;
        self.subscribe("data.subscribe", json!({ "item": item }), |packet| {
            let changed: DataChanged = serde_json::from_value(packet.params)?;
            Ok(Some(serde_json::from_value(changed.value)?))
        })
        .await
    }

    /// Calls a function of another plugin.
    pub async fn call<T: DeserializeOwned>(&self, item: &str, input: &impl Serialize) -> Result<T> {
        self.call_on(None, item, input).await
    }

    /// The same, on the PC where this game runs. The function must be marked
    /// `"remote": true` in its contract, and the user of that PC must allow it.
    pub async fn call_on<T: DeserializeOwned>(
        &self,
        source: Option<&SourceId>,
        item: &str,
        input: &impl Serialize,
    ) -> Result<T> {
        let params = json!(FunctionCall {
            item: item.parse()?,
            input: serde_json::to_value(input)?,
            timeout_ms: None,
            on_behalf_of: None,
            source: source.cloned(),
        });
        Ok(serde_json::from_value(
            self.request("functions.call", params).await?,
        )?)
    }

    /// Answers calls to a function of a contract that this plugin provides. The
    /// text of an error is given to the caller.
    pub fn handle<I, O, F>(
        &self,
        item: &str,
        handler: impl Fn(I, Caller) -> F + Send + Sync + 'static,
    ) -> Result<()>
    where
        I: DeserializeOwned,
        O: Serialize,
        F: Future<Output = std::result::Result<O, String>> + Send + 'static,
    {
        let item: ItemId = item.parse()?;
        let handler: Handler = Arc::new(move |input, caller| {
            let future = serde_json::from_value(input).map(|input| handler(input, caller));
            Box::pin(async move {
                let invalid = |error: serde_json::Error| {
                    RpcError::new(code::INVALID_PARAMS, error.to_string())
                };
                let output = future
                    .map_err(invalid)?
                    .await
                    .map_err(|message| RpcError::new(code::INTERNAL, message))?;
                serde_json::to_value(output).map_err(invalid)
            })
        });
        lock(&self.inner.routes.handlers).insert(item.to_string(), handler);
        Ok(())
    }

    /// Receives all the entries that plugins added to a place, at each change.
    pub async fn extensions(&self, point: &str) -> Result<Updates<Vec<ExtensionEntry>>> {
        let params = json!(ExtensionsSubscribe {
            point: point.parse()?
        });
        self.subscribe("extensions.subscribe", params, |packet| {
            let changed: ExtensionsChanged = serde_json::from_value(packet.params)?;
            Ok(Some(changed.entries))
        })
        .await
    }

    /// Replaces the list of scenes that the user made from a page. The app keeps
    /// it and offers each one for OBS. Those that stay in the list keep their
    /// address, and those that leave it are closed.
    pub async fn set_variants(&self, page: &str, variants: &[Variant]) -> Result<()> {
        let params = json!({ "page": page, "variants": variants });
        self.request("pages.setVariants", params).await.map(drop)
    }

    /// The same, for scenes that the user can delete from the app. It then calls
    /// `remove` with the `id` of one, a function that this plugin provides, such as
    /// `you.scenes@1/remove`.
    pub async fn set_removable_variants(
        &self,
        page: &str,
        variants: &[Variant],
        remove: &str,
    ) -> Result<()> {
        let params = json!({ "page": page, "variants": variants, "remove": remove });
        self.request("pages.setVariants", params).await.map(drop)
    }

    /// The full address of a scene, or of one of its variants.
    pub async fn address(&self, page: &str, variant: Option<&str>) -> Result<String> {
        let params = json!({ "page": page, "variant": variant });
        Ok(serde_json::from_value(
            self.request("pages.address", params).await?,
        )?)
    }

    /// Receives the shortcuts of the manifest, then those that the user presses,
    /// whichever window is in front.
    pub async fn shortcuts(&self) -> Result<Updates<ShortcutUpdate>> {
        self.subscribe("shortcuts.subscribe", Value::Null, |packet| {
            Ok(match packet.method.as_deref() {
                Some("shortcuts.changed") => {
                    let changed: ShortcutsChanged = serde_json::from_value(packet.params)?;
                    Some(ShortcutUpdate::Changed(changed.shortcuts))
                }
                Some("shortcuts.pressed") => {
                    let pressed: ShortcutPressed = serde_json::from_value(packet.params)?;
                    Some(ShortcutUpdate::Pressed(pressed.shortcut))
                }
                _ => None,
            })
        })
        .await
    }

    /// Reads a value kept between two launches.
    pub async fn load<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let value = self.request("storage.get", json!({ "key": key })).await?;
        Ok(serde_json::from_value(value)?)
    }

    /// Keeps a value for the next launches.
    pub async fn save(&self, key: &str, value: &impl Serialize) -> Result<()> {
        let params = json!({ "key": key, "value": serde_json::to_value(value)? });
        self.request("storage.set", params).await.map(drop)
    }

    pub fn info(&self, message: impl Into<String>) {
        self.log(LogLevel::Info, message);
    }

    /// Writes to the app's log.
    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        let message = message.into();
        let params = json!(Log { level, message });
        let _ = self
            .inner
            .outgoing
            .send(Packet::notification("log", params));
    }

    /// Calls a method of the protocol, for what has no function here.
    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        self.exchange(method, params, Waiting::Call).await
    }

    async fn exchange(
        &self,
        method: &str,
        params: Value,
        waiting: impl FnOnce(oneshot::Sender<Answer>) -> Waiting,
    ) -> Result<Value> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, answer) = oneshot::channel();
        match lock(&self.inner.routes.calls).as_mut() {
            Some(calls) => calls.insert(id, waiting(sender)),
            None => return Err(Error::Closed),
        };
        let packet = Packet::request(id, method, params);
        self.inner
            .outgoing
            .send(packet)
            .map_err(|_| Error::Closed)?;
        Ok(answer.await.map_err(|_| Error::Closed)??)
    }

    async fn subscribe<T>(
        &self,
        method: &str,
        params: Value,
        read: fn(Packet) -> serde_json::Result<Option<T>>,
    ) -> Result<Updates<T>> {
        let (sender, packets) = mpsc::unbounded_channel();
        let answer = self
            .exchange(method, params, |answer| {
                Waiting::Subscription(answer, sender)
            })
            .await?;
        let Subscribed { subscription } = serde_json::from_value(answer)?;
        Ok(Updates {
            baking: self.clone(),
            subscription,
            packets,
            read,
            kind: PhantomData,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct GameOptions {
    /// `active` if absent, `all`, or the name of a source.
    pub source: Option<String>,
    /// The most states per second. All of them if absent, none if zero.
    pub max_rate: Option<f64>,
    /// Also receive the messages exactly as the game sent them.
    pub raw: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GameUpdate {
    State {
        source: SourceId,
        state: GameState,
    },
    Event {
        source: SourceId,
        event: GameEvent,
    },
    Raw {
        source: SourceId,
        event: String,
        data: Value,
    },
    /// This many events are gone, because the plugin did not read them in time.
    Lost(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ShortcutUpdate {
    /// Every shortcut with its keys, at the start and when the user changes them.
    Changed(Vec<ShortcutInfo>),
    /// The name of the one that was pressed.
    Pressed(String),
}

/// What a subscription gives. Dropping it ends the subscription.
pub struct Updates<T> {
    baking: Baking,
    subscription: u64,
    packets: mpsc::UnboundedReceiver<Packet>,
    read: fn(Packet) -> serde_json::Result<Option<T>>,
    kind: PhantomData<T>,
}

impl<T> Updates<T> {
    /// Waits for the next update. Returns `None` once the app is gone. An update
    /// whose content is not a `T` is noted in the log and skipped.
    pub async fn next(&mut self) -> Option<T> {
        loop {
            match (self.read)(self.packets.recv().await?) {
                Ok(Some(update)) => return Some(update),
                Ok(None) => {}
                Err(error) => self
                    .baking
                    .log(LogLevel::Error, format!("update ignored: {error}")),
            }
        }
    }
}

impl<T> Drop for Updates<T> {
    fn drop(&mut self) {
        let subscription = self.subscription;
        let inner = &self.baking.inner;
        lock(&inner.routes.subscriptions).remove(&subscription);
        let params = json!(Subscribed { subscription });
        let _ = inner
            .outgoing
            .send(Packet::notification("unsubscribe", params));
    }
}

/// Gives what arrives to whoever waits for it.
struct Reader {
    routes: Arc<Routes>,
    /// Weak, so that the connection ends with the last [`Baking`].
    answers: mpsc::WeakUnboundedSender<Packet>,
    stop: watch::Sender<bool>,
}

impl Reader {
    fn receive(&self, packet: Packet) {
        match packet.method.as_deref() {
            None => self.answer(packet),
            Some("functions.invoke") => self.invoke(packet),
            Some("stop") => {
                self.stop.send_replace(true);
            }
            Some(_) => {
                let subscription = packet.params["subscription"].as_u64();
                let subscriptions = lock(&self.routes.subscriptions);
                if let Some(route) = subscription.and_then(|id| subscriptions.get(&id)) {
                    let _ = route.send(packet);
                }
            }
        }
    }

    fn answer(&self, packet: Packet) {
        let waiting = packet
            .id
            .as_ref()
            .and_then(Value::as_u64)
            .and_then(|id| lock(&self.routes.calls).as_mut()?.remove(&id));
        let answer = match packet.error {
            Some(error) => Err(error),
            None => Ok(packet.result.unwrap_or_default()),
        };
        match waiting {
            Some(Waiting::Call(sender)) => {
                let _ = sender.send(answer);
            }
            Some(Waiting::Subscription(sender, route)) => {
                let id = answer.as_ref().ok().map(|a| &a["subscription"]);
                if let Some(id) = id.and_then(Value::as_u64) {
                    lock(&self.routes.subscriptions).insert(id, route);
                }
                let _ = sender.send(answer);
            }
            None => {}
        }
    }

    fn invoke(&self, packet: Packet) {
        let Some(id) = packet.id else { return };
        let Ok(call) = serde_json::from_value::<FunctionInvoke>(packet.params) else {
            return;
        };
        let handler = lock(&self.routes.handlers)
            .get(&call.item.to_string())
            .cloned();
        let answers = self.answers.clone();
        tokio::spawn(async move {
            let answer = match handler {
                Some(handler) => handler(call.input, call.caller).await,
                None => Err(RpcError::new(
                    code::UNKNOWN_METHOD,
                    format!("no handler for {}", call.item),
                )),
            };
            if let Some(answers) = answers.upgrade() {
                let _ = answers.send(Packet::answer(id, answer));
            }
        });
    }

    /// Lets go of everyone who waits for something.
    fn end(&self) {
        *lock(&self.routes.calls) = None;
        lock(&self.routes.subscriptions).clear();
        self.stop.send_replace(true);
    }
}
