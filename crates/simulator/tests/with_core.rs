//! The real core, connected to the simulator through real sockets.

use std::time::Duration;

use bakingcore::{
    CommandError, Core, GameAddress, SubscribeOptions, Subscription, Update,
    model::{Connection, EventKind, GameEvent, Phase, SourceId},
};
use bakingcore_protocol::{
    Command, DataEncoding,
    command::Focus,
    recording::{RecordingWriter, read_recording},
};
use bakingcore_simulator::{Action, Options, Program, Scenario, Simulator, Step, View};
use tokio::time::timeout;

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, PartialEq)]
enum Through {
    WebSocket,
    Tcp,
}

struct Setup {
    simulator: Simulator,
    core: Core,
    updates: Subscription,
}

async fn setup(program: Program, through: Through, options: Options) -> Setup {
    let options = Options {
        tcp_port: 0,
        websocket_port: 0,
        wait_for_client: true,
        ..options
    };
    let simulator = Simulator::start(program, options).await.unwrap();
    let core = Core::new();
    let updates = core.subscribe(SubscribeOptions {
        raw: true,
        ..SubscribeOptions::default()
    });
    let address = GameAddress {
        websocket_port: (through == Through::WebSocket).then(|| simulator.websocket_port()),
        tcp_port: (through == Through::Tcp).then(|| simulator.tcp_port()),
        ..GameAddress::default()
    };
    core.follow(SourceId::local(), address).unwrap();
    Setup {
        simulator,
        core,
        updates,
    }
}

fn fast() -> Options {
    Options {
        speed: 40.0,
        packet_rate: 120,
        ..Options::default()
    }
}

impl Setup {
    async fn next(&mut self) -> Update {
        timeout(PATIENCE, self.updates.next())
            .await
            .expect("the simulator went silent")
            .expect("the core stopped")
    }

    /// Events up to and including the first one that `last` accepts.
    async fn events_until(&mut self, last: impl Fn(&EventKind) -> bool) -> Vec<GameEvent> {
        let mut events = Vec::new();
        loop {
            match self.next().await {
                Update::Event { event, .. } => {
                    events.push((*event).clone());
                    if last(&event.kind) {
                        return events;
                    }
                }
                Update::Lost(count) => panic!("{count} updates lost"),
                _ => {}
            }
        }
    }

    async fn send(&self, command: Command) -> Result<(), CommandError> {
        self.core.send(&SourceId::local(), "test", command).await
    }
}

fn count(events: &[GameEvent], wanted: impl Fn(&EventKind) -> bool) -> usize {
    events.iter().filter(|event| wanted(&event.kind)).count()
}

fn is_left(kind: &EventKind) -> bool {
    matches!(kind, EventKind::MatchLeft { .. })
}

async fn whole_match(through: Through, encoding: DataEncoding) {
    let options = Options { encoding, ..fast() };
    let program = Program::Scenario(Scenario::built_in("overtime").unwrap());
    let mut setup = setup(program, through, options).await;
    let events = setup.events_until(is_left).await;

    assert_eq!(count(&events, |e| matches!(e, EventKind::MatchStarted)), 1);
    assert_eq!(count(&events, |e| matches!(e, EventKind::GoalScored(_))), 3);
    assert_eq!(
        count(&events, |e| matches!(e, EventKind::GoalReplayed(_))),
        3
    );
    assert_eq!(
        count(&events, |e| matches!(e, EventKind::GoalReplayStarted)),
        3
    );
    assert_eq!(
        count(&events, |e| matches!(e, EventKind::GoalReplayEnded)),
        3
    );
    assert_eq!(
        count(&events, |e| *e == EventKind::MatchEnded { winner: Some(1) }),
        1
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e.kind, EventKind::ClockChanged(clock) if clock.overtime))
    );
}

#[tokio::test]
async fn follows_a_match_through_the_websocket() {
    whole_match(Through::WebSocket, DataEncoding::Text).await;
}

#[tokio::test]
async fn follows_a_match_through_tcp() {
    whole_match(Through::Tcp, DataEncoding::Text).await;
}

#[tokio::test]
async fn accepts_the_documented_encoding() {
    whole_match(Through::Tcp, DataEncoding::Object).await;
}

#[tokio::test]
async fn comes_back_after_the_connection_drops() {
    let program = Program::Scenario(Scenario {
        match_seconds: 200,
        steps: vec![
            Step {
                at: 10.0,
                action: Action::Goal { team: 0 },
            },
            Step {
                at: 20.0,
                action: Action::Disconnect { seconds: 8.0 },
            },
        ],
        ..Scenario::default()
    });
    let mut setup = setup(program, Through::WebSocket, fast()).await;
    let events = setup.events_until(is_left).await;

    assert_eq!(count(&events, |e| *e == EventKind::Disconnected), 1);
    assert_eq!(count(&events, |e| *e == EventKind::Connected), 2);
    // It is still the same match, so it does not start twice.
    assert_eq!(count(&events, |e| *e == EventKind::MatchStarted), 1);
    assert_eq!(
        count(&events, |e| *e == EventKind::MatchEnded { winner: Some(0) }),
        1
    );
}

#[tokio::test]
async fn sends_commands_to_the_game() {
    let program = Program::Scenario(Scenario {
        view: View::Spectator,
        ..Scenario::default()
    });
    let mut setup = setup(program, Through::WebSocket, Options::default()).await;
    setup
        .events_until(|e| matches!(e, EventKind::MatchStarted))
        .await;

    setup
        .send(Command::SetMatchPaused { paused: true })
        .await
        .unwrap();
    setup.events_until(|e| *e == EventKind::Paused).await;
    let focus = Command::ChangePOV {
        focus: Some(Focus::Player(5)),
        perspective: None,
    };
    setup.send(focus).await.unwrap();
    loop {
        if let Update::State { state, .. } = setup.next().await
            && let Some(current) = &state.current
            && let Some(target) = &current.target
        {
            assert_eq!(target.shortcut, 5);
            assert!(current.paused);
            assert_eq!(current.phase, Phase::Waiting);
            break;
        }
    }

    let refused = setup.send(Command::SetGameSpeed { speed: -1.0 }).await;
    assert!(matches!(refused, Err(CommandError::Invalid(_))));
}

#[tokio::test]
async fn a_recording_plays_back_the_same_events() {
    let program = Program::Scenario(Scenario::built_in("cancelled").unwrap());
    let mut original = setup(program, Through::Tcp, fast()).await;
    let mut recording = RecordingWriter::new(Vec::new(), false).unwrap();
    let mut events = Vec::new();
    let mut messages = 0;
    loop {
        match original.next().await {
            Update::Raw { message, .. } => {
                recording
                    .write(Duration::from_millis(messages), &message)
                    .unwrap();
                messages += 1;
            }
            Update::Event { event, .. } => {
                events.push(event.kind.clone());
                if is_left(&event.kind) {
                    break;
                }
            }
            _ => {}
        }
    }

    let recorded = read_recording(&recording.finish().unwrap()[..]).unwrap();
    let mut copy = setup(Program::Recording(recorded), Through::WebSocket, fast()).await;
    let replayed: Vec<_> = copy.events_until(is_left).await;
    let kinds =
        |events: Vec<EventKind>| -> Vec<_> { events.iter().map(std::mem::discriminant).collect() };
    assert_eq!(
        kinds(replayed.into_iter().map(|event| event.kind).collect()),
        kinds(events)
    );
}

#[tokio::test]
async fn tells_when_the_game_closes() {
    let program = Program::Scenario(Scenario::default());
    let mut setup = setup(program, Through::Tcp, fast()).await;
    setup
        .events_until(|e| matches!(e, EventKind::RoundStarted))
        .await;
    drop(setup.simulator);

    let local = SourceId::local();
    let mut updates = setup.core.subscribe(SubscribeOptions::default());
    let wait = async {
        while let Some(update) = updates.next().await {
            if matches!(&update, Update::State { state, .. } if state.connection == Connection::Searching)
            {
                break;
            }
        }
    };
    timeout(PATIENCE, wait).await.unwrap();
    assert_eq!(
        setup
            .core
            .send(&local, "test", Command::SetMatchPaused { paused: true })
            .await,
        Err(CommandError::NotConnected)
    );

    drop(setup.core);
    let ends = async { while updates.next().await.is_some() {} };
    timeout(PATIENCE, ends).await.unwrap();
}
