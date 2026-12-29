//! A game described by someone else, such as the BakingCore of another PC.

use std::sync::{Arc, Weak};

use tokio::sync::mpsc;

use crate::{
    engine::{COMMAND_QUEUE, CommandRequest, Inner, now},
    model::{Connection, EventKind, GameEvent, GameState, LeaveReason, SourceId},
    replays::ReplayRequest,
    subscription::Update,
    tracker::RECONNECTION_GRACE,
};

/// Gives the core what happens in a game that it does not reach by itself.
///
/// While nobody is [connected](Self::connect), subscribers see the game as
/// closed. They always see matches begin and end, even when that happened during
/// an interruption. Dropping the feed removes the game.
#[derive(Debug)]
pub struct Feed {
    /// Weak, so that a feed does not keep the core alive.
    inner: Weak<Inner>,
    source: SourceId,
    state: GameState,
    /// The match that subscribers saw begin and not end. Events come before the
    /// state that results from them, and the connection may drop in between.
    announced: Option<String>,
    /// The next state is the first since the connection.
    resuming: bool,
    lost_at: Option<u64>,
}

impl Feed {
    pub(crate) fn new(inner: Weak<Inner>, source: SourceId) -> Self {
        Self {
            inner,
            source,
            state: GameState::default(),
            announced: None,
            resuming: true,
            lost_at: None,
        }
    }

    pub fn source(&self) -> &SourceId {
        &self.source
    }

    /// Says that the other side is there. A state must follow, before any
    /// event. Gives the commands meant for the game.
    pub fn connect(&mut self) -> mpsc::Receiver<CommandRequest> {
        let (sender, commands) = mpsc::channel(COMMAND_QUEUE);
        if let Some(inner) = self.inner.upgrade() {
            inner.lock().set_commands(&self.source, Some(sender));
        }
        self.resuming = true;
        commands
    }

    /// Gives the questions about the replays of the game, until it is
    /// [disconnected](Self::disconnect). To be called once connected.
    pub fn replay_requests(&mut self) -> mpsc::Receiver<ReplayRequest> {
        let (sender, requests) = mpsc::channel(COMMAND_QUEUE);
        if let Some(inner) = self.inner.upgrade() {
            inner.lock().set_replays(&self.source, Some(sender));
        }
        requests
    }

    pub fn state(&mut self, state: GameState) {
        let mut events = Vec::new();
        if std::mem::take(&mut self.resuming) {
            self.lost_at = None;
            self.catch_up(&state, &mut events);
        }
        self.state = state;
        self.share(events);
    }

    pub fn event(&mut self, event: GameEvent) {
        match event.kind {
            EventKind::Connected => self.state.connection = Connection::Connected,
            EventKind::Disconnected => self.state.connection = Connection::Searching,
            EventKind::MatchStarted => self.announced.clone_from(&event.match_key),
            EventKind::MatchLeft { .. } => self.announced = None,
            _ => {}
        }
        self.publish(&[Update::Event {
            source: self.source.clone(),
            event: Arc::new(event),
        }]);
    }

    /// Says that this many events did not make it here.
    pub fn lost(&mut self, count: u64) {
        self.publish(&[Update::Lost(count)]);
    }

    /// Says that the other side is gone. The match is kept for a while, in case
    /// it comes back.
    pub fn disconnect(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            let mut shared = inner.lock();
            shared.set_commands(&self.source, None);
            shared.set_replays(&self.source, None);
        }
        self.resuming = true;
        if self.announced.is_some() && self.lost_at.is_none() {
            self.lost_at = Some(now());
        }
        if self.state.connection == Connection::Connected {
            self.state.connection = Connection::Searching;
            let event = self.happened(EventKind::Disconnected);
            self.share(vec![event]);
        }
    }

    /// Lets go of a match whose connection has been lost for too long. To be
    /// called from time to time.
    pub fn expire(&mut self) {
        let grace = RECONNECTION_GRACE.as_millis() as u64;
        if self
            .lost_at
            .is_some_and(|lost| now().saturating_sub(lost) >= grace)
        {
            self.lost_at = None;
            self.state.current = None;
            let event = self.left();
            self.share(vec![event]);
        }
    }

    /// Adds the events that explain how one goes from the last known state to
    /// this one.
    fn catch_up(&mut self, state: &GameState, events: &mut Vec<GameEvent>) {
        let key = state.current.as_ref().map(|m| m.key.clone());
        let same_match = self.announced == key;
        if !same_match && self.announced.is_some() {
            events.push(self.left());
        }
        if self.state.connection != state.connection {
            events.push(self.happened(match state.connection {
                Connection::Connected => EventKind::Connected,
                Connection::Searching => EventKind::Disconnected,
            }));
        }
        if !same_match && key.is_some() {
            self.announced = key;
            events.push(self.happened(EventKind::MatchStarted));
        }
    }

    fn left(&mut self) -> GameEvent {
        let left = self.happened(EventKind::MatchLeft {
            reason: LeaveReason::ConnectionLost,
        });
        self.announced = None;
        left
    }

    fn happened(&self, kind: EventKind) -> GameEvent {
        GameEvent {
            at: now(),
            match_key: self.announced.clone(),
            in_replay: false,
            kind,
        }
    }

    fn share(&self, events: Vec<GameEvent>) {
        let updates: Vec<_> = events
            .into_iter()
            .map(|event| Update::Event {
                source: self.source.clone(),
                event: Arc::new(event),
            })
            .collect();
        self.publish(&updates);
    }

    fn publish(&self, updates: &[Update]) {
        if let Some(inner) = self.inner.upgrade() {
            inner.lock().share(&self.source, updates, &self.state);
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            inner.lock().remove(&self.source);
        }
    }
}
