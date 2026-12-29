//! The match as plugins see it.
//!
//! This is the public model `rl@1`. It is written in JSON with camel case
//! names. Fields may be added to it; removing or changing one means `rl@2`.

use serde::{Deserialize, Serialize};

/// Name and version of the contract described by this module.
pub const CONTRACT: &str = "rl@1";

/// Names one followed game. There is one per connected PC.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(transparent)]
pub struct SourceId(pub String);

impl SourceId {
    /// The game running on this computer.
    pub fn local() -> Self {
        Self("local".into())
    }
}

impl std::fmt::Display for SourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One of the followed games.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    /// Stays the same for a given PC, unlike its name.
    pub id: SourceId,
    /// Name of the PC. Empty if it was not given.
    pub name: String,
    /// The one chosen in the app.
    pub active: bool,
    pub connection: Connection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Connection {
    /// The game is closed, or its Stats API is off.
    #[default]
    Searching,
    Connected,
}

/// Everything known about one game at a given moment.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    pub connection: Connection,
    /// `null` in the menus.
    #[serde(rename = "match")]
    pub current: Option<Match>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Match {
    /// Always present and unique. It is the game's own identifier when there is
    /// one, so it stays the same after a reconnection.
    pub key: String,
    /// The game's identifier, only sent for online and LAN matches.
    pub guid: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub started_at: u64,
    /// The connection was made after the start, so earlier events are unknown.
    pub joined_in_progress: bool,
    pub phase: Phase,
    pub paused: bool,
    pub perspective: Perspective,
    /// Shortcut of the player on this computer, once known.
    pub local_player: Option<u32>,
    pub arena: String,
    pub playlist: Option<i64>,
    pub clock: Clock,
    pub teams: Vec<Team>,
    pub players: Vec<Player>,
    pub ball: Ball,
    /// Player followed by the camera.
    pub target: Option<PlayerRef>,
    pub winner: Option<u8>,
    /// Present when watching a replay file, not a goal replay.
    pub saved_replay: Option<SavedReplay>,
    /// Position in the replay being shown, of either kind.
    pub replay_position: Option<ReplayPosition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Players are joining.
    Waiting,
    Countdown,
    Playing,
    /// Between a goal and its replay.
    Goal,
    GoalReplay,
    Ended,
    Podium,
}

/// From where the match is seen, deduced from what the game shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Perspective {
    /// Not enough information yet, or the player is alone.
    Unknown,
    Player,
    Spectator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Clock {
    pub seconds: i64,
    pub overtime: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub number: u8,
    pub name: String,
    pub score: u32,
    /// CSS colour, such as `#1873FF`.
    pub primary_color: String,
    pub secondary_color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Player {
    /// Unique within the match. Use it to follow a player.
    pub shortcut: u32,
    /// `Platform|Uid|Splitscreen`. Do not rely on it alone to tell players
    /// apart within a match, since bots have no account.
    pub id: String,
    pub name: String,
    pub team: Option<u8>,
    pub stats: PlayerStats,
    pub loadout: Vec<String>,
    pub car: Reading<Car>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlayerStats {
    pub score: u32,
    pub goals: u32,
    pub shots: u32,
    pub assists: u32,
    pub saves: u32,
    pub touches: u32,
    pub car_touches: u32,
    pub demos: u32,
}

/// A value the game may not give, together with the reason.
///
/// Written `{"value": ...}` or `{"missing": "hidden"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Reading<T> {
    Value(T),
    Missing(Missing),
}

impl<T> Reading<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Missing(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Missing {
    /// The game does not show it to this player.
    Hidden,
    /// The player has no car at the moment.
    NoCar,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Car {
    /// As sent by the game. Captures are consistent with km/h.
    pub speed: f64,
    /// From 0 to 100.
    pub boost: u32,
    pub boosting: bool,
    pub on_ground: bool,
    pub on_wall: bool,
    pub powersliding: bool,
    pub supersonic: bool,
    pub demolished: bool,
    pub demolished_by: Option<PlayerRef>,
    /// Rumble item, as named by the game.
    pub item: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Ball {
    pub speed: f64,
    /// Last team to touch the ball.
    pub team: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlayerRef {
    pub shortcut: u32,
    pub name: String,
    pub team: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SavedReplay {
    /// Empty if the replay was already open when the connection was made: the game
    /// only says it once.
    pub file_name: String,
    pub date: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ReplayPosition {
    pub frame: Option<i64>,
    pub seconds: Option<f64>,
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct GameEvent {
    /// Milliseconds since the Unix epoch.
    pub at: u64,
    /// The match it belongs to, see [`Match::key`].
    pub match_key: Option<String>,
    /// It was shown in a replay, so it is not happening now.
    pub in_replay: bool,
    #[serde(flatten)]
    pub kind: EventKind,
}

/// Written `{"type": "goalScored", "data": {...}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EventKind {
    Connected,
    Disconnected,

    MatchStarted,
    /// The match is no longer on screen, whether it was finished or not.
    MatchLeft {
        reason: LeaveReason,
    },
    CountdownStarted,
    RoundStarted,
    ClockChanged(Clock),
    Paused,
    Resumed,
    /// There is no winner when the match was cancelled.
    MatchEnded {
        winner: Option<u8>,
    },
    PodiumStarted,

    /// A goal that counts. Sent once per goal.
    GoalScored(Goal),
    /// A goal seen again in a replay, or in a replay file.
    GoalReplayed(Goal),
    GoalReplayStarted,
    /// The ball just exploded in the replay. Not sent if the replay is skipped.
    GoalReplayEnding,
    GoalReplayEnded,

    BallHit {
        players: Vec<PlayerRef>,
        speed_before: f64,
        speed_after: f64,
        location: Vector3,
    },
    CrossbarHit {
        ball_speed: f64,
        impact_force: f64,
        location: Vector3,
        last_touch: Option<PlayerRef>,
    },
    /// Only sent to spectators.
    BoostPickedUp {
        player: Option<PlayerRef>,
        amount: f64,
        full: bool,
        location: Vector3,
    },
    /// A stat shown in the corner of the screen: save, demolition, assist...
    StatEarned {
        /// Name that does not depend on the game's language.
        stat: String,
        /// Name in the game's language.
        label: String,
        player: Option<PlayerRef>,
        /// The other player involved, such as the one demolished.
        other: Option<PlayerRef>,
    },
    PlayerJoined {
        name: String,
        id: String,
    },
    PlayerLeft {
        name: String,
        id: String,
    },
    ReplayLoaded(SavedReplay),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum LeaveReason {
    /// The game said so.
    Left,
    /// Another match began without a word about the end of this one.
    Replaced,
    /// The game closed, or stopped answering.
    ConnectionLost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub scorer: Option<PlayerRef>,
    pub assister: Option<PlayerRef>,
    pub last_touch: Option<PlayerRef>,
    pub speed: f64,
    /// Length of the round that the goal ended, in seconds.
    pub round_seconds: f64,
    pub location: Vector3,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}
