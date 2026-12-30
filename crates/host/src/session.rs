//! One connection of a plugin's process, or of one of its pages.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::extract::ws::{Message, WebSocket};
use bakingcore::{
    CommandError, IncomingCall, RemoteCall, RemoteCaller, Sources, SubscribeOptions, Update,
    model::SourceId,
};
use bakingcore_api::rpc::{
    Caller, DataChanged, DataPublish, DataSubscribe, ExtensionsChanged, ExtensionsSubscribe,
    FunctionCall, FunctionInvoke, GameHappened, GameLost, GameRaw, GameSend, GameStateChanged,
    GameSubscribe, Hello, Log, LogLevel, PROTOCOL, Packet, PageAddress, PageOpen, PageVariants,
    PcsPropose, PcsSuggest, Role, RpcError, SecretKey, SecretSet, ShortcutPressed,
    ShortcutsChanged, SourcesChanged, StorageKey, StorageKeys, StorageSet, Subscribed, Welcome,
    code, params,
};
use bakingcore_api::{
    manifest::PageKind,
    names::{ItemId, Name},
};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{
    sync::{Notify, broadcast, mpsc, oneshot, watch},
    task::{AbortHandle, JoinSet},
    time::{Instant, interval, timeout, timeout_at},
};

use crate::{
    accounts,
    package::{LoadedContract, mismatch},
    secrets::SecretError,
    shared::{Identity, Opened, Shared, Status},
    store::StoreError,
};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(10);
/// A client silent for this long, even to pings, is considered stuck.
const SILENCE: Duration = Duration::from_secs(35);
const QUEUE: usize = 256;
const CALL_TIMEOUT: Duration = Duration::from_secs(10);
const LONGEST_CALL: Duration = Duration::from_secs(60);
const LONGEST_KEY: usize = 512;
const MOST_SUGGESTED_PCS: usize = 256;

type Pending = HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>;

pub(crate) struct Session {
    pub(crate) identity: Identity,
    outgoing: mpsc::Sender<Packet>,
    /// Requests sent to the client, waiting for an answer. `None` once closed.
    pending: Mutex<Option<Pending>>,
    next_id: AtomicU64,
    closing: Notify,
}

impl Session {
    pub(crate) fn close(&self) {
        self.closing.notify_one();
    }

    /// Tells the client something, unless it does not keep up.
    pub(crate) fn notify(&self, method: &str, params: Value) {
        let _ = self.outgoing.try_send(Packet::notification(method, params));
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let gone = || RpcError::new(code::UNAVAILABLE, "the plugin stopped");
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, answer) = oneshot::channel();
        self.with_pending(|pending| pending.insert(id, sender))
            .ok_or_else(gone)?;
        // Forgets the request if nobody waits for its answer any more.
        let _guard = Forget { session: self, id };
        self.outgoing
            .send(Packet::request(id, method, params))
            .await
            .map_err(|_| gone())?;
        answer.await.map_err(|_| gone())?
    }

    fn with_pending<T>(&self, action: impl FnOnce(&mut Pending) -> T) -> Option<T> {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        pending.as_mut().map(action)
    }
}

struct Forget<'a> {
    session: &'a Session,
    id: u64,
}

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        self.session
            .with_pending(|pending| pending.remove(&self.id));
    }
}

/// Follows a connection from its first message to its end.
pub(crate) async fn serve(mut socket: WebSocket, shared: Arc<Shared>) {
    let (identity, token) = match timeout(HELLO_TIMEOUT, greet(&mut socket, &shared)).await {
        Ok(Some(client)) => client,
        _ => return,
    };
    let (outgoing, queue) = mpsc::channel(QUEUE);
    let session = Arc::new(Session {
        identity,
        outgoing,
        pending: Mutex::new(Some(Pending::new())),
        next_id: AtomicU64::new(1),
        closing: Notify::new(),
    });
    shared.lock().sessions.push(Arc::clone(&session));
    // The token may have been revoked just before the session joined the list of
    // those to close.
    if shared.identify(&token).is_none() {
        session.close();
    }

    let (sink, stream) = socket.split();
    let mut client = Client {
        shared: Arc::clone(&shared),
        session: Arc::clone(&session),
        tasks: JoinSet::new(),
        subscriptions: HashMap::new(),
        next_subscription: 1,
        start: None,
    };
    tokio::select! {
        () = write(sink, queue) => {}
        () = client.read(stream) => {}
        () = session.closing.notified() => {}
    }

    let mut state = shared.lock();
    state.sessions.retain(|other| !Arc::ptr_eq(other, &session));
    if session.identity.role == Role::Logic
        && let Some(plugin) = state.plugins.get(&session.identity.plugin)
    {
        plugin.ready.send_if_modified(|ready| {
            let current = ready.as_ref().is_some_and(|r| Arc::ptr_eq(r, &session));
            if current {
                *ready = None;
            }
            current
        });
    }
    // A new process of the plugin may already be there, with its own list.
    let replaced = state.sessions.iter().any(|other| {
        other.identity.role == Role::Logic && other.identity.plugin == session.identity.plugin
    });
    let suggested = session.identity.role == Role::Logic
        && !replaced
        && state
            .suggested_pcs
            .remove(&session.identity.plugin)
            .is_some();
    drop(state);
    if suggested {
        shared.changed();
    }
    // Those who wait for an answer learn that it will not come.
    let mut pending = session
        .pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    *pending = None;
}

/// Reads `hello` and answers it. Gives who it is, and their token.
async fn greet(socket: &mut WebSocket, shared: &Shared) -> Option<(Identity, String)> {
    let packet = loop {
        match socket.recv().await?.ok()? {
            Message::Text(text) => break Packet::parse(&text).ok()?,
            Message::Close(_) => return None,
            _ => {}
        }
    };
    let id = packet.id.unwrap_or_default();
    let outcome = if packet.method.as_deref() == Some("hello") {
        params::<Hello>(packet.params).and_then(|hello| {
            if hello.protocol != PROTOCOL {
                return Err(RpcError::new(
                    code::INVALID_REQUEST,
                    format!("this app speaks version {PROTOCOL} of the protocol"),
                ));
            }
            match shared.identify(&hello.token) {
                Some(identity) => Ok((identity, hello.token)),
                None => Err(RpcError::new(code::FORBIDDEN, "this token opens nothing")),
            }
        })
    } else {
        Err(RpcError::new(
            code::INVALID_REQUEST,
            "the first message must be `hello`",
        ))
    };
    let answer = outcome
        .as_ref()
        .map_err(RpcError::clone)
        .map(|(identity, _)| {
            to_value(&Welcome {
                plugin: identity.plugin.clone(),
                role: identity.role,
                version: env!("CARGO_PKG_VERSION").into(),
                variant: identity.variant.clone(),
            })
        });
    let text = Packet::answer(id, answer).encode();
    socket.send(Message::text(text)).await.ok()?;
    outcome.ok()
}

async fn write(mut sink: SplitSink<WebSocket, Message>, mut queue: mpsc::Receiver<Packet>) {
    let mut pings = interval(PING_EVERY);
    loop {
        let message = tokio::select! {
            packet = queue.recv() => match packet {
                Some(packet) => Message::text(packet.encode()),
                None => return,
            },
            _ = pings.tick() => Message::Ping(Default::default()),
        };
        if !matches!(timeout(SILENCE, sink.send(message)).await, Ok(Ok(()))) {
            return;
        }
    }
}

struct Client {
    shared: Arc<Shared>,
    session: Arc<Session>,
    /// Calls in progress and subscriptions, which end with the connection.
    tasks: JoinSet<()>,
    subscriptions: HashMap<u64, AbortHandle>,
    next_subscription: u64,
    /// Lets a new subscription begin, once the client knows its number.
    start: Option<oneshot::Sender<()>>,
}

impl Client {
    async fn read(&mut self, mut stream: SplitStream<WebSocket>) {
        loop {
            // Pongs come here too, so a healthy client is never silent.
            let message = match timeout(SILENCE, stream.next()).await {
                Ok(Some(Ok(message))) => message,
                Ok(_) => return,
                Err(_) => {
                    tracing::warn!(plugin = %self.session.identity.plugin, "no longer answers");
                    return;
                }
            };
            let text = match message {
                Message::Text(text) => text,
                Message::Close(_) => return,
                _ => continue,
            };
            // Tasks that ended are of no more use.
            while self.tasks.try_join_next().is_some() {}
            match Packet::parse(&text) {
                Ok(packet) => self.receive(packet).await,
                Err(error) => {
                    let error = RpcError::new(code::INVALID_REQUEST, error.to_string());
                    self.answer(Some(Value::Null), Err(error)).await;
                }
            }
        }
    }

    async fn receive(&mut self, packet: Packet) {
        let Some(method) = packet.method else {
            // An answer to one of our requests.
            if let Some(id) = packet.id.as_ref().and_then(Value::as_u64)
                && let Some(Some(waiting)) = self.session.with_pending(|p| p.remove(&id))
            {
                let _ = waiting.send(match packet.error {
                    Some(error) => Err(error),
                    None => Ok(packet.result.unwrap_or_default()),
                });
            }
            return;
        };

        // Calls to other plugins and questions to other PCs can last, so they do
        // not hold the rest. What remains is quick and is done in order.
        if matches!(method.as_str(), "functions.call" | "pcs.propose") {
            let shared = Arc::clone(&self.shared);
            let session = Arc::clone(&self.session);
            self.tasks.spawn(async move {
                let caller = &session.identity;
                let outcome = match method.as_str() {
                    "functions.call" => match params(packet.params) {
                        Ok(call) => shared.call(caller, call).await,
                        Err(error) => Err(error),
                    },
                    _ => shared.propose(caller, packet.params).await,
                };
                if let Some(id) = packet.id {
                    let _ = session.outgoing.send(Packet::answer(id, outcome)).await;
                }
            });
            return;
        }
        let outcome = self.perform(&method, packet.params).await;
        self.answer(packet.id, outcome).await;
        if let Some(start) = self.start.take() {
            let _ = start.send(());
        }
    }

    /// Notifications get no answer, but their errors are worth a word.
    async fn answer(&self, id: Option<Value>, outcome: Result<Value, RpcError>) {
        match (id, outcome) {
            (Some(id), outcome) => {
                let _ = self
                    .session
                    .outgoing
                    .send(Packet::answer(id, outcome))
                    .await;
            }
            (None, Err(error)) => {
                tracing::warn!(plugin = %self.session.identity.plugin, %error, "notification ignored");
            }
            (None, Ok(_)) => {}
        }
    }

    async fn perform(&mut self, method: &str, input: Value) -> Result<Value, RpcError> {
        let role = self.session.identity.role;
        let plugin = self.session.identity.plugin.clone();
        let refuse = || {
            Err(RpcError::new(
                code::FORBIDDEN,
                format!("a {} cannot use `{method}`", role_name(role)),
            ))
        };

        match method {
            "ready" => {
                if role != Role::Logic {
                    return refuse();
                }
                if let Some(plugin) = self.shared.lock().plugins.get(&plugin) {
                    plugin.ready.send_replace(Some(Arc::clone(&self.session)));
                }
                self.shared.set_status(&plugin, Status::Running);
                Ok(Value::Null)
            }
            "unsubscribe" => {
                let Subscribed { subscription } = params(input)?;
                if let Some(task) = self.subscriptions.remove(&subscription) {
                    task.abort();
                }
                Ok(Value::Null)
            }

            "game.subscribe" => self.game_subscribe(params(input)?),
            "sources.subscribe" => Ok(self.sources_subscribe()),
            "game.send" => {
                if role == Role::Scene {
                    return refuse();
                }
                let GameSend { source, command } = params(input)?;
                let core = &self.shared.core;
                let source = source
                    .or_else(|| self.session.identity.source.clone())
                    .or_else(|| core.active())
                    .ok_or_else(|| RpcError::new(code::NO_GAME, "no game is followed"))?;
                core.send(&source, plugin.as_str(), command).await.map_err(
                    |error| match error {
                        CommandError::Invalid(error) => {
                            RpcError::new(code::INVALID_PARAMS, error.to_string())
                        }
                        CommandError::Refused => RpcError::new(code::FORBIDDEN, error.to_string()),
                        error => RpcError::new(code::NO_GAME, error.to_string()),
                    },
                )?;
                Ok(Value::Null)
            }

            "pcs.suggest" => {
                if role != Role::Logic {
                    return refuse();
                }
                let PcsSuggest { mut pcs } = params(input)?;
                pcs.truncate(MOST_SUGGESTED_PCS);
                self.shared.lock().suggested_pcs.insert(plugin, pcs);
                self.shared.changed();
                Ok(Value::Null)
            }

            "data.publish" => {
                if role != Role::Logic {
                    return refuse();
                }
                self.publish(params(input)?)
            }
            "data.subscribe" => self.data_subscribe(params(input)?),
            "shortcuts.subscribe" => Ok(self.shortcuts_subscribe()),
            "extensions.subscribe" => self.extensions_subscribe(params(input)?),

            "storage.get" | "storage.set" | "storage.delete" | "storage.keys" => {
                if role == Role::Scene {
                    return refuse();
                }
                self.storage(method, input).await
            }
            // Not for pages: what they show may end up on a stream.
            "secrets.get" | "secrets.set" | "secrets.delete" => {
                if role != Role::Logic {
                    return refuse();
                }
                self.secrets(method, input).await
            }
            "pages.setVariants" => {
                if role != Role::Logic {
                    return refuse();
                }
                let PageVariants {
                    page,
                    variants,
                    remove,
                } = params(input)?;
                let shared = Arc::clone(&self.shared);
                on_disk(move || {
                    shared
                        .set_variants(&plugin, &page, &variants, remove)
                        .map(|()| Value::Null)
                })
                .await
            }
            "pages.open" => {
                if role == Role::Scene {
                    return refuse();
                }
                let PageOpen { page } = params(input)?;
                self.shared.open_page(&plugin, &page)?;
                Ok(Value::Null)
            }
            "pages.address" | "pages.renewAddress" => {
                if role == Role::Scene {
                    return refuse();
                }
                let PageAddress { page, variant } = params(input)?;
                let shared = Arc::clone(&self.shared);
                let renew = method == "pages.renewAddress";
                let Identity { link, source, .. } = self.session.identity.clone();
                on_disk(move || {
                    let variant = variant.as_deref();
                    let url = if renew {
                        shared.renew_scene_url(&plugin, &page, variant)
                    } else if link == Opened::InGame {
                        let kind = PageKind::Scene;
                        shared.in_game_url(&plugin, &page, variant, kind, source.as_ref())
                    } else {
                        shared.scene_url(&plugin, &page, variant)
                    };
                    Ok(Value::String(url?))
                })
                .await
            }
            "log" => {
                let Log { level, message } = params(input)?;
                let role = role_name(role);
                match level {
                    LogLevel::Debug => tracing::debug!(%plugin, role, "{message}"),
                    LogLevel::Info => tracing::info!(%plugin, role, "{message}"),
                    LogLevel::Warn => tracing::warn!(%plugin, role, "{message}"),
                    LogLevel::Error => tracing::error!(%plugin, role, "{message}"),
                }
                Ok(Value::Null)
            }
            _ => Err(RpcError::new(
                code::UNKNOWN_METHOD,
                format!("there is no method `{method}`"),
            )),
        }
    }

    fn subscribe<F>(&mut self, task: impl FnOnce(u64, Notifier) -> F) -> Value
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let subscription = self.next_subscription;
        self.next_subscription += 1;
        let task = task(subscription, Notifier(self.session.outgoing.clone()));
        let (start, started) = oneshot::channel();
        self.start = Some(start);
        let task = self.tasks.spawn(async move {
            if started.await.is_ok() {
                task.await;
            }
        });
        self.subscriptions.insert(subscription, task);
        to_value(&Subscribed { subscription })
    }

    fn game_subscribe(&mut self, options: GameSubscribe) -> Result<Value, RpcError> {
        let own = self.session.identity.source.clone();
        let sources = match options.source.as_str() {
            "active" => own.map_or(Sources::Active, Sources::Only),
            "all" => Sources::All,
            source => Sources::Only(SourceId(source.into())),
        };
        let states = options.max_rate != Some(0.0);
        let state_interval = match options.max_rate {
            Some(rate) if rate > 0.0 => Duration::try_from_secs_f64(1.0 / rate)
                .map_err(|error| RpcError::new(code::INVALID_PARAMS, error.to_string()))?,
            Some(0.0) => Duration::from_secs(1),
            None => Duration::ZERO,
            Some(_) => {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "`maxRate` cannot be negative",
                ));
            }
        };
        let mut updates = self.shared.core.subscribe(SubscribeOptions {
            sources,
            state_interval,
            raw: options.raw,
        });
        Ok(self.subscribe(|subscription, notifier| async move {
            while let Some(update) = updates.next().await {
                let sent = match update {
                    Update::State { .. } if !states => true,
                    Update::State { source, state } => {
                        let state = GameStateChanged {
                            subscription,
                            source,
                            state: (*state).clone(),
                        };
                        notifier.send("game.state", &state).await
                    }
                    Update::Event { source, event } => {
                        let event = GameHappened {
                            subscription,
                            source,
                            event: (*event).clone(),
                        };
                        notifier.send("game.event", &event).await
                    }
                    Update::Raw { source, message } => {
                        let raw = GameRaw {
                            subscription,
                            source,
                            event: message.event.clone(),
                            data: message.data.clone(),
                        };
                        notifier.send("game.raw", &raw).await
                    }
                    Update::Lost(count) => {
                        let lost = GameLost {
                            subscription,
                            count,
                        };
                        notifier.send("game.lost", &lost).await
                    }
                };
                if !sent {
                    return;
                }
            }
        }))
    }

    fn sources_subscribe(&mut self) -> Value {
        let mut lists = self.shared.core.watch_sources();
        lists.mark_changed();
        let own = self.session.identity.source.clone();
        self.subscribe(|subscription, notifier| async move {
            while lists.changed().await.is_ok() {
                let mut sources = lists.borrow_and_update().clone();
                if let Some(own) = &own {
                    for source in &mut sources {
                        source.active = source.id == *own;
                    }
                }
                let changed = SourcesChanged {
                    subscription,
                    sources,
                };
                if !notifier.send("sources.changed", &changed).await {
                    return;
                }
            }
        })
    }

    /// Gives the shortcuts of the plugin, then what the user presses.
    fn shortcuts_subscribe(&mut self) -> Value {
        let plugin = self.session.identity.plugin.clone();
        let shared = Arc::clone(&self.shared);
        let mut presses = shared.presses.subscribe();
        let mut changes = shared.changes.subscribe();
        changes.mark_changed();
        self.subscribe(|subscription, notifier| async move {
            let mut last = None;
            loop {
                let sent = tokio::select! {
                    // In this order, so that the list comes first.
                    biased;
                    Ok(()) = changes.changed() => {
                        let package = shared.lock().plugins.get(&plugin).map(|p| p.package.clone());
                        let Some(package) = package else { return };
                        let shortcuts = match shared.shortcuts(&package.manifest) {
                            Ok(shortcuts) => shortcuts,
                            Err(error) => {
                                tracing::error!(%error, "the shortcuts cannot be read");
                                continue;
                            }
                        };
                        if last.as_ref() == Some(&shortcuts) {
                            continue;
                        }
                        last = Some(shortcuts.clone());
                        let changed = ShortcutsChanged { subscription, shortcuts };
                        notifier.send("shortcuts.changed", &changed).await
                    }
                    pressed = presses.recv() => match pressed {
                        Ok(id) if id.plugin == plugin => {
                            let pressed = ShortcutPressed { subscription, shortcut: id.shortcut };
                            notifier.send("shortcuts.pressed", &pressed).await
                        }
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return,
                    },
                };
                if !sent {
                    return;
                }
            }
        })
    }

    fn publish(&self, DataPublish { item, value }: DataPublish) -> Result<Value, RpcError> {
        let plugin = &self.session.identity.plugin;
        let provider = self.shared.provider(plugin, None, &item.contract)?;
        let Some((_, contract)) = provider.filter(|(provider, _)| provider == plugin) else {
            return Err(RpcError::new(
                code::FORBIDDEN,
                format!("{plugin} does not provide {}", item.contract),
            ));
        };
        let schema = contract
            .data
            .get(&item.item)
            .ok_or_else(|| no_such_item(&item))?;
        if let Some(problem) = mismatch(schema, &value) {
            return Err(RpcError::new(code::CONTRACT, format!("{item}: {problem}")));
        }
        self.shared
            .data(&item, |data| data.send_replace(Some(Arc::new(value))));
        Ok(Value::Null)
    }

    fn data_subscribe(
        &mut self,
        DataSubscribe { item, on_behalf_of }: DataSubscribe,
    ) -> Result<Value, RpcError> {
        let provider = self.shared.provider(
            &self.session.identity.plugin,
            on_behalf_of.as_ref(),
            &item.contract,
        )?;
        let is_own = provider
            .as_ref()
            .is_some_and(|(provider, _)| *provider == *accounts::CORE);
        if is_own && self.session.identity.role == Role::Scene {
            return Err(RpcError::new(
                code::FORBIDDEN,
                format!("{item} is not open to scenes"),
            ));
        }
        if provider.is_some_and(|(_, contract)| !contract.data.contains_key(&item.item)) {
            return Err(no_such_item(&item));
        }
        let mut values = self.shared.data(&item, watch::Sender::subscribe);
        values.mark_changed();
        Ok(self.subscribe(|subscription, notifier| async move {
            // A slow reader skips values, and always ends up with the last one.
            while values.changed().await.is_ok() {
                let value = values.borrow_and_update().clone();
                if let Some(value) = value {
                    let changed = DataChanged {
                        subscription,
                        item: item.clone(),
                        value: (*value).clone(),
                    };
                    if !notifier.send("data.changed", &changed).await {
                        return;
                    }
                }
            }
        }))
    }

    fn extensions_subscribe(
        &mut self,
        ExtensionsSubscribe { point }: ExtensionsSubscribe,
    ) -> Result<Value, RpcError> {
        let provider =
            self.shared
                .provider(&self.session.identity.plugin, None, &point.contract)?;
        if provider.is_some_and(|(_, contract)| !contract.points.contains_key(&point.item)) {
            return Err(no_such_item(&point));
        }
        let mut resolutions = self.shared.resolution.subscribe();
        resolutions.mark_changed();
        Ok(self.subscribe(|subscription, notifier| async move {
            let mut last = None;
            while resolutions.changed().await.is_ok() {
                let resolution = resolutions.borrow_and_update().clone();
                let entries = resolution
                    .extensions
                    .get(&point)
                    .cloned()
                    .unwrap_or_default();
                if last.as_ref() == Some(&entries) {
                    continue;
                }
                last = Some(entries.clone());
                let changed = ExtensionsChanged {
                    subscription,
                    point: point.clone(),
                    entries,
                };
                if !notifier.send("extensions.changed", &changed).await {
                    return;
                }
            }
        }))
    }

    async fn storage(&self, method: &str, input: Value) -> Result<Value, RpcError> {
        let shared = Arc::clone(&self.shared);
        let plugin = self.session.identity.plugin.clone();
        let work: Box<dyn FnOnce() -> Result<Value, StoreError> + Send> = match method {
            "storage.set" => {
                let StorageSet { key, value } = params(input)?;
                check(&key)?;
                Box::new(move || {
                    shared.storage.set(&plugin, &key, &value)?;
                    Ok(Value::Null)
                })
            }
            "storage.keys" => {
                let StorageKeys { prefix } = params(input)?;
                Box::new(move || Ok(json!(shared.storage.keys(&plugin, &prefix)?)))
            }
            _ => {
                let StorageKey { key } = params(input)?;
                check(&key)?;
                if method == "storage.get" {
                    Box::new(move || Ok(shared.storage.get(&plugin, &key)?.unwrap_or_default()))
                } else {
                    Box::new(move || Ok(shared.storage.delete(&plugin, &key)?.into()))
                }
            }
        };
        on_disk(|| work().map_err(broken)).await
    }

    async fn secrets(&self, method: &str, input: Value) -> Result<Value, RpcError> {
        // The system may have to ask the user, or may keep nothing.
        let unavailable = |error: SecretError| RpcError::new(code::UNAVAILABLE, error.to_string());
        let shared = Arc::clone(&self.shared);
        let plugin = self.session.identity.plugin.clone();
        if method == "secrets.set" {
            let SecretSet { key, value } = params(input)?;
            check(&key)?;
            return on_disk(move || {
                let locked = shared
                    .secrets
                    .lock(&plugin, &key, &value)
                    .map_err(unavailable)?;
                shared
                    .storage
                    .set_secret(&plugin, &key, &locked)
                    .map_err(broken)?;
                Ok(Value::Null)
            })
            .await;
        }
        let SecretKey { key } = params(input)?;
        check(&key)?;
        let is_get = method == "secrets.get";
        on_disk(move || {
            if !is_get {
                return Ok(shared
                    .storage
                    .delete_secret(&plugin, &key)
                    .map_err(broken)?
                    .into());
            }
            let Some(locked) = shared.storage.secret(&plugin, &key).map_err(broken)? else {
                return Ok(Value::Null);
            };
            Ok(shared
                .secrets
                .unlock(&plugin, &key, &locked)
                .map_err(unavailable)?
                .into())
        })
        .await
    }
}

fn check(key: &str) -> Result<(), RpcError> {
    let valid = !key.is_empty() && key.len() <= LONGEST_KEY;
    valid.then_some(()).ok_or_else(|| {
        RpcError::new(
            code::INVALID_PARAMS,
            format!("a key has between 1 and {LONGEST_KEY} bytes"),
        )
    })
}

fn broken(error: StoreError) -> RpcError {
    RpcError::new(code::INTERNAL, error.to_string())
}

/// The disk may be slow, which must not hold up everyone else.
async fn on_disk(
    work: impl FnOnce() -> Result<Value, RpcError> + Send + 'static,
) -> Result<Value, RpcError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| RpcError::new(code::INTERNAL, error.to_string()))?
}

/// Sends the updates of a subscription.
struct Notifier(mpsc::Sender<Packet>);

impl Notifier {
    /// Waits when the client is slow. Returns `false` once it is gone.
    async fn send(&self, method: &str, params: &impl Serialize) -> bool {
        let packet = Packet::notification(method, to_value(params));
        self.0.send(packet).await.is_ok()
    }
}

impl Shared {
    /// Asks the user of another PC to install the plugin that calls.
    async fn propose(&self, caller: &Identity, input: Value) -> Result<Value, RpcError> {
        if caller.role == Role::Scene {
            return Err(RpcError::new(
                code::FORBIDDEN,
                "a scene cannot use `pcs.propose`",
            ));
        }
        let PcsPropose { source } = params(input)?;
        let source = self.game_named(caller, source)?;
        if source == SourceId::local() {
            return Err(RpcError::new(code::INVALID_PARAMS, "this is this PC"));
        }
        self.core.propose(&source, caller.plugin.clone()).await?;
        Ok(Value::Null)
    }

    /// The game that a client means, which may be the active one.
    fn game_named(&self, caller: &Identity, source: SourceId) -> Result<SourceId, RpcError> {
        if source.0 != "active" {
            return Ok(source);
        }
        let own = caller.source.clone();
        own.or_else(|| self.core.active())
            .ok_or_else(|| RpcError::new(code::NO_GAME, "no game is followed"))
    }

    /// Calls a function of another plugin, waiting for it to start if needed.
    async fn call(&self, caller: &Identity, call: FunctionCall) -> Result<Value, RpcError> {
        let source = call.source.map(|source| self.game_named(caller, source));
        let source = source.transpose()?;
        let allowed = call
            .timeout_ms
            .map_or(CALL_TIMEOUT, Duration::from_millis)
            .min(LONGEST_CALL);
        if let Some(source) = source.filter(|source| *source != SourceId::local()) {
            let plugin = call.on_behalf_of.as_ref().unwrap_or(&caller.plugin);
            // Nobody has to provide it here, but the manifest must mention it.
            self.provider(
                &caller.plugin,
                call.on_behalf_of.as_ref(),
                &call.item.contract,
            )?;
            let version = self.version_known_to(plugin, &call.item.contract)?;
            let call = RemoteCall {
                item: call.item,
                version,
                input: call.input,
                timeout_ms: allowed.as_millis() as u64,
                plugin: caller.plugin.clone(),
                role: caller.role,
            };
            return self.core.call_pc(&source, call).await;
        }

        let item = call.item;
        let (provider, contract) = self
            .provider(&caller.plugin, call.on_behalf_of.as_ref(), &item.contract)?
            .ok_or_else(|| unavailable(&item, "no active plugin provides it"))?;
        if provider == *accounts::CORE {
            return self.call_accounts(&caller.plugin, caller.role, &item, call.input);
        }
        let invoke = FunctionInvoke {
            item,
            input: call.input,
            caller: Caller {
                plugin: caller.plugin.clone(),
                role: caller.role,
                on_behalf_of: call.on_behalf_of,
                pc: None,
            },
        };
        self.invoke(&provider, &contract, invoke, allowed).await
    }

    /// Answers the calls of other PCs until the app closes.
    pub(crate) async fn answer_pcs(self: Arc<Self>, mut calls: mpsc::Receiver<IncomingCall>) {
        let mut running = JoinSet::new();
        loop {
            tokio::select! {
                incoming = calls.recv() => {
                    let Some(IncomingCall { call, caller, answer }) = incoming else {
                        return;
                    };
                    let shared = Arc::clone(&self);
                    running.spawn(async move {
                        answer.give(shared.call_from_pc(call, caller).await);
                    });
                }
                Some(_) = running.join_next() => {}
            }
        }
    }

    async fn call_from_pc(
        &self,
        call: RemoteCall,
        caller: RemoteCaller,
    ) -> Result<Value, RpcError> {
        let item = call.item;
        let missing = |reason: &str| {
            RpcError::new(
                code::MISSING_THERE,
                format!("{item} is not available on the other PC: {reason}"),
            )
        };
        let provider = {
            let resolution = self.resolution.borrow();
            resolution.providers.get(&item.contract).cloned()
        };
        let (provider, contract) =
            provider.ok_or_else(|| missing("no active plugin provides it"))?;
        // First, so that a stranger does not learn what is installed.
        if !caller.may_use(&provider) {
            return Err(RpcError::new(
                code::REFUSED_THERE,
                "the user of the other PC did not allow this plugin",
            ));
        }
        if !contract.contract.version.satisfies(call.version) {
            return Err(missing("its plugin is too old"));
        }
        let function = contract.contract.functions.get(&item.item);
        let function = function.ok_or_else(|| no_such_item(&item))?;
        if !function.remote || (call.role == Role::Scene && !function.scene) {
            return Err(RpcError::new(
                code::FORBIDDEN,
                format!("{item} is not open to other PCs"),
            ));
        }
        let invoke = FunctionInvoke {
            item: item.clone(),
            input: call.input,
            caller: Caller {
                plugin: call.plugin,
                role: call.role,
                on_behalf_of: None,
                pc: Some(caller.pc),
            },
        };
        let allowed = Duration::from_millis(call.timeout_ms).min(LONGEST_CALL);
        self.invoke(&provider, &contract, invoke, allowed).await
    }

    /// Has a plugin delete what the user made from one of its scenes.
    pub(crate) async fn remove_variant(
        &self,
        plugin: &Name,
        page: &str,
        variant: &str,
    ) -> Result<(), RpcError> {
        let key = (plugin.clone(), page.to_owned());
        let item = self.lock().removers.get(&key).cloned();
        let item = item.ok_or_else(|| {
            RpcError::new(
                code::UNKNOWN_ITEM,
                format!("{plugin} does not let the app delete a variant of `{page}`"),
            )
        })?;
        let contract = self.provided_by(plugin, &item)?;
        let invoke = FunctionInvoke {
            item,
            input: json!({ "id": variant }),
            // The user did it from the app, which the plugin sees as itself.
            caller: Caller {
                plugin: plugin.clone(),
                role: Role::Panel,
                on_behalf_of: None,
                pc: None,
            },
        };
        self.invoke(plugin, &contract, invoke, CALL_TIMEOUT)
            .await
            .map(drop)
    }

    /// Has a plugin run a function, once its caller is known to have the right.
    async fn invoke(
        &self,
        provider: &Name,
        contract: &LoadedContract,
        invoke: FunctionInvoke,
        allowed: Duration,
    ) -> Result<Value, RpcError> {
        let item = &invoke.item;
        let function = contract.contract.functions.get(&item.item);
        let function = function.ok_or_else(|| no_such_item(item))?;
        if invoke.caller.role == Role::Scene && !function.scene {
            return Err(RpcError::new(
                code::FORBIDDEN,
                format!("{item} is not open to scenes"),
            ));
        }
        if let Some(schema) = contract.inputs.get(&item.item)
            && let Some(problem) = mismatch(schema, &invoke.input)
        {
            return Err(RpcError::new(
                code::CONTRACT,
                format!("input of {item}: {problem}"),
            ));
        }

        let mut ready = {
            let state = self.lock();
            let plugin = state
                .plugins
                .get(provider)
                .ok_or_else(|| unavailable(item, "its plugin was removed"))?;
            if let Status::Failed { reason } = &plugin.status {
                return Err(unavailable(item, reason));
            }
            plugin.ready.subscribe()
        };
        let answer = timeout_at(Instant::now() + allowed, async {
            let session = ready
                .wait_for(Option::is_some)
                .await
                .ok()
                .and_then(|session| session.clone())
                .ok_or_else(|| unavailable(item, "its plugin was removed"))?;
            session.request("functions.invoke", to_value(&invoke)).await
        })
        .await
        .map_err(|_| RpcError::new(code::TIMEOUT, format!("{provider} did not answer in time")))?;

        let output = answer.map_err(|error| match error.code {
            code::UNAVAILABLE => error,
            _ => RpcError::new(code::FAILED, error.message),
        })?;
        if let Some(schema) = contract.outputs.get(&item.item)
            && let Some(problem) = mismatch(schema, &output)
        {
            return Err(RpcError::new(
                code::CONTRACT,
                format!("{provider} answered something unexpected to {item}: {problem}"),
            ));
        }
        Ok(output)
    }
}

fn unavailable(item: &ItemId, reason: &str) -> RpcError {
    RpcError::new(
        code::UNAVAILABLE,
        format!("{item} is not available: {reason}"),
    )
}

fn no_such_item(item: &impl std::fmt::Display) -> RpcError {
    RpcError::new(
        code::UNKNOWN_ITEM,
        format!("the contract has no `{item}` of this kind"),
    )
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Logic => "process",
        Role::Panel => "panel",
        Role::Scene => "scene",
    }
}

fn to_value(value: &impl Serialize) -> Value {
    // Everything sent holds only strings, numbers and lists.
    serde_json::to_value(value).unwrap_or_default()
}
