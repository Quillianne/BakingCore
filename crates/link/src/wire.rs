//! What two PCs say to each other, inside the encrypted connection.
//!
//! Each packet is JSON, after its length on four bytes. A plugin has no way to
//! send one: there is no packet for functions or storage. The only files are the
//! replays of the game, of which a packet holds the list or the header of one.

use std::{io, time::Duration};

use bakingcore::{
    CommandError, ReplayError,
    model::{GameEvent, GameState},
};
use bakingcore_api::{command::Command, rpc::SavedReplay};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::timeout,
};

/// Changes when two versions can no longer understand each other.
pub(crate) const PROTOCOL: u32 = 1;
/// A state holds about 10 kB.
const LONGEST: usize = 1024 * 1024;
/// Until it is known who is there.
pub(crate) const LONGEST_GREETING: usize = 4096;
pub(crate) const SILENCE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Purpose {
    Pair,
    Link,
}

/// Why a PC ends the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Refusal {
    Protocol,
    /// The two PCs are not paired, or no longer.
    Unknown,
    /// Another connection already links the two PCs.
    Duplicate,
    /// No code is shown at the moment.
    NotPairing,
    WrongCode,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CommandProblem {
    Refused,
    Invalid,
    #[serde(other)]
    NotConnected,
}

impl From<CommandError> for CommandProblem {
    fn from(error: CommandError) -> Self {
        match error {
            CommandError::Refused => Self::Refused,
            CommandError::Invalid(_) => Self::Invalid,
            CommandError::NotConnected | CommandError::UnknownSource => Self::NotConnected,
        }
    }
}

impl From<CommandProblem> for CommandError {
    fn from(problem: CommandProblem) -> Self {
        match problem {
            // Commands are checked before they leave, so the other PC follows
            // stricter rules than this one.
            CommandProblem::Refused | CommandProblem::Invalid => Self::Refused,
            CommandProblem::NotConnected => Self::NotConnected,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReplayProblem {
    Refused,
    NotFound,
    #[serde(other)]
    Unreadable,
}

impl From<ReplayError> for ReplayProblem {
    fn from(error: ReplayError) -> Self {
        match error {
            ReplayError::Refused => Self::Refused,
            ReplayError::NotFound => Self::NotFound,
            _ => Self::Unreadable,
        }
    }
}

impl From<ReplayProblem> for ReplayError {
    fn from(problem: ReplayProblem) -> Self {
        match problem {
            ReplayProblem::Refused => Self::Refused,
            ReplayProblem::NotFound => Self::NotFound,
            ReplayProblem::Unreadable => Self::Unreadable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Packet {
    /// The first packet of each side. The PC that made the connection begins.
    Hello {
        protocol: u32,
        name: String,
        purpose: Purpose,
    },
    Refused {
        reason: Refusal,
    },

    /// Pairing: a message of the SPAKE2 exchange, in hexadecimal.
    Exchange {
        message: String,
    },
    /// Pairing: the proof that the sender knows the code.
    Proof {
        proof: String,
    },

    /// What the sender lets the other PC do.
    Offer {
        shares_game: bool,
        accepts_commands: bool,
        /// It can list its replays and open them. Absent from versions that
        /// know nothing of this.
        #[serde(default)]
        shows_replays: Option<bool>,
    },
    /// Asks for the game, beginning with its state. Nothing if absent. The
    /// number comes back with each packet, to tell apart those of an earlier
    /// request.
    Follow {
        stream: Option<u32>,
    },
    State {
        stream: u32,
        state: Box<GameState>,
    },
    /// Says that one `State` was read, so that the sender does not pile them up
    /// on a slow connection.
    StateRead,
    Event {
        stream: u32,
        event: Box<GameEvent>,
    },
    /// This many events could not be kept.
    Lost {
        stream: u32,
        count: u64,
    },
    Command {
        id: u64,
        /// Who asked on the sender's PC, for the log.
        origin: String,
        command: Command,
    },
    CommandAnswer {
        id: u64,
        problem: Option<CommandProblem>,
    },

    /// Asks for the replays that the game saved.
    ListReplays {
        id: u64,
    },
    Replays {
        id: u64,
        replays: Vec<SavedReplay>,
    },
    /// Asks for the header of one of them.
    ReadReplay {
        id: u64,
        name: String,
    },
    ReplayHeader {
        id: u64,
        /// In base64.
        header: String,
    },
    /// The answer when there is none to either question.
    NoReplay {
        id: u64,
        problem: ReplayProblem,
    },

    /// Shows that the sender is still there.
    Ping,
    /// Something a later version says.
    #[serde(other)]
    Unknown,
}

/// Reads a packet. One with an unexpected content is `Unknown`, since a later
/// version may have more to say about the match.
pub(crate) async fn read(
    stream: &mut (impl AsyncRead + Unpin),
    longest: usize,
) -> io::Result<Packet> {
    let length = stream.read_u32().await? as usize;
    if length > longest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the other PC sent too long a packet",
        ));
    }
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).await?;
    Ok(decode(&bytes))
}

pub(crate) async fn read_packet(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Packet> {
    timeout(SILENCE, read(stream, LONGEST))
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

fn decode(bytes: &[u8]) -> Packet {
    serde_json::from_slice(bytes).unwrap_or_else(|error| {
        tracing::debug!(%error, "packet ignored");
        // The sender counts on hearing about its states.
        let kind = serde_json::from_slice::<serde_json::Value>(bytes)
            .ok()
            .and_then(|packet| Some(packet.get("type")?.as_str()? == "state"));
        match kind {
            Some(true) => Packet::State {
                stream: 0,
                state: Box::default(),
            },
            _ => Packet::Unknown,
        }
    })
}

pub(crate) async fn write(
    stream: &mut (impl AsyncWrite + Unpin),
    packet: &Packet,
) -> io::Result<()> {
    let mut bytes = vec![0; 4];
    serde_json::to_writer(&mut bytes, packet)?;
    let length = (bytes.len() - 4) as u32;
    bytes[..4].copy_from_slice(&length.to_be_bytes());
    let sending = async {
        stream.write_all(&bytes).await?;
        stream.flush().await
    };
    timeout(SILENCE, sending)
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use bakingcore::model::{Clock, EventKind};

    #[tokio::test]
    async fn reads_what_it_writes() {
        let packets = [
            Packet::State {
                stream: 1,
                state: Box::default(),
            },
            Packet::Event {
                stream: 1,
                event: Box::new(GameEvent {
                    at: 1_800_000_000_000,
                    match_key: None,
                    in_replay: false,
                    kind: EventKind::ClockChanged(Clock::default()),
                }),
            },
            Packet::Command {
                id: 1,
                origin: "t.a".into(),
                command: Command::SetGameSpeed { speed: 0.5 },
            },
            Packet::Follow { stream: None },
            Packet::Replays {
                id: 2,
                replays: vec![SavedReplay {
                    name: "a".into(),
                    saved_at: 1_800_000_000_000,
                }],
            },
            Packet::NoReplay {
                id: 3,
                problem: ReplayProblem::NotFound,
            },
            Packet::Ping,
        ];
        let mut bytes = Vec::new();
        for packet in &packets {
            write(&mut bytes, packet).await.unwrap();
        }
        let mut stream = &bytes[..];
        for packet in &packets {
            assert_eq!(read_packet(&mut stream).await.unwrap(), *packet);
        }
    }

    #[tokio::test]
    async fn refuses_long_packets_before_reading_them() {
        let mut stream = &[0xff, 0xff, 0xff, 0xff, 0][..];
        let error = read_packet(&mut stream).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn bears_with_later_versions() {
        assert_eq!(decode(br#"{"type":"new","a":1}"#), Packet::Unknown);
        assert_eq!(
            decode(br#"{"type":"event","stream":1,"event":{"type":"new"}}"#),
            Packet::Unknown
        );
        let state = decode(br#"{"type":"state","stream":1,"state":{"connection":"new"}}"#);
        assert!(matches!(state, Packet::State { stream: 0, .. }));
        let old = decode(br#"{"type":"offer","sharesGame":true,"acceptsCommands":true}"#);
        let offer = Packet::Offer {
            shares_game: true,
            accepts_commands: true,
            shows_replays: None,
        };
        assert_eq!(old, offer);
        let refused = decode(br#"{"type":"refused","reason":"new"}"#);
        let reason = Refusal::Other;
        assert_eq!(refused, Packet::Refused { reason });
    }
}
