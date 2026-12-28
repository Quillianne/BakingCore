//! Keeps one connection per followed game and shares what comes from them.

use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use bakingcore_protocol::{Command, Message, RawMessage, command::InvalidCommand};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use crate::{
    connection::{GameAddress, Link, LinkError},
    model::{GameState, SourceId},
    subscription::{Mailbox, SubscribeOptions, Subscription, Update},
    tracker::Tracker,
};

/// Pause between two attempts to reach a game that is not there.
const FIRST_RETRY: Duration = Duration::from_millis(500);
const LAST_RETRY: Duration = Duration::from_secs(3);
const COMMAND_QUEUE: usize = 32;

/// The running core. Cheap to clone; everything stops with the last clone.
#[derive(Clone, Default)]
pub struct Core {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    shared: Mutex<Shared>,
}

#[derive(Default)]
struct Shared {
    games: BTreeMap<SourceId, Game>,
    active: Option<SourceId>,
    mailboxes: Vec<Weak<Mailbox>>,
}

struct Game {
    state: Arc<GameState>,
    /// Present while connected.
    commands: Option<mpsc::Sender<PendingCommand>>,
    task: JoinHandle<()>,
}

struct PendingCommand {
    command: Command,
    sent: oneshot::Sender<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("this game is not followed")]
    UnknownSource,
    #[error("the game is not connected")]
    NotConnected,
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

    /// Follows a game from now on, reconnecting for as long as needed. The
    /// first game followed becomes the active one.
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
            state: Arc::default(),
            commands: None,
            task: tokio::spawn(follower.run(address)),
        };
        shared.games.insert(source.clone(), game);
        if shared.active.is_none() {
            shared.set_active(source);
        } else {
            shared.publish_state(&source);
        }
        Ok(())
    }

    /// Stops following a game. Subscribers see it disconnected, with no match.
    pub fn unfollow(&self, source: &SourceId) -> bool {
        let mut shared = self.inner.lock();
        let Some(game) = shared.games.get_mut(source) else {
            return false;
        };
        game.task.abort();
        game.state = Arc::default();
        shared.publish_state(source);
        shared.games.remove(source);
        if shared.active.as_ref() == Some(source) {
            shared.active = None;
            if let Some(next) = shared.games.keys().next().cloned() {
                shared.set_active(next);
            }
        }
        true
    }

    pub fn sources(&self) -> Vec<SourceId> {
        self.inner.lock().games.keys().cloned().collect()
    }

    pub fn active(&self) -> Option<SourceId> {
        self.inner.lock().active.clone()
    }

    /// Chooses the game that plugins receive by default.
    pub fn set_active(&self, source: SourceId) -> bool {
        let mut shared = self.inner.lock();
        let known = shared.games.contains_key(&source);
        if known {
            shared.set_active(source);
        }
        known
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

        let (sent, confirmation) = oneshot::channel();
        commands
            .send(PendingCommand { command, sent })
            .await
            .map_err(|_| CommandError::NotConnected)?;
        confirmation.await.map_err(|_| CommandError::NotConnected)
    }
}

impl Inner {
    /// The content stays coherent even if a thread panicked while holding it.
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let mut shared = self.lock();
        for game in shared.games.values() {
            game.task.abort();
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

    fn set_active(&mut self, source: SourceId) {
        self.active = Some(source.clone());
        self.publish_state(&source);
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
                Some(PendingCommand { command, sent }) = commands.recv() => {
                    link.send(command.encode()).await?;
                    let _ = sent.send(());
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

    fn set_commands(&self, commands: Option<mpsc::Sender<PendingCommand>>) {
        if let Some(inner) = self.inner.upgrade()
            && let Some(game) = inner.lock().games.get_mut(&self.source)
        {
            game.commands = commands;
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

        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let mut shared = inner.lock();
        // Absent when the game was unfollowed a moment ago.
        let Some(game) = shared.games.get_mut(&self.source) else {
            return;
        };
        let changed = *game.state != *self.tracker.state();
        if changed {
            game.state = Arc::new(self.tracker.state().clone());
        }
        shared.publish(&self.source, &updates);
        if changed {
            shared.publish_state(&self.source);
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
