//! Turns the game's messages into the model.
//!
//! The tracker is a plain state machine: it opens no connection and reads no
//! clock, so a recorded match always gives the same result.

use std::time::Duration;

use bakingcore_protocol::{
    Message,
    message::{self as wire, NO_TEAM},
};

use crate::model::{
    Ball, Car, Clock, Connection, EventKind, GameEvent, GameState, Goal, LeaveReason, Match,
    Missing, Perspective, Phase, Player, PlayerRef, PlayerStats, Reading, ReplayPosition,
    SavedReplay, Team, Vector3,
};

/// Messages of a match may still arrive just after the game said it is over.
const LATE_MESSAGES: Duration = Duration::from_secs(2);
/// How long a match is kept after the connection drops, in case it comes back.
pub(crate) const RECONNECTION_GRACE: Duration = Duration::from_secs(15);
/// After a jump, the game opens the same replay again without saying so.
const REOPENING: Duration = Duration::from_secs(10);
/// No goal replay lasts that long.
const LONGEST_GOAL_REPLAY: Duration = Duration::from_secs(20);
/// Seconds that go by on the clock before a replay is known to be a saved one.
const CLOCK_CHANGES: u32 = 2;
/// The game sends the hit again and again while the ball touches the crossbar.
/// This long without one means that the ball has left it.
const CROSSBAR_LEFT: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
pub struct Tracker {
    state: GameState,
    replay: ReplayFlag,
    clues: Clues,
    /// The saved replay that was just left, and when.
    left_replay: Option<(SavedReplay, u64)>,
    /// A round has begun in the current match.
    played: bool,
    /// The game said that the current match is over. What it shows behind the
    /// final screens, such as replays of the goals, does not count any more.
    over: bool,
    /// One of these replays was announced by an event.
    background_replay: bool,
    /// The match that just ended: its identifier, and when it was left.
    closed: Option<(Option<String>, u64)>,
    lost_at: Option<u64>,
    /// When the game last said that the ball touches the crossbar.
    crossbar_at: Option<u64>,
    events: Vec<GameEvent>,
}

/// The game reports a replay both with events and with a flag on each state,
/// and the two can be a tick apart. This remembers what the flag last said.
#[derive(Debug, Default)]
struct ReplayFlag {
    current: bool,
    /// Whether the flag has confirmed the last change made by an event.
    confirmed: bool,
}

/// What tells a saved replay from the replay of a goal, when the event sent as it
/// opens was missed. The flag is the same for both, but the clock of a match does
/// not move during the replay of a goal.
#[derive(Debug, Default)]
struct Clues {
    /// A goal was scored, so what is shown may be its replay.
    goal: bool,
    /// Since when the flag is there, without a pause, and the clock at that time.
    since: Option<(u64, i64)>,
    clock_changes: u32,
    /// The replay was recognised with these clues, which may be wrong.
    deduced: bool,
}

/// When in a match the game sends a message.
#[derive(Clone, Copy, PartialEq)]
enum Opening {
    /// Sent when a match begins.
    Start,
    /// Sent at any time during a match.
    Ongoing,
}

impl Tracker {
    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// Takes the events produced since the last call.
    pub fn take_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn connected(&mut self, at: u64) {
        self.state.connection = Connection::Connected;
        self.emit(at, EventKind::Connected);
        // Without an identifier there is no way to tell that it is still the
        // same match, so it is safer to begin again.
        if self
            .state
            .current
            .as_ref()
            .is_some_and(|m| m.guid.is_none())
        {
            self.leave(at, LeaveReason::ConnectionLost);
        }
        self.lost_at = None;
    }

    pub fn disconnected(&mut self, at: u64) {
        if self.state.connection == Connection::Searching {
            return;
        }
        self.state.connection = Connection::Searching;
        self.lost_at = Some(at);
        self.emit(at, EventKind::Disconnected);
    }

    /// Lets go of a match whose connection has been lost for too long. Returns
    /// whether something changed.
    pub fn expire(&mut self, at: u64) -> bool {
        let expired = self
            .lost_at
            .is_some_and(|lost| at.saturating_sub(lost) >= RECONNECTION_GRACE.as_millis() as u64);
        if !expired {
            return false;
        }
        self.lost_at = None;
        self.leave(at, LeaveReason::ConnectionLost)
    }

    /// Applies one message received at `at`, in milliseconds since the epoch.
    pub fn apply(&mut self, message: &Message, at: u64) {
        use Opening::{Ongoing, Start};

        match message {
            Message::UpdateState(update) => {
                if self.enter(&update.match_guid, Ongoing, at) {
                    self.update(update, at);
                }
            }
            Message::MatchCreated(data) => {
                // Without identifiers, only the order of events tells two
                // matches apart: this one begins another if a round was played.
                if self.played && data.match_guid.is_none() {
                    self.leave(at, LeaveReason::Replaced);
                }
                self.enter(&data.match_guid, Start, at);
            }
            Message::MatchInitialized(data) => {
                self.enter(&data.match_guid, Start, at);
            }
            Message::ReplayCreated(data) => {
                if self.played {
                    self.leave(at, LeaveReason::Replaced);
                }
                self.enter(&data.match_guid, Start, at);
                let replay = SavedReplay {
                    file_name: data.file_name.clone(),
                    date: data.date.clone(),
                };
                if let Some(current) = &mut self.state.current {
                    current.saved_replay = Some(replay.clone());
                }
                self.emit(at, EventKind::ReplayLoaded(replay));
            }
            Message::MatchDestroyed(_) => {
                self.leave(at, LeaveReason::Left);
            }
            Message::CountdownBegin(data) => {
                if self.enter(&data.match_guid, Ongoing, at) && !self.in_background_replay() {
                    // Another game may begin without a word about a new match.
                    self.over = false;
                    self.end_goal_replay(at);
                    self.set_phase(Phase::Countdown);
                    self.emit(at, EventKind::CountdownStarted);
                }
            }
            Message::RoundStarted(data) => {
                if self.enter(&data.match_guid, Ongoing, at) && !self.over {
                    // A match has a countdown between a replay and this.
                    if self.replay.current && !self.in_saved_replay() {
                        self.deduce_saved_replay(at);
                    }
                    self.end_goal_replay(at);
                    self.set_phase(Phase::Playing);
                    self.emit(at, EventKind::RoundStarted);
                }
            }
            Message::ClockUpdatedSeconds(data) => {
                if self.enter(&data.match_guid, Ongoing, at) && !self.over {
                    let clock = Clock {
                        seconds: data.time_seconds,
                        overtime: data.overtime,
                    };
                    if let Some(current) = &mut self.state.current {
                        current.clock = clock;
                    }
                    self.emit(at, EventKind::ClockChanged(clock));
                }
            }
            Message::MatchPaused(data) => self.set_paused(&data.match_guid, true, at),
            Message::MatchUnpaused(data) => self.set_paused(&data.match_guid, false, at),
            Message::GoalScored(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    self.goal(data, at);
                }
            }
            Message::GoalReplayStart(data) => {
                if !self.enter(&data.match_guid, Ongoing, at) {
                    return;
                }
                if self.over {
                    self.background_replay = true;
                } else {
                    self.clues.goal = true;
                    self.replay.confirmed = self.replay.current;
                    self.start_goal_replay(at);
                }
            }
            Message::GoalReplayWillEnd(data) => {
                if self.enter(&data.match_guid, Ongoing, at) && !self.over {
                    self.emit(at, EventKind::GoalReplayEnding);
                }
            }
            Message::GoalReplayEnd(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    self.background_replay = false;
                    self.end_goal_replay(at);
                }
            }
            Message::MatchEnded(data) => {
                if self.enter(&data.match_guid, Ongoing, at) && !self.in_background_replay() {
                    let winner = team(data.winner_team_num);
                    self.end_goal_replay(at);
                    self.set_phase(Phase::Ended);
                    if let Some(current) = &mut self.state.current {
                        current.winner = winner;
                    }
                    self.over = !self.in_saved_replay();
                    // It counts even if the replay of the last goal is still there.
                    self.emit_with(at, !self.over, EventKind::MatchEnded { winner });
                }
            }
            Message::PodiumStart(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    self.set_phase(Phase::Podium);
                    self.over = !self.in_saved_replay();
                    self.emit_with(at, !self.over, EventKind::PodiumStarted);
                }
            }
            Message::BallHit(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    let hit = EventKind::BallHit {
                        players: data.players.iter().filter_map(player_ref).collect(),
                        speed_before: data.ball.pre_hit_speed,
                        speed_after: data.ball.post_hit_speed,
                        location: location(&data.ball.location),
                    };
                    self.emit(at, hit);
                }
            }
            Message::CrossbarHit(data) => {
                if self.enter(&data.match_guid, Ongoing, at) && self.reaches_crossbar(at) {
                    let hit = EventKind::CrossbarHit {
                        ball_speed: data.ball_speed,
                        impact_force: data.impact_force,
                        location: location(&data.ball_location),
                        last_touch: player_ref(&data.ball_last_touch.player),
                    };
                    self.emit(at, hit);
                }
            }
            Message::BoostPickup(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    if let Some(current) = &mut self.state.current {
                        current.perspective = Perspective::Spectator;
                        current.local_player = None;
                    }
                    let pickup = EventKind::BoostPickedUp {
                        player: player_ref(&data.player),
                        amount: data.boost_amount,
                        full: data.boost_type == "BoostType_Pill",
                        location: location(&data.location),
                    };
                    self.emit_with(at, data.replay, pickup);
                }
            }
            Message::StatfeedEvent(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    let stat = EventKind::StatEarned {
                        stat: data.event_name.clone(),
                        label: data.label.clone(),
                        player: player_ref(&data.main_target),
                        other: data.secondary_target.as_ref().and_then(player_ref),
                    };
                    self.emit(at, stat);
                }
            }
            Message::PlayerJoined(data) => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    let joined = EventKind::PlayerJoined {
                        name: data.player_name.clone(),
                        id: data.primary_id.clone(),
                    };
                    self.emit(at, joined);
                }
            }
            // Players also leave just after the match, and this message may not say
            // which match it was. It never begins one.
            Message::PlayerLeft(data) if self.state.current.is_some() => {
                if self.enter(&data.match_guid, Ongoing, at) {
                    let left = EventKind::PlayerLeft {
                        name: data.player_name.clone(),
                        id: data.primary_id.clone(),
                    };
                    self.emit(at, left);
                }
            }
            Message::PlayerLeft(_) | Message::Unknown(_) => {}
        }
    }

    /// Makes sure the current match is the one a message talks about. Returns
    /// `false` when the message is a leftover from a match already left.
    fn enter(&mut self, guid: &Option<String>, opening: Opening, at: u64) -> bool {
        let guid = guid.as_deref().filter(|guid| !guid.is_empty());

        if let Some(current) = &mut self.state.current {
            match (&current.guid, guid) {
                (Some(known), Some(new)) if known != new => {
                    self.leave(at, LeaveReason::Replaced);
                }
                (None, Some(new)) => {
                    current.guid = Some(new.to_owned());
                }
                _ => {}
            }
        } else if opening == Opening::Ongoing
            && let Some((closed, left_at)) = &self.closed
            && closed.as_deref() == guid
            && at.saturating_sub(*left_at) < LATE_MESSAGES.as_millis() as u64
        {
            return false;
        }

        if let Some(current) = &mut self.state.current {
            if opening == Opening::Start && !self.played {
                current.joined_in_progress = false;
            }
            return true;
        }

        self.closed = None;
        self.played = false;
        self.over = false;
        self.background_replay = false;
        self.replay = ReplayFlag::default();
        self.clues = Clues::default();
        self.state.current = Some(Match {
            key: guid.map_or_else(|| format!("local-{at}"), str::to_owned),
            guid: guid.map(str::to_owned),
            started_at: at,
            joined_in_progress: opening == Opening::Ongoing,
            phase: Phase::Waiting,
            paused: false,
            perspective: Perspective::Unknown,
            local_player: None,
            arena: String::new(),
            playlist: None,
            clock: Clock::default(),
            teams: Vec::new(),
            players: Vec::new(),
            ball: Ball::default(),
            target: None,
            winner: None,
            saved_replay: None,
            replay_position: None,
        });
        self.emit(at, EventKind::MatchStarted);
        true
    }

    fn leave(&mut self, at: u64, reason: LeaveReason) -> bool {
        let Some(current) = &self.state.current else {
            return false;
        };
        self.closed = Some((current.guid.clone(), at));
        self.left_replay = current.saved_replay.clone().map(|replay| (replay, at));
        self.emit(at, EventKind::MatchLeft { reason });
        self.state.current = None;
        self.replay = ReplayFlag::default();
        self.played = false;
        true
    }

    fn update(&mut self, update: &wire::UpdateState, at: u64) {
        let game = &update.game;
        let current = self.state.current.as_ref();
        if game.has_winner
            && current.is_some_and(|m| m.phase == Phase::Waiting && m.joined_in_progress)
        {
            // The connection was made after the end.
            self.set_phase(Phase::Ended);
            self.over = true;
        }
        if self.over && game.replay {
            self.replay.current = true;
            // The score, the players and the clock are those of the replay.
            // They are only better than nothing.
            if self
                .state
                .current
                .as_ref()
                .is_some_and(|m| m.teams.is_empty())
            {
                self.show(update);
            }
            return;
        }
        self.look_for_saved_replay(game, at);
        self.follow_replay_flag(game.replay, at);
        self.show(update);
    }

    /// Copies what a state says to the current match.
    fn show(&mut self, update: &wire::UpdateState) {
        let game = &update.game;
        let Some(current) = &mut self.state.current else {
            return;
        };

        current.arena.clone_from(&game.arena);
        current.playlist = game.playlist_id;
        current.clock = Clock {
            seconds: game.time_seconds,
            overtime: game.overtime,
        };
        current.ball = Ball {
            speed: game.ball.speed,
            team: team(game.ball.team_num),
        };
        current.teams = game.teams.iter().map(convert_team).collect();
        current.target = game
            .target
            .as_ref()
            .filter(|_| game.has_target)
            .and_then(player_ref);
        current.replay_position =
            (game.frame.is_some() || game.elapsed.is_some()).then_some(ReplayPosition {
                frame: game.frame,
                seconds: game.elapsed,
            });
        // The end of the match gives the number of the team, which this must not
        // replace. Two teams may also have the same name, or none.
        if game.has_winner && current.winner.is_none() {
            let mut named = current.teams.iter().filter(|team| team.name == game.winner);
            if let (Some(team), None) = (named.next(), named.next()) {
                current.winner = Some(team.number);
            }
        }

        // A replay may show every car, whoever is watching.
        if !game.replay && current.saved_replay.is_none() {
            deduce_perspective(current, &update.players);
        }
        let everything_shown = current.perspective == Perspective::Spectator;
        current.players = update
            .players
            .iter()
            .map(|player| convert_player(player, everything_shown))
            .collect();

        // The connection was made during the match, so no event gave the phase.
        if current.phase == Phase::Waiting && current.joined_in_progress {
            current.phase = Phase::Playing;
            self.played = true;
        }
        if game.has_winner && current.phase == Phase::Playing {
            current.phase = Phase::Ended;
        }
    }

    /// Recognises a saved replay whose opening was missed.
    fn look_for_saved_replay(&mut self, game: &wire::Game, at: u64) {
        if self.in_saved_replay() {
            // It was the replay of a goal after all.
            if self.clues.deduced && !game.replay {
                self.clues = Clues::default();
                if let Some(current) = &mut self.state.current {
                    current.saved_replay = None;
                }
            }
            return;
        }
        let paused = self.state.current.as_ref().is_some_and(|m| m.paused);
        if !game.replay || self.clues.goal {
            self.clues.since = None;
            self.clues.clock_changes = 0;
            return;
        }

        let reopened = self
            .left_replay
            .as_ref()
            .is_some_and(|(_, left)| at.saturating_sub(*left) < REOPENING.as_millis() as u64);
        let (since, clock) = match self.clues.since {
            Some(since) if !paused => since,
            _ => (at, game.time_seconds),
        };
        if clock != game.time_seconds {
            self.clues.clock_changes += 1;
        }
        self.clues.since = Some((since, game.time_seconds));
        if reopened
            || self.clues.clock_changes >= CLOCK_CHANGES
            || at.saturating_sub(since) >= LONGEST_GOAL_REPLAY.as_millis() as u64
        {
            self.deduce_saved_replay(at);
        }
    }

    fn deduce_saved_replay(&mut self, at: u64) {
        // The name is only known if the same replay was just open.
        let known = self
            .left_replay
            .take()
            .filter(|(_, left)| at.saturating_sub(*left) < REOPENING.as_millis() as u64);
        let replay = known.map(|(replay, _)| replay).unwrap_or(SavedReplay {
            file_name: String::new(),
            date: String::new(),
        });
        if self.phase() == Some(Phase::GoalReplay) {
            self.end_goal_replay(at);
            self.set_phase(Phase::Playing);
        }
        if let Some(current) = &mut self.state.current {
            current.saved_replay = Some(replay.clone());
        }
        self.clues.deduced = true;
        self.emit(at, EventKind::ReplayLoaded(replay));
    }

    fn in_saved_replay(&self) -> bool {
        let current = self.state.current.as_ref();
        current.is_some_and(|current| current.saved_replay.is_some())
    }

    /// Follows the flag when no event announced the change: the connection was
    /// made during the replay, or this version of the game sends no such event.
    fn follow_replay_flag(&mut self, flag: bool, at: u64) {
        let changed = flag != self.replay.current;
        self.replay.current = flag;
        let Some(current) = &self.state.current else {
            return;
        };
        if current.saved_replay.is_some() {
            return;
        }

        let shown = current.phase == Phase::GoalReplay;
        if flag == shown {
            self.replay.confirmed = true;
        } else if changed || self.replay.confirmed {
            if flag {
                self.start_goal_replay(at);
            } else {
                self.end_goal_replay(at);
            }
            self.replay.confirmed = true;
        }
    }

    fn start_goal_replay(&mut self, at: u64) {
        if self.phase() != Some(Phase::GoalReplay) {
            self.set_phase(Phase::GoalReplay);
            self.emit(at, EventKind::GoalReplayStarted);
        }
    }

    /// What follows a replay is a countdown, or the end of the match.
    fn end_goal_replay(&mut self, at: u64) {
        if self.phase() == Some(Phase::GoalReplay) {
            self.replay.confirmed = !self.replay.current;
            self.emit(at, EventKind::GoalReplayEnded);
            self.set_phase(Phase::Countdown);
        }
    }

    fn goal(&mut self, data: &wire::GoalScored, at: u64) {
        let goal = Goal {
            scorer: player_ref(&data.scorer),
            assister: data.assister.as_ref().and_then(player_ref),
            last_touch: player_ref(&data.ball_last_touch.player),
            speed: data.goal_speed,
            round_seconds: data.goal_time,
            location: location(&data.impact_location),
        };
        // At the end of a goal replay, the game sends the goal again with no
        // scorer and no speed.
        let echo = goal.scorer.is_none() && goal.speed == 0.0;
        if echo || self.replay.current || self.in_replay() {
            self.emit_with(at, true, EventKind::GoalReplayed(goal));
        } else {
            self.clues.goal = true;
            if !self.over {
                self.set_phase(Phase::Goal);
            }
            self.emit(at, EventKind::GoalScored(goal));
        }
    }

    /// Whether this hit is the first of a contact between the ball and the crossbar.
    fn reaches_crossbar(&mut self, at: u64) -> bool {
        let last = self.crossbar_at.replace(at);
        last.is_none_or(|last| at.saturating_sub(last) >= CROSSBAR_LEFT.as_millis() as u64)
    }

    fn set_paused(&mut self, guid: &Option<String>, paused: bool, at: u64) {
        if !self.enter(guid, Opening::Ongoing, at) {
            return;
        }
        if let Some(current) = &mut self.state.current {
            current.paused = paused;
        }
        self.emit(
            at,
            if paused {
                EventKind::Paused
            } else {
                EventKind::Resumed
            },
        );
    }

    fn phase(&self) -> Option<Phase> {
        self.state.current.as_ref().map(|current| current.phase)
    }

    fn set_phase(&mut self, phase: Phase) {
        if let Some(current) = &mut self.state.current {
            current.phase = phase;
            self.played |= phase != Phase::Waiting && phase != Phase::Countdown;
        }
    }

    fn in_replay(&self) -> bool {
        self.phase() == Some(Phase::GoalReplay)
            || self.in_saved_replay()
            || self.in_background_replay()
    }

    /// Whether the game shows a replay behind the screens of the end.
    fn in_background_replay(&self) -> bool {
        self.over && (self.replay.current || self.background_replay)
    }

    fn emit(&mut self, at: u64, kind: EventKind) {
        self.emit_with(at, self.in_replay(), kind);
    }

    fn emit_with(&mut self, at: u64, in_replay: bool, kind: EventKind) {
        self.events.push(GameEvent {
            at,
            match_key: self.state.current.as_ref().map(|m| m.key.clone()),
            in_replay,
            kind,
        });
    }
}

/// A player sees the details of their team's cars, a spectator those of every car.
fn deduce_perspective(current: &mut Match, players: &[wire::Player]) {
    let shown: Vec<_> = players.iter().filter(|p| shows_car(p)).collect();
    let both_teams = shown
        .iter()
        .any(|player| player.team_num != shown[0].team_num);

    if both_teams {
        current.perspective = Perspective::Spectator;
        current.local_player = None;
    } else if current.perspective != Perspective::Spectator
        && !shown.is_empty()
        && shown.len() < players.len()
    {
        current.perspective = Perspective::Player;
        // While playing, the camera follows the local player.
        let followed = current.target.as_ref().map(|target| target.shortcut);
        let local = shown
            .iter()
            .map(|player| number(player.shortcut))
            .find(|shortcut| shown.len() == 1 || Some(*shortcut) == followed);
        current.local_player = local.or(current.local_player);
    }
}

/// The game leaves out the car fields that are zero or `false`, so one of them
/// is enough to know that the car is shown.
fn shows_car(player: &wire::Player) -> bool {
    player.has_car.is_some()
        || player.speed.is_some()
        || player.boost.is_some()
        || player.on_ground.is_some()
        || player.demolished.is_some()
}

fn convert_player(player: &wire::Player, everything_shown: bool) -> Player {
    // Nobody without a car has a speed or boost.
    let moves = player.speed.is_some() || player.boost.is_some();
    let car = if !shows_car(player) && !everything_shown {
        Reading::Missing(Missing::Hidden)
    } else if !player.has_car.unwrap_or(moves) {
        Reading::Missing(Missing::NoCar)
    } else {
        Reading::Value(Car {
            speed: player.speed.unwrap_or_default(),
            boost: number(player.boost.unwrap_or_default()),
            boosting: player.boosting.unwrap_or_default(),
            on_ground: player.on_ground.unwrap_or_default(),
            on_wall: player.on_wall.unwrap_or_default(),
            powersliding: player.powersliding.unwrap_or_default(),
            supersonic: player.supersonic.unwrap_or_default(),
            demolished: player.demolished.unwrap_or_default(),
            demolished_by: player.attacker.as_ref().and_then(player_ref),
            // The game writes `None` for a player who holds nothing.
            item: player
                .pickup_class
                .clone()
                .filter(|item| !item.is_empty() && item != "None"),
        })
    };

    Player {
        shortcut: number(player.shortcut),
        id: player.primary_id.clone(),
        name: player.name.clone(),
        team: team(player.team_num),
        stats: PlayerStats {
            score: number(player.score),
            goals: number(player.goals),
            shots: number(player.shots),
            assists: number(player.assists),
            saves: number(player.saves),
            touches: number(player.touches),
            car_touches: number(player.car_touches),
            demos: number(player.demos),
        },
        loadout: player.loadout.clone().unwrap_or_default(),
        car,
    }
}

fn convert_team(team: &wire::Team) -> Team {
    Team {
        number: u8::try_from(team.team_num).unwrap_or(u8::MAX),
        name: team.name.clone(),
        score: number(team.score),
        primary_color: css_color(&team.color_primary),
        secondary_color: css_color(&team.color_secondary),
    }
}

fn css_color(hex: &str) -> String {
    if hex.is_empty() {
        String::new()
    } else {
        format!("#{}", hex.trim_start_matches('#'))
    }
}

/// The game fills references to nobody with an empty name and zeros.
fn player_ref(player: &wire::PlayerRef) -> Option<PlayerRef> {
    (!player.name.is_empty() || player.shortcut != 0).then(|| PlayerRef {
        shortcut: number(player.shortcut),
        name: player.name.clone(),
        team: team(player.team_num),
    })
}

fn team(number: i64) -> Option<u8> {
    (number != NO_TEAM)
        .then(|| u8::try_from(number).ok())
        .flatten()
}

fn number(value: i64) -> u32 {
    u32::try_from(value).unwrap_or_default()
}

fn location(vector: &wire::Vector) -> Vector3 {
    Vector3 {
        x: vector.x,
        y: vector.y,
        z: vector.z,
    }
}
