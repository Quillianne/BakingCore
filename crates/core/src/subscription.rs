//! Hands updates to whoever asked for them, each at their own pace.
//!
//! States replace one another: a slow reader only gets the latest. Events are
//! never merged. Should a reader fall so far behind that events have to go, it
//! is told how many it missed.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use bakingcore_protocol::RawMessage;
use tokio::{sync::Notify, time::Instant};

use crate::model::{GameEvent, GameState, SourceId};

/// Events kept for a reader that does not read. At the pace of a real match,
/// this is several minutes, or half a minute with raw messages.
const MAX_WAITING: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// The latest state of a game. The first update of every subscription.
    State {
        source: SourceId,
        state: Arc<GameState>,
    },
    Event {
        source: SourceId,
        event: Arc<GameEvent>,
    },
    /// A message exactly as the game sent it.
    Raw {
        source: SourceId,
        message: Arc<RawMessage>,
    },
    /// The reader was too slow and this many events or raw messages are gone.
    Lost(u64),
}

/// Which games a subscription follows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Sources {
    /// The one chosen in the app, even when the choice changes.
    #[default]
    Active,
    Only(SourceId),
    All,
}

#[derive(Debug, Clone, Default)]
pub struct SubscribeOptions {
    pub sources: Sources,
    /// Least time between two states of the same game. Zero gives them all.
    /// Events are not affected.
    pub state_interval: Duration,
    /// Also receive the messages as the game sent them.
    pub raw: bool,
}

/// Receives updates, in the order they happened. Dropping it unsubscribes.
#[derive(Debug)]
pub struct Subscription {
    mailbox: Arc<Mailbox>,
    states_held: bool,
}

impl Subscription {
    pub(crate) fn new(mailbox: Arc<Mailbox>) -> Self {
        Self {
            mailbox,
            states_held: false,
        }
    }

    /// While held, states do not come and keep replacing one another. Events
    /// still come. For a reader that sends them further, and has to wait.
    pub fn hold_states(&mut self, held: bool) {
        self.states_held = held;
    }

    /// Waits for the next update. Returns `None` once the core has stopped.
    ///
    /// Safe to use in `select!`: nothing is lost if the wait is abandoned.
    pub async fn next(&mut self) -> Option<Update> {
        loop {
            let wait_until = match self.mailbox.take(Instant::now(), self.states_held) {
                Take::Ready(update) => return Some(update),
                Take::Closed => return None,
                Take::Wait(until) => until,
            };
            let news = self.mailbox.notify.notified();
            match wait_until {
                Some(until) => {
                    let _ = tokio::time::timeout_at(until, news).await;
                }
                None => news.await,
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct Mailbox {
    pub(crate) options: SubscribeOptions,
    content: Mutex<Content>,
    notify: Notify,
}

#[derive(Debug, Default)]
struct Content {
    /// Numbers updates, to give states and events back in order.
    sequence: u64,
    queue: VecDeque<(u64, Update)>,
    states: BTreeMap<SourceId, StateSlot>,
    lost: u64,
    closed: bool,
}

#[derive(Debug, Default)]
struct StateSlot {
    waiting: Option<(u64, Arc<GameState>)>,
    next_allowed: Option<Instant>,
}

enum Take {
    Ready(Update),
    /// Until something new arrives, or until this time.
    Wait(Option<Instant>),
    Closed,
}

impl Mailbox {
    pub(crate) fn new(options: SubscribeOptions) -> Self {
        Self {
            options,
            content: Mutex::default(),
            notify: Notify::new(),
        }
    }

    pub(crate) fn follows(&self, source: &SourceId, active: Option<&SourceId>) -> bool {
        match &self.options.sources {
            Sources::Active => Some(source) == active,
            Sources::Only(only) => only == source,
            Sources::All => true,
        }
    }

    pub(crate) fn put_state(&self, source: &SourceId, state: &Arc<GameState>) {
        let mut content = self.lock();
        content.sequence += 1;
        let waiting = Some((content.sequence, Arc::clone(state)));
        content.states.entry(source.clone()).or_default().waiting = waiting;
        self.notify.notify_one();
    }

    /// Adds an update that must not be merged.
    pub(crate) fn put(&self, update: Update) {
        let mut content = self.lock();
        content.sequence += 1;
        if content.queue.len() == MAX_WAITING {
            content.queue.pop_front();
            content.lost += 1;
        }
        let sequence = content.sequence;
        content.queue.push_back((sequence, update));
        self.notify.notify_one();
    }

    pub(crate) fn close(&self) {
        self.lock().closed = true;
        self.notify.notify_one();
    }

    fn take(&self, now: Instant, states_held: bool) -> Take {
        let mut content = self.lock();
        if content.lost > 0 {
            return Take::Ready(Update::Lost(std::mem::take(&mut content.lost)));
        }

        let next_event = content.queue.front().map(|(sequence, _)| *sequence);
        let next_state = content
            .states
            .iter()
            .filter(|_| !states_held)
            .filter(|(_, slot)| slot.next_allowed.is_none_or(|allowed| allowed <= now))
            .filter_map(|(source, slot)| Some((slot.waiting.as_ref()?.0, source.clone())))
            .min();

        if let Some((sequence, source)) = next_state
            && next_event.is_none_or(|event| sequence < event)
            && let Some(slot) = content.states.get_mut(&source)
            && let Some((_, state)) = slot.waiting.take()
        {
            slot.next_allowed = Some(now + self.options.state_interval);
            return Take::Ready(Update::State { source, state });
        }
        if let Some((_, update)) = content.queue.pop_front() {
            return Take::Ready(update);
        }
        if content.closed {
            return Take::Closed;
        }
        Take::Wait(
            content
                .states
                .values()
                .filter(|slot| !states_held && slot.waiting.is_some())
                .filter_map(|slot| slot.next_allowed)
                .min(),
        )
    }

    /// The content stays coherent even if a thread panicked while holding it.
    fn lock(&self) -> MutexGuard<'_, Content> {
        self.content.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Connection, EventKind};

    fn subscription(state_interval: Duration) -> Subscription {
        Subscription::new(Arc::new(Mailbox::new(SubscribeOptions {
            sources: Sources::All,
            state_interval,
            raw: false,
        })))
    }

    fn event(at: u64) -> Update {
        Update::Event {
            source: SourceId::local(),
            event: Arc::new(GameEvent {
                at,
                match_key: None,
                in_replay: false,
                kind: EventKind::RoundStarted,
            }),
        }
    }

    fn state(connection: Connection) -> Arc<GameState> {
        Arc::new(GameState {
            connection,
            current: None,
        })
    }

    #[tokio::test(start_paused = true)]
    async fn merges_states_but_never_events() {
        let mut subscription = subscription(Duration::ZERO);
        let mailbox = Arc::clone(&subscription.mailbox);
        mailbox.put_state(&SourceId::local(), &state(Connection::Searching));
        mailbox.put(event(1));
        mailbox.put(event(2));
        let latest = state(Connection::Connected);
        mailbox.put_state(&SourceId::local(), &latest);

        assert_eq!(subscription.next().await, Some(event(1)));
        assert_eq!(subscription.next().await, Some(event(2)));
        assert_eq!(
            subscription.next().await,
            Some(Update::State {
                source: SourceId::local(),
                state: latest
            })
        );
        mailbox.close();
        assert_eq!(subscription.next().await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn limits_states_and_lets_events_through() {
        let interval = Duration::from_millis(100);
        let mut subscription = subscription(interval);
        let mailbox = Arc::clone(&subscription.mailbox);
        let local = SourceId::local();
        mailbox.put_state(&local, &state(Connection::Searching));
        subscription.next().await;

        let start = Instant::now();
        mailbox.put_state(&local, &state(Connection::Connected));
        mailbox.put(event(1));
        assert_eq!(subscription.next().await, Some(event(1)));
        assert_eq!(start.elapsed(), Duration::ZERO);
        assert!(matches!(
            subscription.next().await,
            Some(Update::State { .. })
        ));
        assert!(start.elapsed() >= interval);
    }

    #[tokio::test(start_paused = true)]
    async fn holds_states_and_lets_events_through() {
        let mut subscription = subscription(Duration::ZERO);
        let mailbox = Arc::clone(&subscription.mailbox);
        let local = SourceId::local();
        subscription.hold_states(true);
        mailbox.put_state(&local, &state(Connection::Searching));
        mailbox.put(event(1));
        assert_eq!(subscription.next().await, Some(event(1)));
        let nothing = tokio::time::timeout(Duration::from_secs(1), subscription.next()).await;
        assert!(nothing.is_err());

        let latest = state(Connection::Connected);
        mailbox.put_state(&local, &latest);
        subscription.hold_states(false);
        let expected = Update::State {
            source: local,
            state: latest,
        };
        assert_eq!(subscription.next().await, Some(expected));
    }

    #[tokio::test]
    async fn says_how_much_was_lost() {
        let mut subscription = subscription(Duration::ZERO);
        for at in 0..MAX_WAITING as u64 + 3 {
            subscription.mailbox.put(event(at));
        }
        assert_eq!(subscription.next().await, Some(Update::Lost(3)));
        assert_eq!(subscription.next().await, Some(event(3)));
    }
}
