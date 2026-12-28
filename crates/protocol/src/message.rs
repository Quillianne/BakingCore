//! Typed content of the messages.
//!
//! Field names and meanings follow the official reference. Every field may be
//! missing: some are only sent to spectators, and in captures of the real game
//! a car field whose value is zero or `false` is left out entirely. Such fields
//! are optional here, and the core decides what an absence means.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::envelope::RawMessage;

/// Team number the game uses for a ball nobody has touched yet.
pub const NO_TEAM: i64 = 255;

/// Whole numbers sometimes arrive with a decimal part, or as `null`.
fn whole<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    Ok(optional_whole(deserializer)?.unwrap_or_default())
}

fn optional_whole<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Number {
        Whole(i64),
        Decimal(f64),
    }
    Ok(
        Option::<Number>::deserialize(deserializer)?.map(|number| match number {
            Number::Whole(value) => value,
            Number::Decimal(value) => value as i64,
        }),
    )
}

fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Declares a structure of the wire format: all fields default when missing,
/// and optional ones are left out when written.
macro_rules! wire {
    ($(
        $(#[$meta:meta])*
        $name:ident { $( $(#[$field_meta:meta])* $field:ident: $type:ty, )* }
    )*) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "PascalCase", default)]
        pub struct $name { $( $(#[$field_meta])* pub $field: $type, )* }
    )*};
}

wire! {
    /// Identifies a player in an event. `shortcut` is the spectator key bound to
    /// them, unique within a match.
    PlayerRef {
        #[serde(deserialize_with = "or_default")]
        name: String,
        #[serde(deserialize_with = "whole")]
        shortcut: i64,
        #[serde(deserialize_with = "whole")]
        team_num: i64,
    }

    Vector {
        x: f64,
        y: f64,
        z: f64,
    }

    LastTouch {
        player: PlayerRef,
        speed: f64,
    }

    /// Sent `PacketSendRate` times per second.
    UpdateState {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        #[serde(deserialize_with = "or_default")]
        players: Vec<Player>,
        #[serde(deserialize_with = "or_default")]
        game: Game,
    }

    Player {
        #[serde(deserialize_with = "or_default")]
        name: String,
        /// `Platform|Uid|Splitscreen`
        #[serde(deserialize_with = "or_default")]
        primary_id: String,
        #[serde(deserialize_with = "whole")]
        shortcut: i64,
        #[serde(deserialize_with = "whole")]
        team_num: i64,
        #[serde(deserialize_with = "whole")]
        score: i64,
        #[serde(deserialize_with = "whole")]
        goals: i64,
        #[serde(deserialize_with = "whole")]
        shots: i64,
        #[serde(deserialize_with = "whole")]
        assists: i64,
        #[serde(deserialize_with = "whole")]
        saves: i64,
        #[serde(deserialize_with = "whole")]
        touches: i64,
        #[serde(deserialize_with = "whole")]
        car_touches: i64,
        #[serde(deserialize_with = "whole")]
        demos: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        loadout: Option<Vec<String>>,
        #[serde(rename = "bHasCar", skip_serializing_if = "Option::is_none")]
        has_car: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        speed: Option<f64>,
        #[serde(deserialize_with = "optional_whole", skip_serializing_if = "Option::is_none")]
        boost: Option<i64>,
        #[serde(rename = "bBoosting", skip_serializing_if = "Option::is_none")]
        boosting: Option<bool>,
        #[serde(rename = "bOnGround", skip_serializing_if = "Option::is_none")]
        on_ground: Option<bool>,
        #[serde(rename = "bOnWall", skip_serializing_if = "Option::is_none")]
        on_wall: Option<bool>,
        #[serde(rename = "bPowersliding", skip_serializing_if = "Option::is_none")]
        powersliding: Option<bool>,
        #[serde(rename = "bDemolished", skip_serializing_if = "Option::is_none")]
        demolished: Option<bool>,
        #[serde(rename = "bSupersonic", skip_serializing_if = "Option::is_none")]
        supersonic: Option<bool>,
        /// Rumble item held by the player.
        #[serde(skip_serializing_if = "Option::is_none")]
        pickup_class: Option<String>,
        /// Who demolished the player.
        #[serde(skip_serializing_if = "Option::is_none")]
        attacker: Option<PlayerRef>,
    }

    Game {
        #[serde(deserialize_with = "or_default")]
        teams: Vec<Team>,
        #[serde(deserialize_with = "optional_whole", skip_serializing_if = "Option::is_none")]
        playlist_id: Option<i64>,
        #[serde(deserialize_with = "whole")]
        time_seconds: i64,
        #[serde(rename = "bOvertime")]
        overtime: bool,
        #[serde(deserialize_with = "or_default")]
        ball: Ball,
        #[serde(rename = "bReplay")]
        replay: bool,
        #[serde(rename = "bHasWinner")]
        has_winner: bool,
        /// Name of the winning team, empty until there is one.
        #[serde(deserialize_with = "or_default")]
        winner: String,
        #[serde(deserialize_with = "or_default")]
        arena: String,
        #[serde(rename = "bHasTarget")]
        has_target: bool,
        /// Player followed by the camera.
        #[serde(skip_serializing_if = "Option::is_none")]
        target: Option<PlayerRef>,
        /// Only while a replay is active.
        #[serde(deserialize_with = "optional_whole", skip_serializing_if = "Option::is_none")]
        frame: Option<i64>,
        /// Only while a replay is active.
        #[serde(skip_serializing_if = "Option::is_none")]
        elapsed: Option<f64>,
    }

    Team {
        #[serde(deserialize_with = "or_default")]
        name: String,
        #[serde(deserialize_with = "whole")]
        team_num: i64,
        #[serde(deserialize_with = "whole")]
        score: i64,
        /// Hexadecimal colour without `#`.
        #[serde(deserialize_with = "or_default")]
        color_primary: String,
        #[serde(deserialize_with = "or_default")]
        color_secondary: String,
    }

    Ball {
        speed: f64,
        /// Last team to touch the ball, [`NO_TEAM`] if none has.
        #[serde(deserialize_with = "whole")]
        team_num: i64,
    }

    /// Content of the events that only say which match they belong to.
    MatchOnly {
        /// Only sent for online and LAN matches.
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
    }

    BallHit {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        players: Vec<PlayerRef>,
        ball: HitBall,
    }

    HitBall {
        pre_hit_speed: f64,
        post_hit_speed: f64,
        location: Vector,
    }

    BoostPickup {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        player: PlayerRef,
        location: Vector,
        boost_amount: f64,
        /// `BoostType_Pad` or `BoostType_Pill`
        boost_type: String,
        #[serde(rename = "bReplay")]
        replay: bool,
    }

    ClockUpdatedSeconds {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        #[serde(deserialize_with = "whole")]
        time_seconds: i64,
        #[serde(rename = "bOvertime")]
        overtime: bool,
    }

    CrossbarHit {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        ball_location: Vector,
        ball_speed: f64,
        impact_force: f64,
        ball_last_touch: LastTouch,
    }

    GoalScored {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        goal_speed: f64,
        /// Length of the round that the goal ended, in seconds.
        goal_time: f64,
        impact_location: Vector,
        scorer: PlayerRef,
        #[serde(skip_serializing_if = "Option::is_none")]
        assister: Option<PlayerRef>,
        ball_last_touch: LastTouch,
    }

    MatchEnded {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        /// `-1` when the match ended without a winner.
        #[serde(deserialize_with = "whole")]
        winner_team_num: i64,
    }

    /// Content of `PlayerJoined` and `PlayerLeft`.
    PlayerPresence {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        player_name: String,
        primary_id: String,
    }

    ReplayCreated {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        file_name: String,
        date: String,
    }

    StatfeedEvent {
        #[serde(skip_serializing_if = "Option::is_none")]
        match_guid: Option<String>,
        /// Name that does not depend on the language, such as `Demolish`.
        event_name: String,
        /// Label in the game's language.
        #[serde(rename = "Type")]
        label: String,
        main_target: PlayerRef,
        #[serde(skip_serializing_if = "Option::is_none")]
        secondary_target: Option<PlayerRef>,
    }
}

#[derive(Debug, thiserror::Error)]
#[error("unexpected content in `{event}`: {source}")]
pub struct DecodeError {
    pub event: String,
    pub source: serde_json::Error,
}

macro_rules! messages {
    ($( $name:ident($type:ty), )*) => {
        /// Every message of the official reference.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Message {
            $( $name($type), )*
            /// A message this version does not know. Its raw content is still
            /// passed on, so a game update never hides anything.
            Unknown(RawMessage),
        }

        impl Message {
            pub fn decode(raw: &RawMessage) -> Result<Self, DecodeError> {
                match raw.event.as_str() {
                    $( stringify!($name) => <$type>::deserialize(&raw.data)
                        .map(Self::$name)
                        .map_err(|source| DecodeError { event: raw.event.clone(), source }), )*
                    _ => Ok(Self::Unknown(raw.clone())),
                }
            }

            pub fn to_raw(&self) -> RawMessage {
                match self {
                    $( Self::$name(data) => RawMessage::new(
                        stringify!($name),
                        // These structures hold only strings, numbers and lists.
                        serde_json::to_value(data).unwrap_or(Value::Null),
                    ), )*
                    Self::Unknown(raw) => raw.clone(),
                }
            }
        }
    };
}

messages! {
    UpdateState(Box<UpdateState>),
    BallHit(BallHit),
    BoostPickup(BoostPickup),
    ClockUpdatedSeconds(ClockUpdatedSeconds),
    CountdownBegin(MatchOnly),
    CrossbarHit(CrossbarHit),
    GoalReplayEnd(MatchOnly),
    GoalReplayStart(MatchOnly),
    GoalReplayWillEnd(MatchOnly),
    GoalScored(GoalScored),
    MatchCreated(MatchOnly),
    MatchDestroyed(MatchOnly),
    MatchEnded(MatchEnded),
    MatchInitialized(MatchOnly),
    MatchPaused(MatchOnly),
    MatchUnpaused(MatchOnly),
    PlayerJoined(PlayerPresence),
    PlayerLeft(PlayerPresence),
    PodiumStart(MatchOnly),
    ReplayCreated(ReplayCreated),
    RoundStarted(MatchOnly),
    StatfeedEvent(StatfeedEvent),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decode(event: &str, data: Value) -> Message {
        Message::decode(&RawMessage::new(event, data)).unwrap()
    }

    /// Same shape as a capture of the game: the first player is the one
    /// playing, the second is an opponent whose car is hidden.
    #[test]
    fn reads_a_state_and_keeps_absences() {
        let Message::UpdateState(state) = decode(
            "UpdateState",
            json!({
                "MatchGuid": "0123456789ABCDEF0123456789ABCDEF",
                "Players": [
                    { "Name": "Blue One", "PrimaryId": "Steam|1|0", "Shortcut": 1, "TeamNum": 0,
                      "Score": 0, "Goals": 0, "Shots": 0, "Assists": 0, "Saves": 0, "Touches": 0,
                      "CarTouches": 0, "Demos": 0, "bOnGround": true, "bHasCar": true,
                      "Speed": 0.0097, "Boost": 33 },
                    { "Name": "Orange One", "PrimaryId": "Epic|2|0", "Shortcut": 5, "TeamNum": 1,
                      "Score": 324, "Goals": 1, "Shots": 1, "Assists": 0, "Saves": 0,
                      "Touches": 264, "CarTouches": 0, "Demos": 0 }
                ],
                "Game": {
                    "Teams": [
                        { "Name": "Blue", "TeamNum": 0, "Score": 0, "ColorPrimary": "1873FF", "ColorSecondary": "E5E5E5" },
                        { "Name": "Orange", "TeamNum": 1, "Score": 1, "ColorPrimary": "C26418", "ColorSecondary": "E5E5E5" }
                    ],
                    "TimeSeconds": 81, "bOvertime": false, "Ball": { "Speed": 50.02, "TeamNum": 1 },
                    "bReplay": false, "bHasWinner": false, "Winner": "", "Arena": "cs_p",
                    "bHasTarget": true, "Target": { "Name": "Blue One", "Shortcut": 1, "TeamNum": 0 }
                }
            }),
        ) else {
            panic!("not a state");
        };

        assert_eq!(state.players[0].boost, Some(33));
        assert_eq!(state.players[0].supersonic, None);
        assert_eq!(state.players[1].score, 324);
        assert_eq!(state.players[1].boost, None);
        assert_eq!(state.game.playlist_id, None);
        assert_eq!(state.game.target.as_ref().unwrap().name, "Blue One");
    }

    #[test]
    fn accepts_numbers_in_either_form() {
        let Message::GoalScored(goal) = decode(
            "GoalScored",
            json!({ "GoalTime": 127, "Scorer": { "Shortcut": 1.0 } }),
        ) else {
            panic!("not a goal");
        };
        assert_eq!(goal.goal_time, 127.0);
        assert_eq!(goal.scorer.shortcut, 1);
        assert_eq!(goal.assister, None);
    }

    #[test]
    fn keeps_messages_it_does_not_know() {
        let raw = RawMessage::new("SomethingNew", json!({ "Value": 1 }));
        assert_eq!(Message::decode(&raw).unwrap(), Message::Unknown(raw));
    }

    #[test]
    fn writes_what_it_reads() {
        let raw = RawMessage::new(
            "StatfeedEvent",
            json!({
                "EventName": "Demolish", "Type": "Demolition",
                "MainTarget": { "Name": "A", "Shortcut": 1, "TeamNum": 0 },
                "SecondaryTarget": { "Name": "B", "Shortcut": 5, "TeamNum": 1 }
            }),
        );
        assert_eq!(Message::decode(&raw).unwrap().to_raw(), raw);
    }
}
