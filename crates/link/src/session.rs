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
    CommandError, CommandRequest, Feed, PcRequest, RemoteCall, RemoteCaller, Sources,
    SubscribeOptions, Subscription, Update, model::SourceId,
};
use bakingcore_api::{
    command::Command,
    names::Name,
    rpc::{RpcError, code},
};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader, split},
    sync::mpsc,
    task::JoinSet,
    time::{Instant, interval_at},
};

use crate::{
    connect::refused,
    identity::Channel,
    link::{Problem, Registered},
    store::clean,
    wire::{self, CommandProblem, LONGEST, Packet, Refusal},
};

const PING_EVERY: Duration = Duration::from_secs(5);
/// Overlays do not draw faster than this.
const MOST_STATES_PER_SECOND: u32 = 60;
/// States on their way. When the connection cannot keep up, the next one waits
/// here and stays the latest, rather than queue behind outdated ones.
const STATES_ON_THE_WAY: u32 = 4;
const COMMANDS_ON_THE_WAY: usize = 16;
/// Few, so that the match goes through between two large answers.
const CALLS_ON_THE_WAY: usize = 8;
/// What a packet holds besides the value.
const ENVELOPE: usize = 1024;
/// More would hide the ones that matter.
const MOST_PROPOSED: usize = 8;

/// What the reading side leaves to the writing side.
enum Turn {
    Say(Packet),
    Follow(Option<u32>),
    StateRead,
    Answered(u64, Option<CommandProblem>),
    Outcome(u64, Result<Value, RpcError>),
}

/// Stays until the connection ends.
pub(crate) async fn run(channel: Channel, registered: Registered) -> Result<(), Problem> {
    let (reader, writer) = split(channel.stream);
    let (turns, queue) = mpsc::channel(64);
    let (orders, to_execute) = mpsc::channel(COMMANDS_ON_THE_WAY);
    let (calls, to_answer) = mpsc::channel(CALLS_ON_THE_WAY);
    let stream = AtomicU32::new(0);
    let incoming = Incoming {
        registered: &registered,
        stream: &stream,
        turns: turns.clone(),
        orders,
        calls,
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
        requests: None,
        requests_waiting: HashMap::new(),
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
        () = answer(&registered, to_answer, turns) => Ok(()),
        () = registered.close.notified() => Ok(()),
    }
}

struct Incoming<'a> {
    registered: &'a Registered,
    /// The request whose answers matter, or zero.
    stream: &'a AtomicU32,
    turns: mpsc::Sender<Turn>,
    orders: mpsc::Sender<(u64, String, Command)>,
    calls: mpsc::Sender<(u64, RemoteCall)>,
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
                    takes_calls,
                } => {
                    self.registered.with(|live, _| {
                        if let Some(session) = &mut live.session {
                            session.ready = true;
                            session.shares_game = shares_game;
                            session.accepts_commands = accepts_commands;
                            session.takes_calls = takes_calls;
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
                // Without waiting, or a slow plugin would hold up the match.
                Packet::Call { id, call } => match self.calls.try_send((id, call)) {
                    Ok(()) => continue,
                    Err(_) => {
                        let error = RpcError::new(code::UNAVAILABLE, "the other PC is busy");
                        Turn::Say(Packet::Failure { id, error })
                    }
                },
                Packet::Propose { id, plugin } => Turn::Say(match self.propose(plugin) {
                    Ok(()) => Packet::Result {
                        id,
                        value: Value::Null,
                    },
                    Err(error) => Packet::Failure { id, error },
                }),
                Packet::Result { id, value } => Turn::Outcome(id, Ok(value)),
                Packet::Failure { id, error } => Turn::Outcome(id, Err(error)),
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

    /// Keeps what the other PC proposes until the user chooses.
    fn propose(&self, plugin: Name) -> Result<(), RpcError> {
        let kept = self.registered.with(|live, saved| {
            let refused = |reason| Err(RpcError::new(code::REFUSED_THERE, reason));
            if !saved.permissions.share_game {
                return refused("this PC does not share its game");
            }
            if live.refused.contains(&plugin) {
                return refused("the user of the other PC refused");
            }
            if live.proposed.len() >= MOST_PROPOSED && !live.proposed.contains(&plugin) {
                return refused("too many proposals are waiting");
            }
            live.proposed.insert(plugin);
            Ok(())
        });
        self.registered.shared.changed();
        kept.unwrap_or_else(|| Err(RpcError::new(code::NO_GAME, "the connection ends")))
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
    /// Questions to the other PC. Present while its game is followed.
    requests: Option<mpsc::Receiver<PcRequest>>,
    requests_waiting: HashMap<u64, PcRequest>,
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
                self.requests_waiting
                    .retain(|_, request| !request.is_abandoned());
                let can_ask = self.requests_waiting.len() < CALLS_ON_THE_WAY;
                tokio::select! {
                    _ = changes.changed() => break,
                    Some(turn) = queue.recv() => self.take(turn).await?,
                    update = next_update(&mut self.updates) => match update {
                        Some((stream, update)) => self.send_update(stream, update).await?,
                        None => return Ok(()),
                    },
                    request = next_request(&mut self.requests), if can_ask => match request {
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
                    takes_calls: true,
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
                        self.requests = Some(feed.pc_requests());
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
        self.requests = None;
        // Those who wait learn that the game is not connected.
        self.waiting.clear();
        self.requests_waiting.clear();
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
            Turn::Outcome(id, outcome) => match self.requests_waiting.remove(&id) {
                Some(PcRequest::Call(_, answer)) => answer.give(outcome),
                Some(PcRequest::Propose(_, answer)) => answer.give(outcome.map(|_| ())),
                None => {}
            },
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

    async fn ask(&mut self, request: PcRequest) -> io::Result<()> {
        let able = self.registered.with(|live, _| {
            let session = live.session.as_ref();
            session.is_some_and(|session| session.takes_calls)
        });
        if able != Some(true) {
            request.fail(RpcError::new(
                code::MISSING_THERE,
                "the other PC needs a newer BakingCore",
            ));
            return Ok(());
        }
        self.last_number += 1;
        let id = u64::from(self.last_number);
        let packet = match &request {
            PcRequest::Call(call, _) => Packet::Call {
                id,
                call: call.clone(),
            },
            PcRequest::Propose(plugin, _) => Packet::Propose {
                id,
                plugin: plugin.clone(),
            },
        };
        if is_too_long(&packet) {
            request.fail(RpcError::new(
                code::INVALID_PARAMS,
                "this is too long for another PC",
            ));
            return Ok(());
        }
        self.requests_waiting.insert(id, request);
        self.say(&packet).await
    }
}

fn is_too_long(packet: &Packet) -> bool {
    let bytes = serde_json::to_vec(packet);
    bytes.is_ok_and(|bytes| bytes.len() > LONGEST - ENVELOPE)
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

/// Gives the calls of the other PC to the plugins of this one. They may last, so
/// they do not wait for each other, nor do the commands.
async fn answer(
    registered: &Registered,
    mut calls: mpsc::Receiver<(u64, RemoteCall)>,
    turns: mpsc::Sender<Turn>,
) {
    let mut running = JoinSet::new();
    loop {
        tokio::select! {
            Some((id, call)) = calls.recv(), if running.len() < CALLS_ON_THE_WAY => {
                // Read at each call, since the user can change their mind.
                let caller = registered.with(|_, saved| {
                    let chosen = saved.permissions;
                    chosen.share_game.then(|| RemoteCaller {
                        pc: saved.name.clone(),
                        trusted: chosen.accept_commands,
                        plugins: saved.plugins.clone(),
                    })
                });
                let core = registered.shared.core.clone();
                running.spawn(async move {
                    let outcome = match caller.flatten() {
                        Some(caller) => core.receive_call(call, caller).await,
                        None => Err(RpcError::new(
                            code::REFUSED_THERE,
                            "the other PC does not share its game",
                        )),
                    };
                    let packet = match outcome {
                        Ok(value) => Packet::Result { id, value },
                        Err(error) => Packet::Failure { id, error },
                    };
                    if is_too_long(&packet) {
                        let error = RpcError::new(code::FAILED, "the answer is too long for another PC");
                        return Packet::Failure { id, error };
                    }
                    packet
                });
            }
            Some(answer) = running.join_next() => {
                if let Ok(packet) = answer {
                    let _ = turns.send(Turn::Say(packet)).await;
                }
            }
            // The reading side is gone, which ends the connection anyway.
            else => std::future::pending().await,
        }
    }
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
