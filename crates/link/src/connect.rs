//! Opens connections, finds out who is there, and pairs.

use std::{io, net::SocketAddr, sync::Arc, time::Duration};

use tokio::{
    net::TcpStream,
    sync::OwnedSemaphorePermit,
    time::{Instant, sleep_until, timeout},
};

use crate::{
    address::Address,
    discovery,
    identity::{Channel, PeerId},
    link::{PairError, Permissions, Problem, Shared},
    network::is_home_address,
    pairing::Exchange,
    session,
    store::clean,
    wire::{self, LONGEST_GREETING, PROTOCOL, Packet, Purpose, Refusal},
};

const PATIENCE: Duration = Duration::from_secs(8);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(15);
/// Failures in a row before looking for the PC elsewhere on the network.
const FAILURES_BEFORE_SEARCH: u32 = 3;

async fn in_time<T>(action: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    timeout(PATIENCE, action)
        .await
        .unwrap_or_else(|_| Err(io::Error::new(io::ErrorKind::TimedOut, "no answer in time")))
}

async fn open(shared: &Shared, address: &Address) -> io::Result<(Channel, SocketAddr)> {
    let stream = in_time(TcpStream::connect((address.host.as_str(), address.port))).await?;
    stream.set_nodelay(true)?;
    let reached = stream.peer_addr()?;
    Ok((in_time(shared.identity.dial(stream)).await?, reached))
}

/// Reads a packet from a PC that is not known yet.
async fn hear(channel: &mut Channel) -> io::Result<Packet> {
    in_time(wire::read(&mut channel.stream, LONGEST_GREETING)).await
}

async fn say(channel: &mut Channel, packet: Packet) -> io::Result<()> {
    wire::write(&mut channel.stream, &packet).await
}

fn hello(shared: &Shared, purpose: Purpose) -> Packet {
    Packet::Hello {
        protocol: PROTOCOL,
        name: shared.lock().saved.name.clone(),
        purpose,
    }
}

fn unexpected() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "the other PC said something unexpected",
    )
}

/// Connects to a paired PC, again and again, as long as it stays paired.
pub(crate) async fn keep_connected(shared: Arc<Shared>, peer: PeerId, number: u64) {
    let mut changes = shared.changes();
    let mut tried: Option<(String, Instant)> = None;
    let mut pause = FIRST_RETRY;
    let mut failures = 0;
    loop {
        changes.borrow_and_update();
        let address = {
            let state = shared.lock();
            let live = state.peers.get(&peer).filter(|live| live.number == number);
            let (Some(live), Some(saved)) = (live, state.saved.peer(&peer)) else {
                return;
            };
            // The other PC may have made the connection.
            let wanted = live.session.is_none() && !state.saved.paused;
            saved.address.clone().filter(|_| wanted)
        };
        // A new address deserves an immediate attempt.
        let next = address.as_ref().and_then(|address| match &tried {
            Some((last, next)) if last == address => Some(*next),
            _ => None,
        });
        let waits = address.is_none() || next.is_some_and(|next| next > Instant::now());
        if waits {
            let news = async { changes.changed().await.is_ok() };
            let again = async {
                match next {
                    Some(next) => sleep_until(next).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                linked = news => if !linked { return },
                () = again => {}
            }
            continue;
        }

        let Some(text) = address else { continue };
        if next.is_none() {
            pause = FIRST_RETRY;
            failures = 0;
        }
        let start = Instant::now();
        let outcome = match text.parse::<Address>() {
            Ok(address) => {
                // At home, a PC may get another address after a restart.
                let moved = if failures >= FAILURES_BEFORE_SEARCH && is_home_address(&address.host)
                {
                    failures = 0;
                    discovery::find(&shared.identity.id, &peer).await
                } else {
                    None
                };
                connect(&shared, &peer, &moved.unwrap_or(address)).await
            }
            Err(error) => Err(Problem::Unreachable(format!("{error}"))),
        };
        if start.elapsed() > LAST_RETRY {
            pause = FIRST_RETRY;
        }
        tried = Some((text, Instant::now() + pause));
        pause = (pause * 2).min(LAST_RETRY);
        failures = if outcome.is_ok() { 0 } else { failures + 1 };
        if let Err(problem) = outcome {
            let news = {
                let mut state = shared.lock();
                let live = state.peers.get_mut(&peer);
                live.is_some_and(|live| {
                    live.problem.replace(problem.clone()).as_ref() != Some(&problem)
                })
            };
            if news {
                tracing::debug!(%peer, %problem, "not connected");
                shared.changed();
            }
        }
    }
}

/// Connects to a paired PC and stays until the connection ends.
async fn connect(shared: &Arc<Shared>, peer: &PeerId, address: &Address) -> Result<(), Problem> {
    let unreachable = |error: io::Error| Problem::Unreachable(error.to_string());
    let (mut channel, reached) = open(shared, address).await.map_err(unreachable)?;
    if channel.peer != *peer {
        return Err(Problem::WrongPc);
    }
    let hello = hello(shared, Purpose::Link);
    say(&mut channel, hello).await.map_err(unreachable)?;
    let name = match hear(&mut channel).await.map_err(unreachable)? {
        Packet::Hello { name, .. } => clean(&name),
        Packet::Refused { reason } => return refused(reason),
        _ => return Err(unreachable(unexpected())),
    };
    match shared.register(peer, true, reached, &name) {
        Some(registered) => {
            shared.keep_address(peer, address);
            session::run(channel, registered).await
        }
        None => Ok(()),
    }
}

/// What a refusal says about the state of the link.
pub(crate) fn refused(reason: Refusal) -> Result<(), Problem> {
    match reason {
        Refusal::Unknown => Err(Problem::NotPaired),
        Refusal::Protocol => Err(Problem::Version),
        Refusal::Duplicate => Ok(()),
        reason => Err(Problem::Lost(format!("{reason:?}"))),
    }
}

/// Answers a PC that connected to this one.
pub(crate) async fn answer(
    shared: Arc<Shared>,
    stream: TcpStream,
    address: SocketAddr,
    stranger: OwnedSemaphorePermit,
) {
    let greeted = async {
        stream.set_nodelay(true)?;
        let mut channel = in_time(shared.identity.accept(stream)).await?;
        let Packet::Hello {
            protocol,
            name,
            purpose,
        } = hear(&mut channel).await?
        else {
            return Err(unexpected());
        };
        let refusal = |reason| Packet::Refused { reason };
        if protocol != PROTOCOL {
            say(&mut channel, refusal(Refusal::Protocol)).await?;
            return Ok(None);
        }
        let name = clean(&name);
        if purpose == Purpose::Pair {
            if let Err(reason) = pair_back(&shared, &mut channel, &name).await? {
                say(&mut channel, refusal(reason)).await?;
            }
            return Ok(None);
        }
        if shared.lock().saved.peer(&channel.peer).is_none() {
            say(&mut channel, refusal(Refusal::Unknown)).await?;
            return Ok(None);
        }
        let Some(registered) = shared.register(&channel.peer, false, address, &name) else {
            say(&mut channel, refusal(Refusal::Duplicate)).await?;
            return Ok(None);
        };
        let hello = hello(&shared, Purpose::Link);
        say(&mut channel, hello).await?;
        Ok(Some((channel, registered)))
    };
    let greeted = greeted.await;
    drop(stranger);
    match greeted {
        Ok(Some((channel, registered))) => {
            let peer = registered.peer.clone();
            if let Err(problem) = session::run(channel, registered).await {
                tracing::debug!(%peer, %problem, "a connection ended");
            }
        }
        Ok(None) => {}
        Err(error) => tracing::debug!(%address, %error, "a connection led nowhere"),
    }
}

/// The side of the pairing that types the code.
pub(crate) async fn pair(
    shared: &Arc<Shared>,
    address: Address,
    digits: &str,
    permissions: Permissions,
) -> Result<PeerId, PairError> {
    let unreachable = |error: io::Error| PairError::Unreachable(error.to_string());
    let (mut channel, _) = open(shared, &address).await.map_err(unreachable)?;
    if channel.peer == shared.identity.id {
        return Err(PairError::SamePc);
    }

    let hello = hello(shared, Purpose::Pair);
    say(&mut channel, hello).await.map_err(unreachable)?;
    let Packet::Hello { name, .. } = expect(&mut channel).await? else {
        return Err(unreachable(unexpected()));
    };
    let exchange = Exchange::start(digits, &shared.identity.id, &channel);
    let message = exchange.message.clone();
    say(&mut channel, Packet::Exchange { message })
        .await
        .map_err(unreachable)?;
    let Packet::Exchange { message } = expect(&mut channel).await? else {
        return Err(unreachable(unexpected()));
    };
    let proofs = exchange
        .finish(&message)
        .ok_or_else(|| unreachable(unexpected()))?;
    // This side proves itself first, so that the PC showing the code can count
    // the wrong tries.
    let proof = proofs.own();
    say(&mut channel, Packet::Proof { proof })
        .await
        .map_err(unreachable)?;
    match expect(&mut channel).await? {
        Packet::Proof { proof } if proofs.verify(&proof) => {}
        Packet::Proof { .. } => return Err(PairError::WrongCode),
        _ => return Err(unreachable(unexpected())),
    }

    let id = channel.peer;
    shared.add_peer(&id, &clean(&name), Some(address.to_string()), permissions)?;
    Ok(id)
}

/// Reads the next step of a pairing, or why there is none.
async fn expect(channel: &mut Channel) -> Result<Packet, PairError> {
    let unreachable = |error: io::Error| PairError::Unreachable(error.to_string());
    match hear(channel).await.map_err(unreachable)? {
        Packet::Refused { reason } => Err(match reason {
            Refusal::Protocol => PairError::Version,
            Refusal::WrongCode => PairError::WrongCode,
            Refusal::NotPairing => PairError::NotPairing,
            _ => unreachable(unexpected()),
        }),
        packet => Ok(packet),
    }
}

/// The side of the pairing that shows the code.
async fn pair_back(
    shared: &Arc<Shared>,
    channel: &mut Channel,
    name: &str,
) -> io::Result<Result<(), Refusal>> {
    let shown = {
        let state = shared.lock();
        let valid = |expires| expires > Instant::now();
        let pairing = state.pairing.as_ref().filter(|p| valid(p.expires));
        pairing.map(|pairing| (pairing.number, pairing.digits()))
    };
    let Some((number, digits)) = shown else {
        return Ok(Err(Refusal::NotPairing));
    };
    say(channel, hello(shared, Purpose::Pair)).await?;
    let Packet::Exchange { message } = hear(channel).await? else {
        return Err(unexpected());
    };
    let exchange = Exchange::start(&digits, &shared.identity.id, channel);
    let own = exchange.message.clone();
    let proofs = exchange.finish(&message).ok_or_else(unexpected)?;
    say(channel, Packet::Exchange { message: own }).await?;
    let Packet::Proof { proof } = hear(channel).await? else {
        return Err(unexpected());
    };

    let outcome = {
        let mut state = shared.lock();
        // It may have been used or replaced meanwhile. Checking it and counting
        // the try go together, so that many tries at once gain nothing.
        match &mut state.pairing {
            Some(pairing) if pairing.number == number => {
                if proofs.verify(&proof) {
                    let permissions = pairing.permissions;
                    state.pairing = None;
                    Ok(permissions)
                } else {
                    pairing.tries -= 1;
                    if pairing.tries == 0 {
                        state.pairing = None;
                    }
                    Err(Refusal::WrongCode)
                }
            }
            _ => Err(Refusal::NotPairing),
        }
    };
    shared.changed();
    let permissions = match outcome {
        Ok(permissions) => permissions,
        Err(reason) => {
            tracing::warn!(peer = name, "wrong pairing code");
            return Ok(Err(reason));
        }
    };
    shared
        .add_peer(&channel.peer, name, None, permissions)
        .map_err(io::Error::other)?;
    let proof = proofs.own();
    say(channel, Packet::Proof { proof }).await?;
    Ok(Ok(()))
}
