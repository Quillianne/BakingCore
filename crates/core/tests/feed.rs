//! A game described by another PC, as subscribers see it.

use bakingcore::{
    CommandError, Core, Feed, SubscribeOptions, Subscription, Tracker, Update,
    model::{Connection, EventKind, GameEvent, GameState, LeaveReason, SourceId},
};
use bakingcore_protocol::{Command, Message, RawMessage};
use serde_json::json;

fn in_match(guid: &str) -> GameState {
    let mut tracker = Tracker::default();
    tracker.connected(1);
    let raw = RawMessage::new("RoundStarted", json!({ "MatchGuid": guid }));
    tracker.apply(&Message::decode(&raw).unwrap(), 2);
    tracker.state().clone()
}

fn setup() -> (Core, Feed, Subscription) {
    let core = Core::new();
    let feed = core.feed(SourceId("pc-1".into()), "Studio").unwrap();
    let updates = core.subscribe(SubscribeOptions::default());
    (core, feed, updates)
}

/// Events up to the next state.
async fn events(updates: &mut Subscription) -> Vec<(Option<String>, EventKind)> {
    let mut events = Vec::new();
    loop {
        match updates.next().await.unwrap() {
            Update::Event { event, .. } => {
                events.push((event.match_key.clone(), event.kind.clone()));
            }
            Update::State { .. } => return events,
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn matches_begin_and_end_despite_interruptions() {
    let (core, mut feed, mut updates) = setup();
    events(&mut updates).await;
    let _commands = feed.connect();
    feed.state(in_match("A"));
    let a = || Some("A".to_owned());
    let b = || Some("B".to_owned());
    assert_eq!(
        events(&mut updates).await,
        [(None, EventKind::Connected), (a(), EventKind::MatchStarted)]
    );

    // A short interruption: it is still the same match.
    feed.disconnect();
    feed.expire();
    assert_eq!(events(&mut updates).await, [(a(), EventKind::Disconnected)]);
    let state = core.state(feed.source()).unwrap();
    assert_eq!(state.connection, Connection::Searching);
    assert!(state.current.is_some());
    let _commands = feed.connect();
    feed.state(in_match("A"));
    assert_eq!(events(&mut updates).await, [(a(), EventKind::Connected)]);

    // Another match began meanwhile.
    feed.disconnect();
    let _commands = feed.connect();
    feed.state(in_match("B"));
    let left = EventKind::MatchLeft {
        reason: LeaveReason::ConnectionLost,
    };
    assert_eq!(
        events(&mut updates).await,
        [
            (a(), EventKind::Disconnected),
            (a(), left),
            (None, EventKind::Connected),
            (b(), EventKind::MatchStarted),
        ]
    );

    // Afterwards, events come from the other side.
    feed.event(GameEvent {
        at: 3,
        match_key: b(),
        in_replay: false,
        kind: EventKind::Paused,
    });
    feed.state(GameState::default());
    assert_eq!(events(&mut updates).await, [(b(), EventKind::Paused)]);
}

#[tokio::test]
async fn an_event_without_its_state_is_undone_too() {
    let (_core, mut feed, mut updates) = setup();
    events(&mut updates).await;
    let _commands = feed.connect();
    let event = |match_key: Option<&str>, kind| GameEvent {
        at: 3,
        match_key: match_key.map(Into::into),
        in_replay: false,
        kind,
    };
    feed.event(event(None, EventKind::Connected));
    feed.event(event(Some("A"), EventKind::MatchStarted));
    feed.disconnect();
    let mut kinds = events(&mut updates).await;
    let _commands = feed.connect();
    feed.state(GameState::default());
    feed.state(in_match("B"));
    kinds.extend(events(&mut updates).await);
    let left = EventKind::MatchLeft {
        reason: LeaveReason::ConnectionLost,
    };
    let kinds: Vec<_> = kinds.into_iter().map(|(_, kind)| kind).collect();
    assert_eq!(
        kinds,
        [
            EventKind::Connected,
            EventKind::MatchStarted,
            EventKind::Disconnected,
            left
        ]
    );
}

#[tokio::test]
async fn passes_commands_on() {
    let (core, mut feed, _updates) = setup();
    let source = feed.source().clone();
    let pause = || Command::SetMatchPaused { paused: true };
    let send = async || core.send(&source, "test", pause()).await;
    assert_eq!(send().await, Err(CommandError::NotConnected));

    let mut commands = feed.connect();
    let other_side = async {
        let request = commands.recv().await.unwrap();
        assert_eq!(
            (request.origin.as_str(), &request.command),
            ("test", &pause())
        );
        request.answer(Err(CommandError::Refused));
        // Drops this one without a word.
        commands.recv().await.unwrap();
    };
    let this_side = async {
        assert_eq!(send().await, Err(CommandError::Refused));
        assert_eq!(send().await, Err(CommandError::NotConnected));
    };
    tokio::join!(this_side, other_side);
}

#[tokio::test]
async fn lists_the_games_and_their_names() {
    let (core, mut feed, _updates) = setup();
    let mut lists = core.watch_sources();
    let list = lists.borrow_and_update().clone();
    assert_eq!(list, core.sources());
    assert_eq!((list[0].name.as_str(), list[0].active), ("Studio", true));
    assert_eq!(list[0].connection, Connection::Searching);

    let _commands = feed.connect();
    feed.state(in_match("A"));
    assert_eq!(
        lists.borrow_and_update()[0].connection,
        Connection::Connected
    );
    // The list does not depend on the match.
    feed.state(in_match("B"));
    assert!(!lists.has_changed().unwrap());
    drop(feed);
    assert!(lists.borrow_and_update().is_empty());
    assert_eq!(core.active(), None);
}
