//! The part of the link that the app drives.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use bakingcore::{Core, Feed, FollowError, model::SourceId};
use bakingcore_api::names::Name;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
    time::{Instant, interval},
};

use crate::{
    address::{Address, InvalidAddress},
    connect,
    discovery::{Discovery, DiscoveryError},
    identity::{Identity, IdentityError, PeerId},
    listen,
    network::Listening,
    pairing::{CODE_LIFETIME, TRIES, new_code, read_code},
    store::{Saved, SavedPeer, Store, StoreError, clean, computer_name, first_launch},
};

/// What this PC and another one do for each other. Everything is off by default.
/// Each PC decides for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Permissions {
    /// The other PC receives the state and the events of the game running here.
    pub share_game: bool,
    /// The other PC can also send commands to that game, and use the functions
    /// that the plugins of this PC open to others. Has no effect without
    /// `share_game`.
    pub accept_commands: bool,
    /// The game of the other PC becomes a source here.
    pub follow_game: bool,
}

/// A paired PC, as shown to the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: PeerId,
    pub name: String,
    /// How the core and the plugins call its game, when it is followed.
    pub source: SourceId,
    /// Where this PC reaches it. Without one, it is up to the other to connect.
    pub address: Option<String>,
    pub permissions: Permissions,
    /// The plugins of this PC that it can use, besides those that it can use
    /// because it sends commands.
    pub plugins: BTreeSet<Name>,
    /// Those that it asks this PC to install, until the user chooses.
    pub proposed: BTreeSet<Name>,
    pub status: PeerStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PeerStatus {
    Connected {
        address: SocketAddr,
        /// What the other PC allows.
        shares_game: bool,
        accepts_commands: bool,
    },
    Offline {
        /// Why the last attempt failed, if this PC made one.
        problem: Option<Problem>,
    },
}

/// Why another PC cannot be reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "type", content = "message", rename_all = "camelCase")]
pub enum Problem {
    #[error("the PC does not answer: {0}")]
    Unreachable(String),
    #[error("another PC answers at this address")]
    WrongPc,
    #[error("that PC no longer knows this one: pair them again")]
    NotPaired,
    #[error("the two PCs have versions of BakingCore that do not go together")]
    Version,
    #[error("the connection was lost: {0}")]
    Lost(String),
}

/// A code to type on the other PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    /// Such as `1234-5678`.
    pub code: String,
    /// Milliseconds since the Unix epoch.
    pub expires_at: u64,
}

/// Whether other PCs can reach this one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenStatus {
    /// What the user chose. No port is open without it.
    pub listening: Option<Listening>,
    /// Addresses to type on the other PC. Empty when the chosen network is not
    /// there at the moment.
    pub addresses: Vec<SocketAddr>,
    pub problem: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Identity(String),
    #[error(transparent)]
    Address(#[from] InvalidAddress),
    #[error("this PC must wait for connections before it can show a code")]
    NotListening,
    #[error("there is no such PC")]
    UnknownPeer,
}

impl From<IdentityError> for LinkError {
    fn from(error: IdentityError) -> Self {
        Self::Identity(error.to_string())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PairError {
    #[error(transparent)]
    Address(#[from] InvalidAddress),
    #[error("a code has eight digits")]
    InvalidCode,
    #[error("the PC does not answer: {0}")]
    Unreachable(String),
    #[error("the other PC shows no code, or it has expired")]
    NotPairing,
    #[error("this is not the code shown by the other PC")]
    WrongCode,
    #[error("this address is the one of this PC")]
    SamePc,
    #[error("the two PCs have versions of BakingCore that do not go together")]
    Version,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Links this PC to others until it is stopped or dropped.
pub struct Link {
    shared: Arc<Shared>,
    stop: Option<oneshot::Sender<()>>,
    root: JoinHandle<()>,
}

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(crate) struct Shared {
    pub(crate) core: Core,
    pub(crate) identity: Identity,
    /// Counts changes to anything the app can show.
    changes: watch::Sender<u64>,
    tasks: mpsc::UnboundedSender<Task>,
    state: Mutex<State>,
}

pub(crate) struct State {
    store: Store,
    pub(crate) saved: Saved,
    pub(crate) peers: BTreeMap<PeerId, Live>,
    pub(crate) pairing: Option<Pairing>,
    pub(crate) bound: Vec<SocketAddr>,
    pub(crate) listen_problem: Option<String>,
    next_number: u64,
}

/// What a paired PC is doing.
pub(crate) struct Live {
    /// Tells apart two pairings with the same PC.
    pub(crate) number: u64,
    /// Present when its game is followed.
    pub(crate) feed: Option<Feed>,
    pub(crate) session: Option<Session>,
    pub(crate) problem: Option<Problem>,
    /// Plugins that it asks to install here.
    pub(crate) proposed: BTreeSet<Name>,
    /// Those that the user refused, until the app closes.
    pub(crate) refused: BTreeSet<Name>,
}

/// The connection in use with another PC.
pub(crate) struct Session {
    pub(crate) number: u64,
    /// This PC made the connection.
    dialed: bool,
    address: SocketAddr,
    close: Arc<Notify>,
    /// The other PC has said what it allows.
    pub(crate) ready: bool,
    pub(crate) shares_game: bool,
    pub(crate) accepts_commands: bool,
    /// Its version lets plugins call those of the other PC.
    pub(crate) takes_calls: bool,
}

/// A code shown at the moment.
pub(crate) struct Pairing {
    pub(crate) number: u64,
    /// As the user reads it.
    code: String,
    pub(crate) expires: Instant,
    expires_at: u64,
    pub(crate) tries: u8,
    pub(crate) permissions: Permissions,
}

impl Pairing {
    pub(crate) fn digits(&self) -> String {
        read_code(&self.code).unwrap_or_default()
    }
}

impl Link {
    /// Reads what is kept in `folder`, then connects to the PCs already paired.
    /// No port is opened, unless the user asked for it earlier.
    ///
    /// Must be called from within a Tokio runtime.
    pub fn start(core: Core, folder: &Path) -> Result<Self, LinkError> {
        let (store, saved) = Store::open(folder)?;
        let saved = match saved {
            Some(saved) => saved,
            None => {
                let saved = first_launch()?;
                store.save(&saved)?;
                saved
            }
        };
        let identity = Identity::new(&saved.credentials)?;
        let (tasks, queue) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            core,
            identity,
            changes: watch::Sender::default(),
            tasks,
            state: Mutex::new(State {
                store,
                saved,
                peers: BTreeMap::new(),
                pairing: None,
                bound: Vec::new(),
                listen_problem: None,
                next_number: 1,
            }),
        });

        let ids: Vec<_> = {
            let state = shared.lock();
            state
                .saved
                .peers
                .iter()
                .map(|peer| peer.id.clone())
                .collect()
        };
        for id in ids {
            shared.bring_to_life(&id);
        }
        shared.spawn(listen::run(Arc::clone(&shared)));
        shared.spawn(tidy(Arc::clone(&shared)));
        let (stop, stopped) = oneshot::channel();
        let root = tokio::spawn(run(queue, stopped));
        Ok(Self {
            shared,
            stop: Some(stop),
            root,
        })
    }

    /// Ends every connection.
    pub async fn stop(mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = (&mut self.root).await;
    }

    /// Wakes up each time something here has changed.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.shared.changes.subscribe()
    }

    pub fn id(&self) -> &PeerId {
        &self.shared.identity.id
    }

    /// How this PC introduces itself.
    pub fn name(&self) -> String {
        self.shared.lock().saved.name.clone()
    }

    /// Changes the name of this PC. An empty one gives back that of the system.
    /// The others learn it at the next connection.
    pub fn set_name(&self, name: &str) -> Result<(), LinkError> {
        let name = Some(clean(name)).filter(|name| !name.is_empty());
        self.shared
            .edit(|saved| saved.name = name.unwrap_or_else(computer_name))?;
        Ok(())
    }

    /// Chooses where other PCs can reach this one. `None` closes the port and
    /// ends the connections that other PCs made.
    pub fn listen(&self, listening: Option<Listening>) -> Result<(), LinkError> {
        let closed = listening.is_none();
        self.shared.edit(|saved| {
            saved.listening = listening;
            saved.on_demand = false;
        })?;
        if closed {
            self.close_pairing();
            self.shared.close_sessions(|session| !session.dialed);
        }
        Ok(())
    }

    /// Opens the port if needed, then shows a code as
    /// [`open_pairing`](Self::open_pairing) does. The port closes by itself once
    /// there is no code to use and no paired PC that needs it. PCs that are
    /// already paired notice nothing.
    pub fn accept_new(
        &self,
        listening: Listening,
        permissions: Permissions,
    ) -> Result<PairingCode, LinkError> {
        // First, so that the port has a reason to stay open.
        self.shared.edit(|saved| {
            saved.listening = Some(listening);
            saved.paused = false;
        })?;
        let code = self.open_pairing(permissions)?;
        self.shared.edit(|saved| saved.on_demand = true)?;
        Ok(code)
    }

    /// Changes from which networks the paired PCs come, if any can.
    pub fn move_listening(&self, listening: Listening) -> Result<(), LinkError> {
        self.shared.edit(|saved| {
            if saved.listening.is_some() {
                saved.listening = Some(listening);
            }
        })?;
        Ok(())
    }

    /// Whether the user stopped every connection.
    pub fn paused(&self) -> bool {
        self.shared.lock().saved.paused
    }

    /// Stops every connection with other PCs, or lets them come back. The PCs
    /// stay paired.
    pub fn set_paused(&self, paused: bool) -> Result<(), LinkError> {
        self.shared.edit(|saved| saved.paused = paused)?;
        if paused {
            self.close_pairing();
            self.shared.close_sessions(|_| true);
        }
        Ok(())
    }

    pub fn listening(&self) -> ListenStatus {
        let state = self.shared.lock();
        ListenStatus {
            listening: state.saved.listening.clone(),
            addresses: state.bound.clone(),
            problem: state.listen_problem.clone(),
        }
    }

    /// Looks for PCs that wait for connections on the same local network, while
    /// the user chooses one. Those reached through Tailscale do not show up:
    /// their address has to be typed.
    pub fn discover(&self) -> Result<Discovery, DiscoveryError> {
        Discovery::start(self.id().clone())
    }

    /// Shows a code to type on the other PC, together with one of the addresses
    /// of [`listening`](Self::listening). It works once, for ten minutes, and
    /// replaces the previous one. `permissions` will apply to the PC that uses
    /// it.
    pub fn open_pairing(&self, permissions: Permissions) -> Result<PairingCode, LinkError> {
        let mut state = self.shared.lock();
        if state.saved.listening.is_none() {
            return Err(LinkError::NotListening);
        }
        let code = new_code();
        let expires_at = now() + CODE_LIFETIME.as_millis() as u64;
        state.pairing = Some(Pairing {
            number: state.number(),
            code: code.clone(),
            expires: Instant::now() + CODE_LIFETIME,
            expires_at,
            tries: TRIES,
            permissions,
        });
        drop(state);
        self.shared.changed();
        Ok(PairingCode { code, expires_at })
    }

    /// The code to show. It goes away once used, expired, or after five wrong
    /// tries.
    pub fn pairing(&self) -> Option<PairingCode> {
        let state = self.shared.lock();
        state.pairing.as_ref().map(|pairing| PairingCode {
            code: pairing.code.clone(),
            expires_at: pairing.expires_at,
        })
    }

    pub fn close_pairing(&self) {
        if self.shared.lock().pairing.take().is_some() {
            self.shared.changed();
        }
    }

    /// Pairs with the PC at this address, which shows this code. From then on,
    /// this PC connects to it by itself.
    pub async fn pair(
        &self,
        address: &str,
        code: &str,
        permissions: Permissions,
    ) -> Result<PeerId, PairError> {
        let address: Address = address.parse()?;
        let digits = read_code(code).ok_or(PairError::InvalidCode)?;
        connect::pair(&self.shared, address, &digits, permissions).await
    }

    /// The paired PCs, in the order they were added.
    pub fn peers(&self) -> Vec<Peer> {
        let state = self.shared.lock();
        let peers = state.saved.peers.iter();
        peers
            .map(|saved| {
                let live = state.peers.get(&saved.id);
                let status = match live.and_then(|live| live.session.as_ref().filter(|s| s.ready)) {
                    Some(session) => PeerStatus::Connected {
                        address: session.address,
                        shares_game: session.shares_game,
                        accepts_commands: session.accepts_commands,
                    },
                    None => PeerStatus::Offline {
                        problem: live.and_then(|live| live.problem.clone()),
                    },
                };
                Peer {
                    id: saved.id.clone(),
                    name: saved.name.clone(),
                    source: saved.id.source(),
                    address: saved.address.clone(),
                    permissions: saved.permissions,
                    plugins: saved.plugins.clone(),
                    proposed: live.map(|live| live.proposed.clone()).unwrap_or_default(),
                    status,
                }
            })
            .collect()
    }

    /// Changes what this PC and another do for each other, at once.
    pub fn set_permissions(
        &self,
        peer: &PeerId,
        permissions: Permissions,
    ) -> Result<(), LinkError> {
        self.edit_peer(peer, |saved| saved.permissions = permissions)?;
        self.shared.update_feed(peer);
        self.shared.changed();
        Ok(())
    }

    /// Lets a PC use a plugin of this one, or no longer. Answers its proposal, if
    /// it made one.
    pub fn allow_plugin(
        &self,
        peer: &PeerId,
        plugin: &Name,
        allowed: bool,
    ) -> Result<(), LinkError> {
        self.edit_peer(peer, |saved| {
            if allowed {
                saved.plugins.insert(plugin.clone());
            } else {
                saved.plugins.remove(plugin);
            }
        })?;
        if let Some(live) = self.shared.lock().peers.get_mut(peer) {
            let answered = live.proposed.remove(plugin);
            if allowed {
                live.refused.remove(plugin);
            } else if answered {
                live.refused.insert(plugin.clone());
            }
        }
        self.shared.changed();
        Ok(())
    }

    /// Changes how a PC is called here. An empty name gives back the one that it
    /// gives itself, at the next connection.
    pub fn rename(&self, peer: &PeerId, name: &str) -> Result<(), LinkError> {
        let name = clean(name);
        self.edit_peer(peer, |saved| {
            saved.renamed = !name.is_empty();
            if saved.renamed {
                saved.name.clone_from(&name);
            }
        })?;
        if !name.is_empty() {
            self.shared.core.set_name(&peer.source(), &name);
        }
        Ok(())
    }

    /// Changes where to reach a PC. Without an address, this PC waits for the
    /// other to connect.
    pub fn set_address(&self, peer: &PeerId, address: Option<&str>) -> Result<(), LinkError> {
        let address = address.map(str::parse::<Address>).transpose()?;
        self.edit_peer(peer, |saved| {
            saved.address = address.map(|address| address.to_string());
        })
    }

    /// Undoes the pairing. The other PC learns it if it is connected, and can no
    /// longer connect in any case.
    pub fn forget(&self, peer: &PeerId) -> Result<(), LinkError> {
        self.shared.require(peer)?;
        self.shared
            .edit(|saved| saved.peers.retain(|saved| saved.id != *peer))?;
        // The connection sees that the PC is gone, and says so before it ends.
        self.shared.lock().peers.remove(peer);
        self.shared.changed();
        Ok(())
    }

    fn edit_peer(&self, peer: &PeerId, edit: impl FnOnce(&mut SavedPeer)) -> Result<(), LinkError> {
        self.shared.require(peer)?;
        self.shared.edit(|saved| {
            if let Some(saved) = saved.peer_mut(peer) {
                edit(saved);
            }
        })?;
        Ok(())
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.root.abort();
        // The games of other PCs go away without waiting for the tasks to end.
        self.shared.lock().peers.clear();
    }
}

impl Shared {
    /// The content stays coherent even if a thread panicked while holding it.
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn changed(&self) {
        self.changes.send_modify(|count| *count += 1);
    }

    pub(crate) fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Runs a task until it ends or the link stops.
    pub(crate) fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        let _ = self.tasks.send(Box::pin(task));
    }

    /// Changes what is kept. If it cannot be written, nothing changes.
    pub(crate) fn edit(&self, edit: impl FnOnce(&mut Saved)) -> Result<(), StoreError> {
        {
            let mut state = self.lock();
            let mut saved = state.saved.clone();
            edit(&mut saved);
            state.store.save(&saved)?;
            state.saved = saved;
        }
        self.changed();
        Ok(())
    }

    fn close_sessions(&self, which: impl Fn(&Session) -> bool) {
        for live in self.lock().peers.values() {
            if let Some(session) = live.session.as_ref().filter(|session| which(session)) {
                session.close.notify_one();
            }
        }
    }

    fn require(&self, peer: &PeerId) -> Result<(), LinkError> {
        let known = self.lock().saved.peer(peer).is_some();
        known.then_some(()).ok_or(LinkError::UnknownPeer)
    }

    /// Remembers a PC that proved it knows the code.
    pub(crate) fn add_peer(
        self: &Arc<Self>,
        id: &PeerId,
        name: &str,
        address: Option<String>,
        permissions: Permissions,
    ) -> Result<(), StoreError> {
        self.edit(|saved| match saved.peer_mut(id) {
            Some(known) => {
                known.permissions = permissions;
                known.address = address.or(known.address.take());
            }
            None => saved.peers.push(SavedPeer {
                id: id.clone(),
                name: name.into(),
                renamed: false,
                address,
                permissions,
                plugins: BTreeSet::new(),
            }),
        })?;
        self.bring_to_life(id);
        Ok(())
    }

    /// Remembers where a PC was found, if it moved.
    pub(crate) fn keep_address(&self, id: &PeerId, address: &Address) {
        let address = address.to_string();
        let moved = {
            let state = self.lock();
            let known = state.saved.peer(id).and_then(|peer| peer.address.as_ref());
            known.is_some_and(|known| *known != address)
        };
        if moved {
            let kept = self.edit(|saved| {
                if let Some(peer) = saved.peer_mut(id) {
                    peer.address = Some(address);
                }
            });
            if let Err(error) = kept {
                tracing::warn!(%error, "the new address of a PC was not kept");
            }
        }
    }

    /// Follows the game of a paired PC if asked, and connects to it.
    fn bring_to_life(self: &Arc<Self>, id: &PeerId) {
        let number = {
            let mut state = self.lock();
            let number = state.number();
            if state.peers.contains_key(id) {
                None
            } else {
                let live = Live {
                    number,
                    feed: None,
                    session: None,
                    problem: None,
                    proposed: BTreeSet::new(),
                    refused: BTreeSet::new(),
                };
                state.peers.insert(id.clone(), live);
                Some(number)
            }
        };
        self.update_feed(id);
        if let Some(number) = number {
            self.spawn(connect::keep_connected(
                Arc::clone(self),
                id.clone(),
                number,
            ));
        }
        self.changed();
    }

    /// Adds or removes the game of a PC, following what the user chose.
    fn update_feed(&self, id: &PeerId) {
        let mut state = self.lock();
        let State { saved, peers, .. } = &mut *state;
        let (Some(saved), Some(live)) = (saved.peer(id), peers.get_mut(id)) else {
            return;
        };
        if !saved.permissions.follow_game {
            live.feed = None;
        } else if live.feed.is_none() {
            match self.core.feed(id.source(), &saved.name) {
                Ok(feed) => live.feed = Some(feed),
                Err(error @ FollowError::AlreadyFollowed(_)) => {
                    tracing::error!(peer = %saved.name, %error, "the game cannot be followed");
                }
            }
        }
    }

    /// Makes a connection the one in use with a PC. Returns `None` when another
    /// one is to be kept instead.
    pub(crate) fn register(
        self: &Arc<Self>,
        id: &PeerId,
        dialed: bool,
        address: SocketAddr,
        name: &str,
    ) -> Option<Registered> {
        let mut state = self.lock();
        let number = state.number();
        let State { saved, peers, .. } = &mut *state;
        // It was on its way when the user stopped everything.
        if saved.paused {
            return None;
        }
        let live = peers.get_mut(id)?;
        let known = saved.peer(id)?;
        if let Some(current) = &live.session {
            // Both PCs may connect to each other at the same time. They have to
            // keep the same connection: the one made by the smallest identifier.
            let preferred = dialed == (self.identity.id < *id);
            if current.dialed != dialed && !preferred {
                return None;
            }
            current.close.notify_one();
            if let Some(feed) = &mut live.feed {
                feed.disconnect();
            }
        }
        let close = Arc::new(Notify::new());
        live.problem = None;
        live.session = Some(Session {
            number,
            dialed,
            address,
            close: Arc::clone(&close),
            ready: false,
            shares_game: false,
            accepts_commands: false,
            takes_calls: false,
        });
        let new_name = (!known.renamed && !name.is_empty() && known.name != name).then_some(name);
        drop(state);

        tracing::info!(peer = name, %address, "connected to another PC");
        if let Some(name) = new_name {
            let renamed = self.edit(|saved| {
                if let Some(peer) = saved.peer_mut(id) {
                    peer.name = name.into();
                }
            });
            if let Err(error) = renamed {
                tracing::warn!(%error, "the new name of a PC was not kept");
            }
            self.core.set_name(&id.source(), name);
        }
        self.changed();
        Some(Registered {
            shared: Arc::clone(self),
            peer: id.clone(),
            number,
            close,
        })
    }
}

/// Keeps a connection as the one in use, until dropped.
pub(crate) struct Registered {
    pub(crate) shared: Arc<Shared>,
    pub(crate) peer: PeerId,
    number: u64,
    /// Asks the connection to end, since another one replaces it.
    pub(crate) close: Arc<Notify>,
}

impl Registered {
    /// Reaches the PC's state, unless another connection has taken over or the
    /// PC was forgotten.
    pub(crate) fn with<T>(&self, action: impl FnOnce(&mut Live, &SavedPeer) -> T) -> Option<T> {
        let mut state = self.shared.lock();
        let State { saved, peers, .. } = &mut *state;
        let live = peers.get_mut(&self.peer)?;
        let current = live.session.as_ref()?.number == self.number;
        current.then_some(())?;
        Some(action(live, saved.peer(&self.peer)?))
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        let ended = self.with(|live, _| {
            if let Some(feed) = &mut live.feed {
                feed.disconnect();
            }
            live.session = None;
        });
        if ended.is_some() {
            self.shared.changed();
        }
    }
}

impl State {
    fn number(&mut self) -> u64 {
        self.next_number += 1;
        self.next_number
    }
}

/// Holds every task, which end with it.
async fn run(mut queue: mpsc::UnboundedReceiver<Task>, mut stopped: oneshot::Receiver<()>) {
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            Some(task) = queue.recv() => {
                tasks.spawn(task);
            }
            Some(ended) = tasks.join_next() => {
                if let Err(error) = ended {
                    tracing::error!(%error, "a task of the link stopped");
                }
            }
            _ = &mut stopped => break,
        }
    }
    tasks.shutdown().await;
}

/// Removes what has lasted too long.
async fn tidy(shared: Arc<Shared>) {
    let mut ticks = interval(Duration::from_secs(1));
    let mut was_unused = false;
    loop {
        ticks.tick().await;
        let (expired, unused) = {
            let mut state = shared.lock();
            for live in state.peers.values_mut() {
                if let Some(feed) = &mut live.feed {
                    feed.expire();
                }
            }
            let now = Instant::now();
            let expired = state.pairing.take_if(|pairing| pairing.expires <= now);
            let State { saved, pairing, .. } = &*state;
            let unused = saved.on_demand
                && saved.listening.is_some()
                && pairing.is_none()
                && !saved.is_awaiting_peers();
            (expired, unused)
        };
        // Twice in a row, since a PC that used the code is kept a moment later.
        if unused && was_unused {
            let closed = shared.edit(|saved| {
                // A PC may have come in between.
                if saved.on_demand && !saved.is_awaiting_peers() {
                    saved.listening = None;
                    saved.on_demand = false;
                }
            });
            if let Err(error) = closed {
                tracing::warn!(%error, "the port stays open");
            }
        }
        was_unused = unused;
        if expired.is_some() {
            shared.changed();
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
