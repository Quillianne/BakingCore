//! Keeps one connection per followed game and shares what comes from them.

use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use bakingcore_api::{
    names::Name,
    rpc::{RpcError, code},
};
use bakingcore_protocol::{Command, Message, RawMessage, command::InvalidCommand};
use serde_json::Value;
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time::timeout,
};

use crate::{
    connection::{GameAddress, Link, LinkError},
    feed::Feed,
    model::{GameState, SourceId, SourceInfo},
    pcs::{IncomingCall, PcAnswer, PcRequest, RemoteCall, RemoteCaller, not_connected},
    subscription::{Mailbox, Sources, SubscribeOptions, Subscription, Update},
    tracker::Tracker,
};

/// Pause between two attempts to reach a game that is not there.
const FIRST_RETRY: Duration = Duration::from_millis(500);
const LAST_RETRY: Duration = Duration::from_secs(3);
pub(crate) const COMMAND_QUEUE: usize = 32;
/// Another PC may have a slow connection.
const TRAVEL: Duration = Duration::from_secs(5);

/// The running core. Cheap to clone; everything stops with the last clone.
#[derive(Clone, Default)]
pub struct Core {
    inner: Arc<Inner>,
}

#[derive(Default)]
pub(crate) struct Inner {
    shared: Mutex<Shared>,
}

#[derive(Default)]
pub(crate) struct Shared {
    games: BTreeMap<SourceId, Game>,
    active: Option<SourceId>,
    /// The game that the user chose, which may not be there at the moment.
    chosen: Option<SourceId>,
    mailboxes: Vec<Weak<Mailbox>>,
    /// What [`Core::sources`] says, for those who wait for a change.
    listed: watch::Sender<Vec<SourceInfo>>,
    /// Runs the plugins of this PC, for the calls that come from others.
    plugins: Option<mpsc::Sender<IncomingCall>>,
}

struct Game {
    /// Empty when nobody gave one.
    name: String,
    state: Arc<GameState>,
    /// Present while connected.
    commands: Option<mpsc::Sender<CommandRequest>>,
    /// For a game that a [`Feed`] describes, while connected.
    requests: Option<mpsc::Sender<PcRequest>>,
    /// Absent for a game that a [`Feed`] describes.
    task: Option<JoinHandle<()>>,
}

impl Game {
    fn stop(&self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

/// A command on its way to a game.
#[derive(Debug)]
pub struct CommandRequest {
    pub command: Command,
    /// Who asked, for the log.
    pub origin: String,
    pub(crate) answer: oneshot::Sender<Result<(), CommandError>>,
}

impl CommandRequest {
    /// Tells who asked what became of the command. Without an answer, they are
    /// told that the game is not connected.
    pub fn answer(self, outcome: Result<(), CommandError>) {
        let _ = self.answer.send(outcome);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("this game is not followed")]
    UnknownSource,
    #[error("the game is not connected")]
    NotConnected,
    #[error("the PC of this game does not accept commands from here")]
    Refused,
    #[error(transparent)]
    Invalid(#[from] InvalidCommand),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FollowError {
    #[error("a game named `{0}` is already followed")]
    AlreadyFollowed(SourceId),
}

impl Core {
    pub fn new() -> Self {
        Self::default()
    }

    /// Follows a game from now on, reconnecting for as long as needed. Until one
    /// is [chosen](Self::choose), the game of this PC is the active one, or else
    /// the first followed.
    ///
    /// Must be called from within a Tokio runtime.
    pub fn follow(&self, source: SourceId, address: GameAddress) -> Result<(), FollowError> {
        let mut shared = self.inner.lock();
        if shared.games.contains_key(&source) {
            return Err(FollowError::AlreadyFollowed(source));
        }
        let follower = Follower {
            inner: Arc::downgrade(&self.inner),
            source: source.clone(),
            tracker: Tracker::default(),
            complaints: HashSet::new(),
        };
        let game = Game {
            name: String::new(),
            state: Arc::default(),
            commands: None,
            requests: None,
            task: Some(tokio::spawn(follower.run(address))),
        };
        shared.add(source, game);
        Ok(())
    }

    /// Adds a game whose state and events come from elsewhere than a socket of
    /// the game, such as another PC. It stays until the feed is dropped.
    pub fn feed(&self, source: SourceId, name: &str) -> Result<Feed, FollowError> {
        let mut shared = self.inner.lock();
        if shared.games.contains_key(&source) {
            return Err(FollowError::AlreadyFollowed(source));
        }
        let game = Game {
            name: name.into(),
            state: Arc::default(),
            commands: None,
            requests: None,
            task: None,
        };
        shared.add(source.clone(), game);
        Ok(Feed::new(Arc::downgrade(&self.inner), source))
    }

    /// Stops following a game. Subscribers see it disconnected, with no match.
    pub fn unfollow(&self, source: &SourceId) -> bool {
        self.inner.lock().remove(source)
    }

    /// The games followed.
    pub fn sources(&self) -> Vec<SourceInfo> {
        self.inner.lock().list()
    }

    /// The games followed, now and after each change to this list. The state of
    /// a match is not part of it.
    pub fn watch_sources(&self) -> watch::Receiver<Vec<SourceInfo>> {
        self.inner.lock().listed.subscribe()
    }

    /// Gives a game the name shown to the user.
    pub fn set_name(&self, source: &SourceId, name: &str) -> bool {
        let mut shared = self.inner.lock();
        let Some(game) = shared.games.get_mut(source) else {
            return false;
        };
        game.name = name.into();
        shared.refresh_list();
        true
    }

    pub fn active(&self) -> Option<SourceId> {
        self.inner.lock().active.clone()
    }

    /// Chooses the game that plugins receive by default.
    pub fn set_active(&self, source: SourceId) -> bool {
        let mut shared = self.inner.lock();
        let known = shared.games.contains_key(&source);
        if known {
            shared.chosen = Some(source);
            shared.elect();
        }
        known
    }

    /// Same as [`set_active`](Self::set_active), for a game that may only be
    /// followed later. It becomes the active one each time it is there.
    pub fn choose(&self, source: SourceId) {
        let mut shared = self.inner.lock();
        shared.chosen = Some(source);
        shared.elect();
    }

    pub fn state(&self, source: &SourceId) -> Option<Arc<GameState>> {
        let shared = self.inner.lock();
        shared.games.get(source).map(|game| Arc::clone(&game.state))
    }

    /// Starts with the current state of the games concerned, then sends what
    /// happens to them.
    pub fn subscribe(&self, options: SubscribeOptions) -> Subscription {
        let mailbox = Arc::new(Mailbox::new(options));
        let mut shared = self.inner.lock();
        for (source, game) in &shared.games {
            if mailbox.follows(source, shared.active.as_ref()) {
                mailbox.put_state(source, &game.state);
            }
        }
        // Nothing would say that this game is not there.
        if let Sources::Only(source) = &mailbox.options.sources
            && !shared.games.contains_key(source)
        {
            mailbox.put_state(source, &Arc::default());
        }
        shared.mailboxes.push(Arc::downgrade(&mailbox));
        Subscription::new(mailbox)
    }

    /// Sends a command to a game. `origin` names who asked, for the log.
    ///
    /// Success means that the command was written to the socket. The game gives
    /// no answer, so whether it obeyed can only be seen in what follows.
    pub async fn send(
        &self,
        source: &SourceId,
        origin: &str,
        command: Command,
    ) -> Result<(), CommandError> {
        command.validate()?;
        let commands = {
            let shared = self.inner.lock();
            let game = shared
                .games
                .get(source)
                .ok_or(CommandError::UnknownSource)?;
            game.commands.clone().ok_or(CommandError::NotConnected)?
        };
        tracing::info!(%source, origin, ?command, "command sent to the game");

        let (answer, outcome) = oneshot::channel();
        let request = CommandRequest {
            command,
            origin: origin.into(),
            answer,
        };
        commands
            .send(request)
            .await
            .map_err(|_| CommandError::NotConnected)?;
        outcome.await.map_err(|_| CommandError::NotConnected)?
    }

    /// Calls a function of a plugin of the PC where this game runs.
    pub async fn call_pc(&self, source: &SourceId, call: RemoteCall) -> Result<Value, RpcError> {
        let patience = Duration::from_millis(call.timeout_ms) + TRAVEL;
        self.ask(source, patience, |answer| PcRequest::Call(call, answer))
            .await
    }

    /// Asks the user of the PC where this game runs to install a plugin, and to
    /// let this PC use it. Ends once they can see it, before they choose.
    pub async fn propose(&self, source: &SourceId, plugin: Name) -> Result<(), RpcError> {
        self.ask(source, TRAVEL, |answer| PcRequest::Propose(plugin, answer))
            .await
    }

    async fn ask<T>(
        &self,
        source: &SourceId,
        patience: Duration,
        request: impl FnOnce(PcAnswer<T>) -> PcRequest,
    ) -> Result<T, RpcError> {
        let requests = {
            let shared = self.inner.lock();
            let game = shared
                .games
                .get(source)
                .ok_or_else(|| RpcError::new(code::NO_GAME, "this game is not followed"))?;
            game.requests.clone().ok_or_else(not_connected)?
        };
        let (answer, outcome) = oneshot::channel();
        let asking = async {
            requests.send(request(PcAnswer(answer))).await.ok()?;
            outcome.await.ok()
        };
        match timeout(patience, asking).await {
            Ok(outcome) => outcome.unwrap_or_else(|| Err(not_connected())),
            Err(_) => Err(RpcError::new(
                code::TIMEOUT,
                "the other PC did not answer in time",
            )),
        }
    }

    /// Gives the calls that come from other PCs to whoever runs the plugins
    /// here. Takes the place of the previous one.
    pub fn serve_plugins(&self) -> mpsc::Receiver<IncomingCall> {
        let (sender, calls) = mpsc::channel(COMMAND_QUEUE);
        self.inner.lock().plugins = Some(sender);
        calls
    }

    /// Passes on a call that comes from another PC.
    pub async fn receive_call(
        &self,
        call: RemoteCall,
        caller: RemoteCaller,
    ) -> Result<Value, RpcError> {
        let gone = || RpcError::new(code::MISSING_THERE, "no plugin runs on this PC");
        let plugins = self.inner.lock().plugins.clone().ok_or_else(gone)?;
        let (answer, outcome) = oneshot::channel();
        let incoming = IncomingCall {
            call,
            caller,
            answer: PcAnswer(answer),
        };
        plugins.send(incoming).await.map_err(|_| gone())?;
        outcome.await.map_err(|_| gone())?
    }
}

impl Inner {
    /// The content stays coherent even if a thread panicked while holding it.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let mut shared = self.lock();
        for game in shared.games.values() {
            game.stop();
        }
        shared.for_each_mailbox(|mailbox, _| mailbox.close());
    }
}

impl Shared {
    fn for_each_mailbox(&mut self, mut action: impl FnMut(&Mailbox, Option<&SourceId>)) {
        let active = self.active.as_ref();
        self.mailboxes.retain(|mailbox| match mailbox.upgrade() {
            Some(mailbox) => {
                action(&mailbox, active);
                true
            }
            None => false,
        });
    }

    fn add(&mut self, source: SourceId, game: Game) {
        self.games.insert(source.clone(), game);
        if !self.elect() {
            self.publish_state(&source);
            self.refresh_list();
        }
    }

    pub(crate) fn remove(&mut self, source: &SourceId) -> bool {
        let Some(game) = self.games.get_mut(source) else {
            return false;
        };
        game.stop();
        game.state = Arc::default();
        self.publish_state(source);
        self.games.remove(source);
        if self.active.as_ref() == Some(source) {
            self.active = None;
            self.elect();
        }
        self.refresh_list();
        true
    }

    /// Finds which game is the active one. Returns whether it changed.
    fn elect(&mut self) -> bool {
        let local = SourceId::local();
        let known = |source: &&SourceId| self.games.contains_key(*source);
        let next = [self.chosen.as_ref(), Some(&local), self.active.as_ref()]
            .into_iter()
            .flatten()
            .find(known)
            .or_else(|| self.games.keys().next())
            .cloned();
        if next == self.active {
            return false;
        }
        self.active.clone_from(&next);
        if let Some(source) = next {
            self.publish_state(&source);
        }
        self.refresh_list();
        true
    }

    fn list(&self) -> Vec<SourceInfo> {
        let games = self.games.iter();
        games
            .map(|(id, game)| SourceInfo {
                id: id.clone(),
                name: game.name.clone(),
                active: self.active.as_ref() == Some(id),
                connection: game.state.connection,
            })
            .collect()
    }

    fn refresh_list(&self) {
        let list = self.list();
        self.listed.send_if_modified(|listed| {
            let changed = *listed != list;
            *listed = list;
            changed
        });
    }

    pub(crate) fn set_commands(
        &mut self,
        source: &SourceId,
        commands: Option<mpsc::Sender<CommandRequest>>,
    ) {
        if let Some(game) = self.games.get_mut(source) {
            game.commands = commands;
        }
    }

    pub(crate) fn set_requests(
        &mut self,
        source: &SourceId,
        requests: Option<mpsc::Sender<PcRequest>>,
    ) {
        if let Some(game) = self.games.get_mut(source) {
            game.requests = requests;
        }
    }

    /// Gives subscribers what happened, then the state that results.
    pub(crate) fn share(&mut self, source: &SourceId, updates: &[Update], state: &GameState) {
        // Absent when the game was unfollowed a moment ago.
        let Some(game) = self.games.get_mut(source) else {
            return;
        };
        let changed = *game.state != *state;
        let connection_changed = game.state.connection != state.connection;
        if changed {
            game.state = Arc::new(state.clone());
        }
        self.publish(source, updates);
        if changed {
            self.publish_state(source);
        }
        if connection_changed {
            self.refresh_list();
        }
    }

    fn publish_state(&mut self, source: &SourceId) {
        let Some(state) = self.games.get(source).map(|game| Arc::clone(&game.state)) else {
            return;
        };
        self.for_each_mailbox(|mailbox, active| {
            if mailbox.follows(source, active) {
                mailbox.put_state(source, &state);
            }
        });
    }

    fn publish(&mut self, source: &SourceId, updates: &[Update]) {
        self.for_each_mailbox(|mailbox, active| {
            if mailbox.follows(source, active) {
                for update in updates {
                    if mailbox.options.raw || !matches!(update, Update::Raw { .. }) {
                        mailbox.put(update.clone());
                    }
                }
            }
        });
    }
}

/// The task that follows one game.
struct Follower {
    /// Weak, so that this task does not keep the core alive.
    inner: Weak<Inner>,
    source: SourceId,
    tracker: Tracker,
    /// Kinds of problem already logged, since one could repeat 120 times per
    /// second.
    complaints: HashSet<String>,
}

impl Follower {
    async fn run(mut self, address: GameAddress) {
        let mut retry = FIRST_RETRY;
        loop {
            match Link::open(&address).await {
                Ok(link) => {
                    tracing::info!(source = %self.source, transport = ?link.transport(), "connected to the game");
                    retry = FIRST_RETRY;
                    let ended = self.read(link).await;
                    match ended {
                        Ok(()) => tracing::info!(source = %self.source, "the game hung up"),
                        Err(error) => {
                            tracing::warn!(source = %self.source, %error, "connection to the game lost");
                        }
                    }
                    self.tracker.disconnected(now());
                    self.set_commands(None);
                    self.share(None);
                }
                Err(error) => {
                    tracing::debug!(source = %self.source, %error, "the game is not reachable");
                    if self.tracker.expire(now()) {
                        self.share(None);
                    }
                }
            }
            if self.inner.strong_count() == 0 {
                return;
            }
            tokio::time::sleep(retry).await;
            retry = (retry * 2).min(LAST_RETRY);
        }
    }

    /// Reads until the connection ends.
    async fn read(&mut self, mut link: Link) -> Result<(), LinkError> {
        let (sender, mut commands) = mpsc::channel(COMMAND_QUEUE);
        self.set_commands(Some(sender));
        self.tracker.connected(now());
        self.share(None);

        loop {
            tokio::select! {
                frame = link.next() => match frame? {
                    Some(frame) => self.receive(&frame),
                    None => return Ok(()),
                },
                Some(request) = commands.recv() => {
                    link.send(request.command.encode()).await?;
                    request.answer(Ok(()));
                }
            }
        }
    }

    fn receive(&mut self, frame: &[u8]) {
        let raw = match RawMessage::parse(frame) {
            Ok(raw) => raw,
            Err(error) => return self.complain("unreadable message", &error),
        };
        match Message::decode(&raw) {
            Ok(message) => self.tracker.apply(&message, now()),
            Err(error) => self.complain(&raw.event, &error),
        }
        self.share(Some(raw));
    }

    fn complain(&mut self, kind: &str, error: &dyn std::error::Error) {
        if self.complaints.insert(kind.to_owned()) {
            tracing::warn!(source = %self.source, kind, %error, "message ignored; further ones of this kind will not be logged");
        }
    }

    fn set_commands(&self, commands: Option<mpsc::Sender<CommandRequest>>) {
        self.if_followed(|shared| shared.set_commands(&self.source, commands));
    }

    /// Stopping this task lets it go on until its next wait. By then, the game
    /// may be gone, or another one may have taken its name.
    fn if_followed(&self, action: impl FnOnce(&mut Shared)) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let mut shared = inner.lock();
        let game = shared.games.get(&self.source);
        let task = game.and_then(|game| game.task.as_ref());
        if task.is_some_and(|task| task.id() == tokio::task::id()) {
            action(&mut shared);
        }
    }

    /// Gives subscribers the raw message, then the events it caused, then the
    /// state that results.
    fn share(&mut self, raw: Option<RawMessage>) {
        let raw = raw.map(|raw| Update::Raw {
            source: self.source.clone(),
            message: Arc::new(raw),
        });
        let events = self
            .tracker
            .take_events()
            .into_iter()
            .map(|event| Update::Event {
                source: self.source.clone(),
                event: Arc::new(event),
            });
        let updates: Vec<_> = raw.into_iter().chain(events).collect();

        self.if_followed(|shared| shared.share(&self.source, &updates, self.tracker.state()));
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Connection;

    /// Stopping a task lets it go on until its next wait.
    #[tokio::test]
    async fn a_late_word_does_not_reach_the_next_game() {
        let core = Core::new();
        let source = SourceId::local();
        core.follow(source.clone(), GameAddress::default()).unwrap();
        let mut late = Follower {
            inner: Arc::downgrade(&core.inner),
            source: source.clone(),
            tracker: Tracker::default(),
            complaints: HashSet::new(),
        };
        let late = tokio::spawn(async move {
            late.tracker.connected(now());
            late.set_commands(Some(mpsc::channel(1).0));
            late.share(None);
        });
        late.await.unwrap();

        assert_eq!(
            core.state(&source).unwrap().connection,
            Connection::Searching
        );
        assert!(core.inner.lock().games[&source].commands.is_none());
    }
}
