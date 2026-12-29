//! An open connection between two paired PCs.
//!
//! Only the game running on a PC leaves it. The games that this PC follows on
//! others are never passed on.

use std::{
    collections::HashMap,
    io,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use bakingcore::{
    CommandError, CommandRequest, Feed, ReplayError, ReplayRequest, Sources, SubscribeOptions,
    Subscription, Update, model::SourceId,
};
use bakingcore_api::{command::Command, rpc::SavedReplay};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader, split},
    sync::mpsc,
    time::{Instant, interval_at},
};

use crate::{
    connect::refused,
    identity::Channel,
    link::{Problem, Registered},
    store::clean,
    wire::{self, CommandProblem, Packet, Refusal, ReplayProblem},
};

const PING_EVERY: Duration = Duration::from_secs(5);
/// Overlays do not draw faster than this.
const MOST_STATES_PER_SECOND: u32 = 60;
/// States on their way. When the connection cannot keep up, the next one waits
/// here and stays the latest, rather than queue behind outdated ones.
const STATES_ON_THE_WAY: u32 = 4;
const COMMANDS_ON_THE_WAY: usize = 16;
/// Few, so that the match goes through between two headers.
const REPLAYS_ON_THE_WAY: usize = 4;

/// What the reading side leaves to the writing side.
enum Turn {
    Say(Packet),
    Follow(Option<u32>),
    StateRead,
    Answered(u64, Option<CommandProblem>),
    Listed(u64, Vec<SavedReplay>),
    Read(u64, String),
    NoReplay(u64, ReplayProblem),
}

/// Stays until the connection ends.
pub(crate) async fn run(channel: Channel, registered: Registered) -> Result<(), Problem> {
    let (reader, writer) = split(channel.stream);
    let (turns, queue) = mpsc::channel(64);
    let (orders, to_execute) = mpsc::channel(COMMANDS_ON_THE_WAY);
    let (questions, to_look_up) = mpsc::channel(REPLAYS_ON_THE_WAY);
    let stream = AtomicU32::new(0);
    let incoming = Incoming {
        registered: &registered,
        stream: &stream,
        turns: turns.clone(),
        orders,
        questions,
    };
    let outgoing = Outgoing {
        registered: &registered,
        stream: &stream,
        writer,
        offered: None,
        updates: None,
        unread: 0,
        commands: None,
        waiting: HashMap::new(),
        replays: None,
        replays_waiting: HashMap::new(),
        last_number: 0,
    };
    let lost = |error: io::Error| Problem::Lost(error.to_string());
    tokio::select! {
        outcome = incoming.run(BufReader::new(reader)) => match outcome {
            Ok(reason) => refused(reason),
            Err(error) => Err(lost(error)),
        },
        outcome = outgoing.run(queue) => outcome.map_err(lost),
        () = execute(&registered, to_execute, turns.clone()) => Ok(()),
        () = look_up(&registered, to_look_up, turns) => Ok(()),
        () = registered.close.notified() => Ok(()),
    }
}

/// What the other PC wants to know of the replays saved here.
enum Question {
    List,
    Header(String),
}

struct Incoming<'a> {
    registered: &'a Registered,
    /// The request whose answers matter, or zero.
    stream: &'a AtomicU32,
    turns: mpsc::Sender<Turn>,
    orders: mpsc::Sender<(u64, String, Command)>,
    questions: mpsc::Sender<(u64, Question)>,
}

impl Incoming<'_> {
    async fn run(self, mut reader: impl AsyncRead + Unpin) -> io::Result<Refusal> {
        loop {
            let turn = match wire::read_packet(&mut reader).await? {
                Packet::State { stream, state } => {
                    self.feed(stream, |feed| feed.state(*state));
                    Turn::Say(Packet::StateRead)
                }
                Packet::Event { stream, event } => {
                    self.feed(stream, |feed| feed.event(*event));
                    continue;
                }
                Packet::Lost { stream, count } => {
                    self.feed(stream, |feed| feed.lost(count));
                    continue;
                }
                Packet::Offer {
                    shares_game,
                    accepts_commands,
                    shows_replays,
                } => {
                    self.registered.with(|live, _| {
                        if let Some(session) = &mut live.session {
                            session.ready = true;
                            session.shares_game = shares_game;
                            session.accepts_commands = accepts_commands;
                            session.shows_replays = shows_replays;
                        }
                    });
                    // The writing side then asks for the game, if wanted.
                    self.registered.shared.changed();
                    continue;
                }
                Packet::Command {
                    id,
                    origin,
                    command,
                } => {
                    let _ = self.orders.send((id, origin, command)).await;
                    continue;
                }
                Packet::ListReplays { id } => {
                    let _ = self.questions.send((id, Question::List)).await;
                    continue;
                }
                Packet::ReadReplay { id, name } => {
                    let _ = self.questions.send((id, Question::Header(name))).await;
                    continue;
                }
                Packet::Replays { id, replays } => Turn::Listed(id, replays),
                Packet::ReplayHeader { id, header } => Turn::Read(id, header),
                Packet::NoReplay { id, problem } => Turn::NoReplay(id, problem),
                Packet::Follow { stream } => Turn::Follow(stream),
                Packet::StateRead => Turn::StateRead,
                Packet::CommandAnswer { id, problem } => Turn::Answered(id, problem),
                Packet::Refused { reason } => return Ok(reason),
                Packet::Ping
                | Packet::Unknown
                | Packet::Hello { .. }
                | Packet::Exchange { .. }
                | Packet::Proof { .. } => continue,
            };
            let _ = self.turns.send(turn).await;
        }
    }

    fn feed(&self, stream: u32, action: impl FnOnce(&mut Feed)) {
        self.registered.with(|live, _| {
            // Compared under the lock that the writing side holds to change it.
            if stream != 0
                && stream == self.stream.load(Ordering::Relaxed)
                && let Some(feed) = &mut live.feed
            {
                action(feed);
            }
        });
    }
}

struct Outgoing<'a, W> {
    registered: &'a Registered,
    stream: &'a AtomicU32,
    writer: W,
    /// What the other PC was last told: whether the game is shared, and whether
    /// it takes commands.
    offered: Option<(bool, bool)>,
    /// The game of this PC, on its way to the other.
    updates: Option<(u32, Subscription)>,
    /// States sent that the other PC has not read yet.
    unread: u32,
    /// Commands for the game of the other PC. Present while it is followed.
    commands: Option<mpsc::Receiver<CommandRequest>>,
    waiting: HashMap<u64, CommandRequest>,
    /// Questions about the replays of the other PC. Present while its game is
    /// followed.
    replays: Option<mpsc::Receiver<ReplayRequest>>,
    replays_waiting: HashMap<u64, ReplayRequest>,
    /// Numbers the requests to follow, the commands and the questions.
    last_number: u32,
}

impl<W: AsyncWrite + Unpin> Outgoing<'_, W> {
    async fn run(mut self, mut queue: mpsc::Receiver<Turn>) -> io::Result<()> {
        let mut changes = self.registered.shared.changes();
        let mut pings = interval_at(Instant::now() + PING_EVERY, PING_EVERY);
        loop {
            changes.borrow_and_update();
            let Some(packets) = self.adapt() else {
                let reason = Refusal::Unknown;
                return self.say(&Packet::Refused { reason }).await;
            };
            for packet in packets {
                self.say(&packet).await?;
            }

            // Whatever happens next, except a change, leaves the rest as it is.
            loop {
                let can_send = self.waiting.len() < COMMANDS_ON_THE_WAY;
                self.replays_waiting
                    .retain(|_, request| !request.is_abandoned());
                let can_ask = self.replays_waiting.len() < REPLAYS_ON_THE_WAY;
                tokio::select! {
                    _ = changes.changed() => break,
                    Some(turn) = queue.recv() => self.take(turn).await?,
                    update = next_update(&mut self.updates) => match update {
                        Some((stream, update)) => self.send_update(stream, update).await?,
                        None => return Ok(()),
                    },
                    request = next_request(&mut self.replays), if can_ask => match request {
                        Some(request) => self.ask(request).await?,
                        None => {
                            self.stop_following();
                            break;
                        }
                    },
                    command = next_request(&mut self.commands), if can_send => match command {
                        Some(command) => self.send_command(command).await?,
                        // The game was removed, and maybe added again.
                        None => {
                            self.stop_following();
                            break;
                        }
                    },
                    _ = pings.tick() => self.say(&Packet::Ping).await?,
                }
            }
        }
    }

    async fn say(&mut self, packet: &Packet) -> io::Result<()> {
        wire::write(&mut self.writer, packet).await
    }

    /// Follows the choices made on the two PCs. Returns what to tell the other
    /// one, or `None` when it is no longer paired.
    fn adapt(&mut self) -> Option<Vec<Packet>> {
        let registered = self.registered;
        let forgotten = {
            let state = registered.shared.lock();
            state.saved.peer(&registered.peer).is_none()
        };
        if forgotten {
            return None;
        }
        let mut packets = Vec::new();
        // Without a result, another connection has taken over and this one is
        // about to be closed.
        registered.with(|live, saved| {
            let chosen = saved.permissions;
            let offer = (
                chosen.share_game,
                chosen.share_game && chosen.accept_commands,
            );
            if self.offered != Some(offer) {
                self.offered = Some(offer);
                packets.push(Packet::Offer {
                    shares_game: offer.0,
                    accepts_commands: offer.1,
                    shows_replays: Some(offer.1),
                });
            }
            if !chosen.share_game {
                self.updates = None;
            }

            let shared = live.session.as_ref().is_some_and(|s| s.shares_game);
            match &mut live.feed {
                Some(feed) if shared && chosen.follow_game => {
                    if self.commands.is_none() {
                        self.commands = Some(feed.connect());
                        self.replays = Some(feed.replay_requests());
                        self.last_number += 1;
                        self.stream.store(self.last_number, Ordering::Relaxed);
                        packets.push(Packet::Follow {
                            stream: Some(self.last_number),
                        });
                    }
                }
                feed if self.commands.is_some() => {
                    if let Some(feed) = feed {
                        feed.disconnect();
                    }
                    self.stop_following();
                    packets.push(Packet::Follow { stream: None });
                }
                _ => {}
            }
        });
        Some(packets)
    }

    fn stop_following(&mut self) {
        self.stream.store(0, Ordering::Relaxed);
        self.commands = None;
        self.replays = None;
        // Those who wait learn that the game is not connected.
        self.waiting.clear();
        self.replays_waiting.clear();
    }

    async fn take(&mut self, turn: Turn) -> io::Result<()> {
        match turn {
            Turn::Say(packet) => self.say(&packet).await?,
            Turn::Follow(stream) => {
                let shares = self.offered.is_some_and(|(shares, _)| shares);
                self.updates = stream.filter(|_| shares).map(|stream| {
                    let core = &self.registered.shared.core;
                    let mut updates = core.subscribe(SubscribeOptions {
                        sources: Sources::Only(SourceId::local()),
                        state_interval: Duration::from_secs(1) / MOST_STATES_PER_SECOND,
                        raw: false,
                    });
                    updates.hold_states(self.unread >= STATES_ON_THE_WAY);
                    (stream, updates)
                });
            }
            Turn::StateRead => {
                self.unread = self.unread.saturating_sub(1);
                if let Some((_, updates)) = &mut self.updates {
                    updates.hold_states(false);
                }
            }
            Turn::Answered(id, problem) => {
                if let Some(request) = self.waiting.remove(&id) {
                    request.answer(problem.map_or(Ok(()), |problem| Err(problem.into())));
                }
            }
            Turn::Listed(id, replays) => {
                if let Some(ReplayRequest::List(answer)) = self.replays_waiting.remove(&id) {
                    answer.give(Ok(replays));
                }
            }
            Turn::Read(id, header) => {
                if let Some(ReplayRequest::Header { answer, .. }) = self.replays_waiting.remove(&id)
                {
                    let header = BASE64.decode(header);
                    answer.give(header.map_err(|_| ReplayError::Unreadable));
                }
            }
            Turn::NoReplay(id, problem) => {
                if let Some(request) = self.replays_waiting.remove(&id) {
                    request.fail(problem.into());
                }
            }
        }
        Ok(())
    }

    async fn send_update(&mut self, stream: u32, update: Update) -> io::Result<()> {
        let packet = match update {
            Update::State { state, .. } => {
                self.unread += 1;
                if self.unread >= STATES_ON_THE_WAY
                    && let Some((_, updates)) = &mut self.updates
                {
                    updates.hold_states(true);
                }
                let state = Box::new((*state).clone());
                Packet::State { stream, state }
            }
            Update::Event { event, .. } => {
                let event = Box::new((*event).clone());
                Packet::Event { stream, event }
            }
            Update::Lost(count) => Packet::Lost { stream, count },
            Update::Raw { .. } => return Ok(()),
        };
        self.say(&packet).await
    }

    async fn send_command(&mut self, request: CommandRequest) -> io::Result<()> {
        let accepted = self.registered.with(|live, _| {
            let session = live.session.as_ref();
            session.is_some_and(|session| session.accepts_commands)
        });
        if accepted != Some(true) {
            request.answer(Err(CommandError::Refused));
            return Ok(());
        }
        self.last_number += 1;
        let id = u64::from(self.last_number);
        let packet = Packet::Command {
            id,
            origin: request.origin.clone(),
            command: request.command.clone(),
        };
        self.waiting.insert(id, request);
        self.say(&packet).await
    }

    async fn ask(&mut self, request: ReplayRequest) -> io::Result<()> {
        let shown = self.registered.with(|live, _| {
            let session = live.session.as_ref();
            session.and_then(|session| session.shows_replays)
        });
        match shown.flatten() {
            Some(true) => {}
            Some(false) => {
                request.fail(ReplayError::Refused);
                return Ok(());
            }
            None => {
                request.fail(ReplayError::Outdated);
                return Ok(());
            }
        }
        self.last_number += 1;
        let id = u64::from(self.last_number);
        let packet = match &request {
            ReplayRequest::List(_) => Packet::ListReplays { id },
            ReplayRequest::Header { name, .. } => Packet::ReadReplay {
                id,
                name: name.clone(),
            },
        };
        self.replays_waiting.insert(id, request);
        self.say(&packet).await
    }
}

/// Never ends when there is nothing to follow. `None` when the core stopped.
async fn next_update(updates: &mut Option<(u32, Subscription)>) -> Option<(u32, Update)> {
    match updates {
        Some((stream, updates)) => Some((*stream, updates.next().await?)),
        None => std::future::pending().await,
    }
}

async fn next_request<T>(requests: &mut Option<mpsc::Receiver<T>>) -> Option<T> {
    match requests {
        Some(requests) => requests.recv().await,
        None => std::future::pending().await,
    }
}

/// Gives the game the commands of the other PC, one at a time and in order.
async fn execute(
    registered: &Registered,
    mut orders: mpsc::Receiver<(u64, String, Command)>,
    turns: mpsc::Sender<Turn>,
) {
    while let Some((id, origin, command)) = orders.recv().await {
        let outcome = match commander(registered) {
            Some(name) if may_travel(&command) => {
                let origin = format!("{} on {name}", clean(&origin));
                let core = &registered.shared.core;
                core.send(&SourceId::local(), &origin, command).await
            }
            _ => Err(CommandError::Refused),
        };
        let problem = outcome.err().map(Into::into);
        let answer = Packet::CommandAnswer { id, problem };
        let _ = turns.send(Turn::Say(answer)).await;
    }
    // The reading side is gone, which ends the connection anyway.
    std::future::pending().await
}

/// The name of the other PC, if it may send commands. It should know, but this
/// PC decides.
fn commander(registered: &Registered) -> Option<String> {
    let allowed = registered.with(|_, saved| {
        let chosen = saved.permissions;
        (chosen.share_game && chosen.accept_commands).then(|| saved.name.clone())
    });
    allowed.flatten()
}

/// Tells the other PC which replays it can open here. Apart from the commands,
/// which do not wait for the disk.
async fn look_up(
    registered: &Registered,
    mut questions: mpsc::Receiver<(u64, Question)>,
    turns: mpsc::Sender<Turn>,
) {
    let core = &registered.shared.core;
    let local = SourceId::local();
    while let Some((id, question)) = questions.recv().await {
        let answer = if commander(registered).is_none() {
            Err(ReplayError::Refused)
        } else {
            match question {
                Question::List => core
                    .replays(&local)
                    .await
                    .map(|replays| Packet::Replays { id, replays }),
                Question::Header(name) => {
                    let header = core.replay_header(&local, &name).await;
                    header.map(|header| Packet::ReplayHeader {
                        id,
                        header: BASE64.encode(header),
                    })
                }
            }
        };
        let answer = answer.unwrap_or_else(|error| Packet::NoReplay {
            id,
            problem: error.into(),
        });
        let _ = turns.send(Turn::Say(answer)).await;
    }
    // The reading side is gone, which ends the connection anyway.
    std::future::pending().await
}

/// Whether another PC may send this command. A replay is chosen by its name:
/// a path would make the game open any file, even on a server of someone else.
fn may_travel(command: &Command) -> bool {
    match command {
        Command::LoadReplay { file_name, path } => {
            let plain = |name: &String| !name.contains(['/', '\\', ':']);
            path.is_none() && file_name.as_ref().is_some_and(plain)
        }
        Command::ChangePOV { .. }
        | Command::SeekReplay { .. }
        | Command::SetGameSpeed { .. }
        | Command::SetHUDVisibility { .. }
        | Command::SetMatchPaused { .. } => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_pc_cannot_choose_a_file() {
        let load = |file_name: Option<&str>, path: Option<&str>| Command::LoadReplay {
            file_name: file_name.map(Into::into),
            path: path.map(Into::into),
        };
        assert!(may_travel(&load(Some("final.replay"), None)));
        assert!(!may_travel(&load(Some("..\\final.replay"), None)));
        assert!(!may_travel(&load(Some("//server/final.replay"), None)));
        assert!(!may_travel(&load(Some("a"), Some("C:\\final.replay"))));
        assert!(!may_travel(&load(None, Some("final.replay"))));
    }
}
