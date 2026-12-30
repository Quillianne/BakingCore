//! Several PCs, each with its core and its simulator, linked through real
//! sockets.

use std::{
    net::{Ipv4Addr, SocketAddr},
    time::{Duration, SystemTime},
};

use bakingcore::{
    CommandError, Core, GameAddress, RemoteCall, Sources, SubscribeOptions, Subscription, Update,
    model::{EventKind, GameEvent, GameState, SourceId},
};
use bakingcore_api::rpc::{Role, code};
use bakingcore_link::{
    Link, LinkError, ListenStatus, Listening, Network, PairError, Peer, PeerId, PeerStatus,
    Permissions, Problem,
};
use bakingcore_protocol::Command;
use bakingcore_simulator::{Options, Program, Scenario, Simulator, View};
use futures_util::future::join_all;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
    time::{Instant, sleep, sleep_until, timeout},
};

const PATIENCE: Duration = Duration::from_secs(20);

const NOTHING: Permissions = Permissions {
    share_game: false,
    accept_commands: false,
    follow_game: false,
};
const SHARE: Permissions = Permissions {
    share_game: true,
    ..NOTHING
};
const FOLLOW: Permissions = Permissions {
    follow_game: true,
    ..NOTHING
};
const OBEY: Permissions = Permissions {
    accept_commands: true,
    ..SHARE
};

struct Pc {
    folder: tempfile::TempDir,
    core: Core,
    link: Link,
    simulator: Option<Simulator>,
}

impl Pc {
    fn new(name: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let core = Core::new();
        let link = Link::start(core.clone(), folder.path()).unwrap();
        link.set_name(name).unwrap();
        Self {
            folder,
            core,
            link,
            simulator: None,
        }
    }

    /// A PC that waits for the others.
    async fn waiting(name: &str) -> Self {
        let pc = Self::new(name);
        pc.wait_on(0).await;
        pc
    }

    async fn wait_on(&self, port: u16) {
        let network = Network::Address(Ipv4Addr::LOCALHOST.into());
        self.link.listen(Some(Listening { network, port })).unwrap();
        self.until(|link| !link.listening().addresses.is_empty())
            .await;
    }

    async fn play(&mut self, scenario: Scenario, speed: f64) {
        let options = Options {
            tcp_port: 0,
            websocket_port: 0,
            packet_rate: 120,
            speed,
            wait_for_client: true,
            ..Options::default()
        };
        let program = Program::Scenario(scenario);
        let simulator = Simulator::start(program, options).await.unwrap();
        let address = GameAddress {
            websocket_port: Some(simulator.websocket_port()),
            ..GameAddress::default()
        };
        self.core.follow(SourceId::local(), address).unwrap();
        self.simulator = Some(simulator);
    }

    fn address(&self) -> SocketAddr {
        self.link.listening().addresses[0]
    }

    async fn until(&self, wanted: impl Fn(&Link) -> bool) {
        let mut changes = self.link.changes();
        let wait = async {
            while !wanted(&self.link) {
                changes.changed().await.unwrap();
            }
        };
        if timeout(PATIENCE, wait).await.is_err() {
            panic!("this does not happen: {:?}", self.link.peers());
        }
    }

    fn peer(&self, id: &PeerId) -> Peer {
        let peers = self.link.peers();
        peers.into_iter().find(|peer| peer.id == *id).unwrap()
    }

    async fn until_connected(&self, id: &PeerId) {
        self.until(|_| matches!(self.peer(id).status, PeerStatus::Connected { .. }))
            .await;
    }

    async fn until_offline(&self, id: &PeerId, problem: Option<Problem>) {
        let offline = PeerStatus::Offline { problem };
        self.until(|_| self.peer(id).status == offline).await;
    }

    /// Types the code shown by the other PC, at this address.
    async fn pair_at(
        &self,
        address: SocketAddr,
        other: &Pc,
        theirs: Permissions,
        ours: Permissions,
    ) -> PeerId {
        let code = other.link.open_pairing(theirs).unwrap().code;
        let address = address.to_string();
        let id = self.link.pair(&address, &code, ours).await.unwrap();
        assert_eq!(id, *other.link.id());
        self.until_connected(&id).await;
        other.until_connected(self.link.id()).await;
        id
    }

    async fn pair_with(&self, other: &Pc, theirs: Permissions, ours: Permissions) -> PeerId {
        self.pair_at(other.address(), other, theirs, ours).await
    }

    fn subscribe(&self, sources: Sources) -> Subscription {
        self.core.subscribe(SubscribeOptions {
            sources,
            ..SubscribeOptions::default()
        })
    }
}

async fn next(updates: &mut Subscription) -> Update {
    timeout(PATIENCE, updates.next())
        .await
        .expect("nothing comes any more")
        .expect("the core stopped")
}

/// Events up to and including the first one that `last` accepts.
async fn events_until(
    updates: &mut Subscription,
    last: impl Fn(&EventKind) -> bool,
) -> Vec<GameEvent> {
    let mut events = Vec::new();
    loop {
        match next(updates).await {
            Update::Event { event, .. } => {
                events.push((*event).clone());
                if last(&event.kind) {
                    return events;
                }
            }
            Update::Lost(count) => panic!("{count} events lost"),
            _ => {}
        }
    }
}

fn is_left(kind: &EventKind) -> bool {
    matches!(kind, EventKind::MatchLeft { .. })
}

/// Stands between two PCs, to slow their connection down or cut it.
struct Cable {
    address: SocketAddr,
    cuts: watch::Sender<u64>,
}

impl Cable {
    async fn to(target: SocketAddr, bytes_per_second: Option<u64>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (cuts, cut) = watch::channel(0);
        tokio::spawn(async move {
            loop {
                let (near, _) = listener.accept().await.unwrap();
                let far = TcpStream::connect(target).await.unwrap();
                let mut cut = cut.clone();
                cut.borrow_and_update();
                tokio::spawn(async move {
                    let (near_in, near_out) = near.into_split();
                    let (far_in, far_out) = far.into_split();
                    tokio::select! {
                        () = carry(near_in, far_out, None) => {}
                        () = carry(far_in, near_out, bytes_per_second) => {}
                        _ = cut.changed() => {}
                    }
                });
            }
        });
        Self { address, cuts }
    }

    fn cut(&self) {
        self.cuts.send_modify(|count| *count += 1);
    }
}

async fn carry(
    mut from: impl AsyncReadExt + Unpin,
    mut to: impl AsyncWriteExt + Unpin,
    bytes_per_second: Option<u64>,
) {
    let mut buffer = [0; 1024];
    let mut free = Instant::now();
    while let Ok(length @ 1..) = from.read(&mut buffer).await {
        if let Some(rate) = bytes_per_second {
            // Follows the clock, as pauses last more or less than asked from one
            // system to another.
            free = free.max(Instant::now()) + Duration::from_secs_f64(length as f64 / rate as f64);
            while Instant::now() < free {
                sleep_until(free).await;
            }
        }
        if to.write_all(&buffer[..length]).await.is_err() {
            return;
        }
    }
}

#[tokio::test]
async fn follows_a_match_played_on_another_pc() {
    let mut game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;

    let mut there = game.subscribe(Sources::Only(SourceId::local()));
    let mut here = stream.subscribe(Sources::Only(id.source()));
    let scenario = Scenario::built_in("overtime").unwrap();
    game.play(scenario, 40.0).await;
    let there = events_until(&mut there, is_left).await;
    let mut here = events_until(&mut here, is_left).await;
    // The connection to the game may come before or after the first state.
    for event in &mut here {
        if event.kind == EventKind::Connected {
            event.at = there[0].at;
        }
    }
    assert_eq!(here, there);

    let sources = stream.core.sources();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].name, "Gaming");
    // Without a game of its own, the only one there is becomes the active one.
    assert!(sources[0].active);
}

#[tokio::test]
async fn either_pc_can_make_the_connection() {
    let stream = Pc::waiting("Stream").await;
    let mut game = Pc::new("Gaming");
    game.pair_with(&stream, FOLLOW, SHARE).await;
    let mut here = stream.subscribe(Sources::All);
    game.play(Scenario::default(), 40.0).await;
    events_until(&mut here, |e| *e == EventKind::RoundStarted).await;
}

#[tokio::test]
async fn follows_several_pcs_and_passes_none_on() {
    let mut first = Pc::waiting("First").await;
    let mut second = Pc::waiting("Second").await;
    // The caster has a game too, and shares it with a fourth PC.
    let mut caster = Pc::waiting("Caster").await;
    let viewer = Pc::new("Viewer");
    let a = caster.pair_with(&first, SHARE, FOLLOW).await;
    let b = caster.pair_with(&second, SHARE, FOLLOW).await;
    let c = viewer.pair_with(&caster, SHARE, FOLLOW).await;

    let mut all = caster.subscribe(Sources::All);
    let mut seen = viewer.subscribe(Sources::All);
    for pc in [&mut first, &mut second, &mut caster] {
        pc.play(Scenario::default(), 10.0).await;
    }
    let mut missing = vec![a.source(), b.source(), SourceId::local()];
    while !missing.is_empty() {
        if let Update::Event { source, event } = next(&mut all).await
            && event.kind == EventKind::RoundStarted
        {
            missing.retain(|other| *other != source);
        }
    }
    events_until(&mut seen, |e| *e == EventKind::RoundStarted).await;

    let ids = |pc: &Pc| -> Vec<_> { pc.core.sources().into_iter().map(|s| s.id).collect() };
    assert_eq!(ids(&caster).len(), 3);
    assert_eq!(ids(&viewer), [c.source()]);
    let key = |state: &GameState| state.current.as_ref().unwrap().key.clone();
    let seen = viewer.core.state(&c.source()).unwrap();
    let own = caster.core.state(&SourceId::local()).unwrap();
    assert_eq!(key(&seen), key(&own));
}

#[tokio::test]
async fn commands_need_a_permission() {
    let mut game = Pc::waiting("Gaming").await;
    let caster = Pc::new("Caster");
    let id = caster.pair_with(&game, SHARE, FOLLOW).await;
    let source = id.source();
    let mut updates = caster.subscribe(Sources::All);
    let scenario = Scenario {
        view: View::Spectator,
        ..Scenario::default()
    };
    game.play(scenario, 1.0).await;
    events_until(&mut updates, |e| *e == EventKind::MatchStarted).await;

    let pause = |paused| Command::SetMatchPaused { paused };
    let send = async |command| caster.core.send(&source, "t.cast", command).await;
    assert_eq!(send(pause(true)).await, Err(CommandError::Refused));

    let caster_id = caster.link.id();
    let until_accepts = async |wanted| {
        let accepts = |peer: Peer| match peer.status {
            PeerStatus::Connected {
                accepts_commands, ..
            } => accepts_commands == wanted,
            PeerStatus::Offline { .. } => false,
        };
        caster.until(|_| accepts(caster.peer(&id))).await;
    };
    game.link.set_permissions(caster_id, OBEY).unwrap();
    until_accepts(true).await;
    assert_eq!(send(pause(true)).await, Ok(()));
    events_until(&mut updates, |e| *e == EventKind::Paused).await;
    let replay = Command::LoadReplay {
        file_name: None,
        path: Some("\\\\server\\a.replay".into()),
    };
    assert_eq!(send(replay).await, Err(CommandError::Refused));

    game.link.set_permissions(caster_id, SHARE).unwrap();
    until_accepts(false).await;
    assert_eq!(send(pause(false)).await, Err(CommandError::Refused));
}

#[tokio::test]
async fn plugins_reach_a_pc_that_lets_them() {
    let game = Pc::waiting("Gaming").await;
    let caster = Pc::new("Caster");
    // Stands for the host. Answers what it was given, and who asks.
    let mut calls = game.core.serve_plugins();
    tokio::spawn(async move {
        while let Some(incoming) = calls.recv().await {
            let caller = incoming.caller;
            let may = caller.may_use(&"test.a".parse().unwrap());
            let output = match incoming.call.input.as_u64() {
                Some(size) => "x".repeat(size as usize).into(),
                None => json!([incoming.call.input, caller.pc, may]),
            };
            incoming.answer.give(Ok(output));
        }
    });

    let id = caster.pair_with(&game, SHARE, FOLLOW).await;
    let source = id.source();
    let call = async |input: Value| {
        let call = RemoteCall {
            item: "test.a@1/look".parse().unwrap(),
            version: "1.0".to_owned().try_into().unwrap(),
            input,
            timeout_ms: 5000,
            plugin: "test.a".parse().unwrap(),
            role: Role::Logic,
        };
        caster.core.call_pc(&source, call).await
    };
    caster.until_connected(&id).await;
    // More at once than may be on the way.
    let answers = join_all((0..30).map(|number| call(json!([number])))).await;
    for (number, answer) in answers.into_iter().enumerate() {
        assert_eq!(answer, Ok(json!([[number], "Caster", false])));
    }
    // What is too long ends the call, not the connection.
    let long = call(json!(2 * 1024 * 1024)).await;
    assert_eq!(long.unwrap_err().code, code::FAILED);
    let long = call("x".repeat(2 * 1024 * 1024).into()).await;
    assert_eq!(long.unwrap_err().code, code::INVALID_PARAMS);

    // The user is asked, and their answer lasts.
    let caster_id = caster.link.id();
    let plugin = || "test.a".parse().unwrap();
    caster.core.propose(&source, plugin()).await.unwrap();
    assert!(game.peer(caster_id).proposed.contains(&plugin()));
    game.link.allow_plugin(caster_id, &plugin(), true).unwrap();
    assert!(game.peer(caster_id).proposed.is_empty());
    assert_eq!(call(json!([])).await, Ok(json!([[], "Caster", true])));
    game.link.allow_plugin(caster_id, &plugin(), false).unwrap();
    assert_eq!(call(json!([])).await, Ok(json!([[], "Caster", false])));

    // A refusal ends the matter.
    caster.core.propose(&source, plugin()).await.unwrap();
    game.link.allow_plugin(caster_id, &plugin(), false).unwrap();
    let again = caster.core.propose(&source, plugin()).await;
    assert_eq!(again.unwrap_err().code, code::REFUSED_THERE);
    assert!(game.peer(caster_id).proposed.is_empty());

    // Commands open the plugins too.
    game.link.set_permissions(caster_id, OBEY).unwrap();
    assert_eq!(call(json!([])).await, Ok(json!([[], "Caster", true])));
    game.link.set_permissions(caster_id, NOTHING).unwrap();
    let mut answer = call(json!([])).await;
    while answer
        .as_ref()
        .is_err_and(|e| e.code == code::REFUSED_THERE)
    {
        sleep(Duration::from_millis(20)).await;
        answer = call(json!([])).await;
    }
    assert_eq!(answer.unwrap_err().code, code::NO_GAME);
}

#[tokio::test]
async fn sharing_stops_and_starts_again_at_once() {
    let mut game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;
    let mut updates = stream.subscribe(Sources::Only(id.source()));
    game.play(Scenario::default(), 1.0).await;
    events_until(&mut updates, |e| *e == EventKind::MatchStarted).await;

    let stream_id = stream.link.id();
    game.link.set_permissions(stream_id, NOTHING).unwrap();
    events_until(&mut updates, |e| *e == EventKind::Disconnected).await;
    // The two PCs stay connected all the same.
    assert!(matches!(
        stream.peer(&id).status,
        PeerStatus::Connected {
            shares_game: false,
            ..
        }
    ));
    game.link.set_permissions(stream_id, SHARE).unwrap();
    let back = events_until(&mut updates, |e| *e == EventKind::Connected).await;
    assert_eq!(back.len(), 1);

    // The other side can lose interest too, in quick succession.
    for _ in 0..3 {
        stream.link.set_permissions(&id, NOTHING).unwrap();
        assert!(stream.core.sources().is_empty());
        stream.link.set_permissions(&id, FOLLOW).unwrap();
    }
    events_until(&mut updates, |e| *e == EventKind::MatchStarted).await;
}

#[tokio::test]
async fn a_code_works_once_and_bears_five_mistakes() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let address = game.address().to_string();
    let try_code = async |code: &str| stream.link.pair(&address, code, FOLLOW).await;

    let nothing_shown = try_code("12345678").await;
    assert!(matches!(nothing_shown, Err(PairError::NotPairing)));
    let short = try_code("1234").await;
    assert!(matches!(short, Err(PairError::InvalidCode)));
    let closed = stream.link.open_pairing(SHARE);
    assert!(matches!(closed, Err(LinkError::NotListening)));

    let code = game.link.open_pairing(SHARE).unwrap().code;
    assert_eq!(game.link.pairing().unwrap().code, code);
    let last = if code.ends_with('0') { "1" } else { "0" };
    let wrong = format!("{}{last}", &code[..code.len() - 1]);
    // Even all at once, there are only five tries.
    let mut counted = 0;
    for outcome in join_all((0..12).map(|_| try_code(&wrong))).await {
        match outcome {
            Err(PairError::WrongCode) => counted += 1,
            Err(PairError::NotPairing) => {}
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(counted, 5);
    assert_eq!(game.link.pairing(), None);
    let too_late = try_code(&code).await;
    assert!(matches!(too_late, Err(PairError::NotPairing)));
    assert!(game.link.peers().is_empty() && stream.link.peers().is_empty());

    let code = game.link.open_pairing(SHARE).unwrap().code;
    try_code(&code).await.unwrap();
    let again = try_code(&code).await;
    assert!(matches!(again, Err(PairError::NotPairing)));
    let code = game.link.open_pairing(SHARE).unwrap().code;
    let itself = game.link.pair(&address, &code, FOLLOW).await;
    assert!(matches!(itself, Err(PairError::SamePc)));
}

#[tokio::test]
async fn a_forgotten_pc_is_told_and_cannot_come_back() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;
    game.link.forget(stream.link.id()).unwrap();
    assert!(game.link.peers().is_empty());
    stream.until_offline(&id, Some(Problem::NotPaired)).await;
    // Still refused at the next attempts.
    sleep(Duration::from_millis(1500)).await;
    stream.until_offline(&id, Some(Problem::NotPaired)).await;
    assert!(game.link.peers().is_empty());

    stream.pair_with(&game, SHARE, FOLLOW).await;
    stream.link.forget(&id).unwrap();
    assert!(stream.core.sources().is_empty());
    let unknown = stream.link.forget(&id);
    assert!(matches!(unknown, Err(LinkError::UnknownPeer)));
}

#[tokio::test]
async fn notices_another_pc_at_the_same_address() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;
    let impostor = Pc::waiting("Gaming").await;
    let address = impostor.address().to_string();
    stream.link.set_address(&id, Some(&address)).unwrap();
    game.link.listen(None).unwrap();
    stream.until_offline(&id, Some(Problem::WrongPc)).await;
}

#[tokio::test]
async fn comes_back_after_a_cut_with_the_whole_state() {
    let mut game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let cable = Cable::to(game.address(), None).await;
    let id = stream.pair_at(cable.address, &game, SHARE, FOLLOW).await;

    let mut updates = stream.subscribe(Sources::Only(id.source()));
    game.play(Scenario::default(), 1.0).await;
    events_until(&mut updates, |e| *e == EventKind::MatchStarted).await;
    cable.cut();
    let events = events_until(&mut updates, |e| *e == EventKind::Connected).await;
    let gone = |event: &GameEvent| event.kind == EventKind::Disconnected;
    assert_eq!(events.iter().filter(|event| gone(event)).count(), 1);
    // It is still the same match.
    assert!(!events.iter().any(|event| is_left(&event.kind)));
    let state = stream.core.state(&id.source()).unwrap();
    assert!(state.current.is_some());
}

#[tokio::test]
async fn a_slow_connection_loses_states_but_no_event() {
    let mut game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    // Sixty states per second would need several times more.
    let cable = Cable::to(game.address(), Some(50_000)).await;
    let id = stream.pair_at(cable.address, &game, SHARE, FOLLOW).await;

    let mut there = game.subscribe(Sources::Only(SourceId::local()));
    let mut here = stream.subscribe(Sources::Only(id.source()));
    let scenario = Scenario {
        match_seconds: 20,
        ..Scenario::default()
    };
    game.play(scenario, 4.0).await;

    let is_connected = |kind: &EventKind| *kind == EventKind::Connected;
    let (mut sent, mut received) = (Vec::new(), Vec::new());
    let (mut states_there, mut states_here) = (0, 0);
    let mut delay = Duration::ZERO;
    while !received.last().is_some_and(is_left) {
        tokio::select! {
            update = next(&mut there), if !sent.last().is_some_and(is_left) => match update {
                Update::Event { event, .. } => sent.push(event.kind.clone()),
                Update::State { .. } => states_there += 1,
                other => panic!("{other:?}"),
            },
            update = next(&mut here) => match update {
                Update::Event { event, .. } => {
                    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap();
                    delay = delay.max(now.saturating_sub(Duration::from_millis(event.at)));
                    received.push(event.kind.clone());
                }
                Update::State { .. } => states_here += 1,
                other => panic!("{other:?}"),
            }
        }
    }
    println!("{states_here} states of {states_there}, events late by {delay:?} at most");
    sent.retain(|kind| !is_connected(kind));
    received.retain(|kind| !is_connected(kind));
    assert_eq!(received, sent);
    assert!(states_here * 2 < states_there);
    assert!(delay < Duration::from_secs(2), "{delay:?}");
}

#[tokio::test]
async fn keeps_one_connection_when_both_pcs_call() {
    let first = Pc::waiting("First").await;
    let second = Pc::waiting("Second").await;
    let both = Permissions {
        follow_game: true,
        ..SHARE
    };
    let second_id = first.pair_with(&second, both, both).await;
    let first_id = first.link.id().clone();
    let (first_address, second_address) = (first.address(), second.address());

    for _ in 0..5 {
        // They leave each other, then both call at the same time.
        first.link.set_address(&second_id, None).unwrap();
        second.link.set_address(&first_id, None).unwrap();
        first.link.listen(None).unwrap();
        second.link.listen(None).unwrap();
        for (pc, other) in [(&first, &second_id), (&second, &first_id)] {
            pc.until(|link| {
                matches!(pc.peer(other).status, PeerStatus::Offline { .. })
                    && link.listening().addresses.is_empty()
            })
            .await;
        }
        first.wait_on(first_address.port()).await;
        second.wait_on(second_address.port()).await;
        let to_second = second_address.to_string();
        let to_first = first_address.to_string();
        first
            .link
            .set_address(&second_id, Some(&to_second))
            .unwrap();
        second.link.set_address(&first_id, Some(&to_first)).unwrap();
        first.until_connected(&second_id).await;
        second.until_connected(&first_id).await;
    }

    // They settle on one and stay there.
    sleep(Duration::from_secs(1)).await;
    let mut changes = first.link.changes();
    changes.borrow_and_update();
    first.until_connected(&second_id).await;
    second.until_connected(&first_id).await;
    sleep(Duration::from_secs(3)).await;
    assert!(!changes.has_changed().unwrap(), "{:?}", first.link.peers());
}

#[tokio::test]
async fn remembers_everything_after_a_restart() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;
    stream.link.rename(&id, "Living room").unwrap();
    assert_eq!(stream.core.sources()[0].name, "Living room");
    let own = stream.link.id().clone();
    let peers = |link: &Link| -> Vec<_> {
        let peers = link.peers().into_iter();
        peers
            .map(|p| (p.id, p.name, p.address, p.permissions))
            .collect()
    };
    let before = peers(&stream.link);
    let Pc {
        folder, core, link, ..
    } = stream;
    link.stop().await;
    assert!(core.sources().is_empty());

    let link = Link::start(core.clone(), folder.path()).unwrap();
    let stream = Pc {
        folder,
        core,
        link,
        simulator: None,
    };
    assert_eq!(*stream.link.id(), own);
    assert_eq!(peers(&stream.link), before);
    stream.until_connected(&id).await;
    // Its own name does not replace the one chosen here.
    assert_eq!(stream.peer(&id).name, "Living room");
}

/// Multicast does not work everywhere tests run.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn finds_pcs_on_the_same_network() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let mut discovery = stream.link.discover().unwrap();
    let seen = async |discovery: &mut bakingcore_link::Discovery| {
        let nearby = timeout(PATIENCE, discovery.next()).await.unwrap().unwrap();
        let game = nearby.into_iter().find(|pc| pc.id == *game.link.id());
        game.map(|pc| (pc.name, pc.addresses))
    };
    let expected = ("Gaming".to_owned(), vec![game.address().to_string()]);
    while seen(&mut discovery).await.as_ref() != Some(&expected) {}
    game.link.listen(None).unwrap();
    while seen(&mut discovery).await.is_some() {}
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn finds_a_paired_pc_that_moved() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;
    let before = game.address();
    game.link.listen(None).unwrap();
    game.until(|link| link.listening().addresses.is_empty())
        .await;
    // Another PC got the old address.
    let other = Pc::new("Other");
    other.wait_on(before.port()).await;
    game.wait_on(0).await;
    stream
        .until(|_| stream.peer(&id).address == Some(game.address().to_string()))
        .await;
    stream.until_connected(&id).await;
}

#[tokio::test]
async fn opens_no_port_unless_asked() {
    let pc = Pc::new("Alone");
    sleep(Duration::from_millis(200)).await;
    let status = pc.link.listening();
    assert_eq!((status.listening, status.addresses), (None, vec![]));

    let nowhere = Network::Interface("nowhere".into());
    pc.link.listen(Some(Listening::on(nowhere))).unwrap();
    pc.until(|link| link.listening().problem.is_some()).await;
    pc.wait_on(0).await;
    let address = pc.address();
    pc.link.listen(None).unwrap();
    pc.until(|link| link.listening().addresses.is_empty()).await;
    // The socket is closed a moment later.
    let closed = async {
        while TcpStream::connect(address).await.is_ok() {
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(PATIENCE, closed).await.unwrap();
}

/// Showing a code opens the port, which stays open for the PC that used it.
#[tokio::test]
async fn the_port_is_open_while_someone_needs_it() {
    let listening = Listening {
        network: Network::Address([127, 0, 0, 1].into()),
        port: 0,
    };
    let game = Pc::new("Gaming");
    let stream = Pc::new("Stream");
    let show_code = || game.link.accept_new(listening.clone(), SHARE).unwrap().code;
    let is_open = |link: &Link| !link.listening().addresses.is_empty();
    let is_closed = |link: &Link| link.listening() == ListenStatus::default();

    // Nobody used this one.
    show_code();
    game.until(is_open).await;
    game.link.close_pairing();
    game.until(is_closed).await;

    let code = show_code();
    game.until(is_open).await;
    let address = game.address().to_string();
    let id = stream.link.pair(&address, &code, FOLLOW).await.unwrap();
    stream.until_connected(&id).await;
    // Another code comes and goes without any effect on the first PC.
    show_code();
    game.link.close_pairing();
    sleep(Duration::from_secs(3)).await;
    assert!(is_open(&game.link));
    assert!(matches!(
        stream.peer(&id).status,
        PeerStatus::Connected { .. }
    ));

    game.link.forget(stream.link.id()).unwrap();
    game.until(is_closed).await;
}

#[tokio::test]
async fn stops_everything_without_undoing_the_pairings() {
    let game = Pc::waiting("Gaming").await;
    let stream = Pc::new("Stream");
    let id = stream.pair_with(&game, SHARE, FOLLOW).await;
    let port = game.address().port();
    game.wait_on(port).await;
    for pc in [&game, &stream] {
        let other = if pc.link.id() == &id {
            stream.link.id()
        } else {
            &id
        };
        stream.until_connected(&id).await;
        pc.link.set_paused(true).unwrap();
        pc.until_offline(other, None).await;
        sleep(Duration::from_secs(2)).await;
        assert!(matches!(
            pc.peer(other).status,
            PeerStatus::Offline { problem: None }
        ));
        assert!(pc.link.listening().addresses.is_empty());
        pc.link.set_paused(false).unwrap();
        stream.until_connected(&id).await;
    }
}
