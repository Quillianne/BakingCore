//! A match that plays itself.
//!
//! It is not a physics engine. It produces plausible numbers, and above all the
//! messages of a real match in the order the game sends them.

use std::time::Duration;

use bakingcore_protocol::{
    Command, Message,
    command::Focus,
    message::{
        Ball, BallHit, BoostPickup, ClockUpdatedSeconds, CrossbarHit, Game, GoalScored, HitBall,
        LastTouch, MatchEnded, MatchOnly, NO_TEAM, Player, PlayerPresence, PlayerRef,
        ReplayCreated, StatfeedEvent, Team, UpdateState, Vector,
    },
};

use crate::scenario::{Action, Scenario, View};

/// Longest advance made at once, so that nothing is skipped at high speed.
const MAX_STEP: f64 = 1.0 / 30.0;
const WAITING: f64 = 2.0;
const COUNTDOWN: f64 = 3.0;
const CELEBRATION: f64 = 2.0;
const GOAL_REPLAY: f64 = 6.0;
/// The ball explodes this long before the end of the goal replay.
const REPLAY_TAIL: f64 = 1.5;
const FINAL_SCREEN: f64 = 3.0;
const PODIUM: f64 = 6.0;
const RESPAWN: f64 = 3.0;
const REPLAY_FPS: f64 = 30.0;
/// Speeds are in km/h, as in captures of the game.
const SUPERSONIC: f64 = 79.2;
/// Overtime ends by itself if the scenario has no goal for it.
const LONGEST_OVERTIME: f64 = 30.0;

const NAMES: [[&str; 4]; 2] = [
    ["Croissant", "Brioche", "Baguette", "Madeleine"],
    ["Pretzel", "Strudel", "Bagel", "Focaccia"],
];
const TEAMS: [(&str, &str); 2] = [("Blue", "1873FF"), ("Orange", "C26418")];

#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Message(Message),
    /// The connection must drop for this long.
    Disconnect(Duration),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Waiting,
    Countdown,
    Playing,
    Celebration,
    GoalReplay { exploded: bool },
    FinalScreen,
    Podium,
    Over,
}

struct Car {
    name: String,
    id: String,
    shortcut: i64,
    team: usize,
    stats: Stats,
    speed: f64,
    target_speed: f64,
    boost: f64,
    boosting: bool,
    in_air: bool,
    demolished: Option<(f64, PlayerRef)>,
    /// Time until the next change of behaviour.
    decision: f64,
}

#[derive(Default)]
struct Stats {
    score: i64,
    goals: i64,
    shots: i64,
    assists: i64,
    saves: i64,
    touches: i64,
    demos: i64,
}

pub struct World {
    scenario: Scenario,
    /// Differs from one match to the next.
    round: u64,
    random: Random,
    guid: Option<String>,
    phase: Phase,
    /// Time spent in the current phase.
    phase_time: f64,
    /// Time spent playing since the first kick-off.
    played: f64,
    /// Time since the beginning, for replay files.
    elapsed: f64,
    round_started: f64,
    next_step: usize,
    paused: Option<Pause>,
    game_speed: f64,
    overtime: bool,
    last_clock: i64,
    scores: [i64; 2],
    winner: Option<usize>,
    cars: Vec<Car>,
    ball_speed: f64,
    ball_team: Option<usize>,
    last_touch: LastTouch,
    next_hit: f64,
    last_goal: Option<GoalScored>,
    target: Option<i64>,
    output: Vec<Output>,
}

#[derive(Clone, Copy, PartialEq)]
enum Pause {
    /// Until a command resumes the match.
    Asked,
    /// For this many more seconds.
    Scripted(f64),
}

impl World {
    /// `round` counts the matches played before this one.
    pub fn new(scenario: &Scenario, round: u64) -> Self {
        let mut scenario = scenario.clone();
        scenario.steps.sort_by(|a, b| a.at.total_cmp(&b.at));

        let mut random = Random(scenario.seed.wrapping_add(round));
        let guid = scenario
            .online
            .then(|| format!("{:016X}{:016X}", random.next(), random.next()));
        let cars = (0..2)
            .flat_map(|team| (0..usize::from(scenario.team_size)).map(move |n| (team, n)))
            .map(|(team, n)| Car {
                name: NAMES[team][n].into(),
                id: format!("Steam|{}|0", 1000 + team * 10 + n),
                // Shortcuts follow the spectator keys: 1 to 4, then 5 to 8.
                shortcut: (team * 4 + n + 1) as i64,
                team,
                stats: Stats::default(),
                speed: 0.0,
                target_speed: 0.0,
                boost: 33.0,
                boosting: false,
                in_air: false,
                demolished: None,
                decision: 0.0,
            })
            .collect();

        let mut world = Self {
            target: (scenario.view == View::Player).then_some(1),
            last_clock: i64::from(scenario.match_seconds),
            scenario,
            round,
            random,
            guid,
            phase: Phase::Waiting,
            phase_time: 0.0,
            played: 0.0,
            elapsed: 0.0,
            round_started: 0.0,
            next_step: 0,
            paused: None,
            game_speed: 1.0,
            overtime: false,
            scores: [0; 2],
            winner: None,
            cars,
            ball_speed: 0.0,
            ball_team: None,
            last_touch: LastTouch::default(),
            next_hit: 0.5,
            last_goal: None,
            output: Vec::new(),
        };
        world.open();
        world
    }

    fn open(&mut self) {
        let match_only = self.match_only();
        self.send(Message::MatchCreated(match_only));
        if self.scenario.view == View::Replay {
            let replay = ReplayCreated {
                match_guid: self.guid.clone(),
                file_name: format!("Simulated match {}", self.round + 1),
                date: "2026-01-01 20-00-00".into(),
            };
            self.send(Message::ReplayCreated(replay));
        }
        for index in 0..self.cars.len() {
            let presence = self.presence(index);
            self.send(Message::PlayerJoined(presence));
        }
    }

    pub fn is_over(&self) -> bool {
        self.phase == Phase::Over
    }

    /// Takes what the game has to say since the last call.
    pub fn take_output(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.output)
    }

    /// Advances by some seconds.
    pub fn advance(&mut self, seconds: f64) {
        let mut left = seconds * self.game_speed;
        while left > 0.0 && !self.is_over() {
            let step = left.min(MAX_STEP);
            left -= step;
            self.tick(step);
        }
    }

    /// Does what the game would do with a command. Those that do not apply to
    /// the current view are ignored, without a word, like in the game.
    pub fn command(&mut self, command: &Command) {
        let in_replay = self.scenario.view == View::Replay;
        match command {
            _ if command.validate().is_err() => {}
            Command::SetMatchPaused { paused: true } if self.paused.is_none() => {
                self.pause(Pause::Asked);
            }
            Command::SetMatchPaused { paused: false } if self.paused.is_some() => self.resume(),
            Command::ChangePOV {
                focus: Some(focus), ..
            } if self.scenario.view != View::Player => {
                self.target = match focus {
                    Focus::Ball => None,
                    Focus::Player(shortcut) => self
                        .cars
                        .iter()
                        .map(|car| car.shortcut)
                        .find(|known| *known == i64::from(*shortcut))
                        .or(self.target),
                };
            }
            Command::SetGameSpeed { speed } if in_replay => self.game_speed = *speed,
            Command::SeekReplay {
                frame,
                time_seconds,
            } if in_replay => {
                let target = frame
                    .map(|frame| f64::from(frame) / REPLAY_FPS)
                    .or(*time_seconds)
                    .unwrap_or_default();
                self.seek(target);
            }
            Command::LoadReplay { .. } => {
                self.close();
                let mut scenario = self.scenario.clone();
                scenario.view = View::Replay;
                scenario.online = false;
                let mut output = self.take_output();
                *self = Self::new(&scenario, self.round + 1);
                output.append(&mut self.output);
                self.output = output;
            }
            _ => {}
        }
    }

    /// The match always unfolds the same way, so going to a moment means playing
    /// it again up to there.
    fn seek(&mut self, target: f64) {
        let mut world = Self::new(&self.scenario, self.round);
        while world.elapsed < target && !matches!(world.phase, Phase::FinalScreen | Phase::Over) {
            world.tick(MAX_STEP);
        }
        world.output = self.take_output();
        world.target = self.target;
        world.game_speed = self.game_speed;
        world.paused = self.paused;
        *self = world;
    }

    fn tick(&mut self, step: f64) {
        match &mut self.paused {
            Some(Pause::Asked) => return,
            Some(Pause::Scripted(left)) => {
                *left -= step;
                if *left <= 0.0 {
                    self.resume();
                }
                return;
            }
            None => {}
        }

        self.phase_time += step;
        self.elapsed += step;
        match self.phase {
            Phase::Waiting => {
                if self.phase_time >= WAITING {
                    let initialized = self.match_only();
                    self.send(Message::MatchInitialized(initialized));
                    self.count_down();
                }
            }
            Phase::Countdown => {
                if self.phase_time >= COUNTDOWN {
                    self.enter(Phase::Playing);
                    self.round_started = self.played;
                    let started = self.match_only();
                    self.send(Message::RoundStarted(started));
                }
            }
            Phase::Playing => self.play(step),
            Phase::Celebration => {
                self.move_cars(step);
                if self.phase_time >= CELEBRATION {
                    // A replay file goes straight to the next kick-off.
                    if self.scenario.skip_goal_replays || self.scenario.view == View::Replay {
                        self.after_goal();
                    } else {
                        self.enter(Phase::GoalReplay { exploded: false });
                        let start = self.match_only();
                        self.send(Message::GoalReplayStart(start));
                    }
                }
            }
            Phase::GoalReplay { exploded } => {
                self.move_cars(step);
                if !exploded && self.phase_time >= GOAL_REPLAY - REPLAY_TAIL {
                    self.phase = Phase::GoalReplay { exploded: true };
                    let ending = self.match_only();
                    self.send(Message::GoalReplayWillEnd(ending));
                    self.echo_goal();
                }
                if self.phase_time >= GOAL_REPLAY {
                    let end = self.match_only();
                    self.send(Message::GoalReplayEnd(end));
                    self.after_goal();
                }
            }
            Phase::FinalScreen => {
                if self.phase_time >= FINAL_SCREEN {
                    self.enter(Phase::Podium);
                    let podium = self.match_only();
                    self.send(Message::PodiumStart(podium));
                }
            }
            Phase::Podium => {
                if self.phase_time >= PODIUM {
                    self.close();
                }
            }
            Phase::Over => {}
        }
    }

    fn play(&mut self, step: f64) {
        self.played += step;
        self.move_cars(step);
        self.hit_ball(step);

        while let Some(next) = self.scenario.steps.get(self.next_step)
            && next.at <= self.played
            && self.phase == Phase::Playing
            && self.paused.is_none()
        {
            let action = next.action;
            self.next_step += 1;
            self.act(action);
        }
        if self.phase == Phase::Playing {
            self.run_clock();
        }
    }

    fn run_clock(&mut self) {
        let length = f64::from(self.scenario.match_seconds);
        let clock = if self.overtime {
            (self.played - length).floor()
        } else {
            (length - self.played).ceil().max(0.0)
        } as i64;
        if clock != self.last_clock {
            self.last_clock = clock;
            let update = ClockUpdatedSeconds {
                match_guid: self.guid.clone(),
                time_seconds: clock,
                overtime: self.overtime,
            };
            self.send(Message::ClockUpdatedSeconds(update));
        }

        if !self.overtime && self.played >= length {
            if self.scores[0] == self.scores[1] {
                self.overtime = true;
                self.count_down();
            } else {
                self.finish(Some(usize::from(self.scores[1] > self.scores[0])));
            }
        } else if self.overtime && self.played >= length + LONGEST_OVERTIME {
            let team = self.random.below(2);
            self.act(Action::Goal { team: team as u8 });
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Goal { team } => self.score(usize::from(team)),
            Action::Save { team } => {
                if let Some(keeper) = self.pick(usize::from(team)) {
                    self.cars[keeper].stats.saves += 1;
                    self.cars[keeper].stats.score += 50;
                    self.stat("Save", keeper, None);
                }
            }
            Action::Demolition { team } => {
                let team = usize::from(team);
                if let (Some(attacker), Some(victim)) = (self.pick(team), self.pick(1 - team)) {
                    let by = self.reference(attacker);
                    self.cars[attacker].stats.demos += 1;
                    self.cars[victim].demolished = Some((RESPAWN, by));
                    self.stat("Demolish", attacker, Some(victim));
                }
            }
            Action::Crossbar { team } => {
                if let Some(shooter) = self.pick(usize::from(team)) {
                    self.touch(shooter);
                    let hit = CrossbarHit {
                        match_guid: self.guid.clone(),
                        ball_location: goal_mouth(1 - self.cars[shooter].team),
                        ball_speed: self.ball_speed,
                        impact_force: self.random.between(10.0, 60.0),
                        ball_last_touch: self.last_touch.clone(),
                    };
                    self.send(Message::CrossbarHit(hit));
                }
            }
            Action::Pause { seconds } => self.pause(Pause::Scripted(seconds)),
            Action::Leave { team } => {
                let team = usize::from(team);
                if let Some(index) = self.cars.iter().rposition(|car| car.team == team) {
                    let presence = self.presence(index);
                    if Some(self.cars[index].shortcut) == self.target
                        && self.scenario.view != View::Player
                    {
                        self.target = None;
                    }
                    self.cars.remove(index);
                    self.send(Message::PlayerLeft(presence));
                }
            }
            Action::Disconnect { seconds } => {
                let duration = Duration::from_secs_f64(seconds);
                self.output.push(Output::Disconnect(duration));
            }
            Action::Cancel => self.finish(None),
        }
    }

    fn score(&mut self, team: usize) {
        let Some(scorer) = self.pick(team) else {
            return;
        };
        let assister = self
            .cars
            .iter()
            .position(|car| car.team == team && car.shortcut != self.cars[scorer].shortcut)
            .filter(|_| self.random.below(3) > 0);

        self.touch(scorer);
        self.scores[team] += 1;
        let stats = &mut self.cars[scorer].stats;
        stats.goals += 1;
        stats.shots += 1;
        stats.score += 110;
        self.stat("Shot", scorer, None);
        self.stat("Goal", scorer, None);
        if let Some(assister) = assister {
            self.cars[assister].stats.assists += 1;
            self.cars[assister].stats.score += 50;
            self.stat("Assist", assister, None);
        }

        let goal = GoalScored {
            match_guid: self.guid.clone(),
            goal_speed: self.ball_speed,
            goal_time: (self.played - self.round_started).round(),
            impact_location: goal_mouth(1 - team),
            scorer: self.reference(scorer),
            assister: assister.map(|assister| self.reference(assister)),
            ball_last_touch: self.last_touch.clone(),
        };
        self.last_goal = Some(goal.clone());
        self.send(Message::GoalScored(goal));
        self.ball_speed = 0.0;
        self.enter(Phase::Celebration);
    }

    /// At the end of its replay, the game sends the goal again without a scorer.
    fn echo_goal(&mut self) {
        if let Some(goal) = self.last_goal.take() {
            let echo = GoalScored {
                goal_speed: 0.0,
                goal_time: 0.0,
                scorer: PlayerRef::default(),
                assister: None,
                ..goal
            };
            self.send(Message::GoalScored(echo));
        }
    }

    fn after_goal(&mut self) {
        if self.overtime {
            self.finish(Some(usize::from(self.scores[1] > self.scores[0])));
        } else {
            self.count_down();
        }
    }

    fn count_down(&mut self) {
        self.enter(Phase::Countdown);
        self.ball_speed = 0.0;
        self.ball_team = None;
        for car in &mut self.cars {
            car.speed = 0.0;
            car.target_speed = 0.0;
            car.boost = 33.0;
            car.boosting = false;
            car.in_air = false;
            car.demolished = None;
            car.decision = 0.0;
        }
        let countdown = self.match_only();
        self.send(Message::CountdownBegin(countdown));
    }

    fn finish(&mut self, winner: Option<usize>) {
        self.winner = winner;
        self.enter(Phase::FinalScreen);
        let ended = MatchEnded {
            match_guid: self.guid.clone(),
            winner_team_num: winner.map_or(-1, |team| team as i64),
        };
        self.send(Message::MatchEnded(ended));
    }

    fn close(&mut self) {
        self.enter(Phase::Over);
        let destroyed = self.match_only();
        self.send(Message::MatchDestroyed(destroyed));
    }

    fn pause(&mut self, pause: Pause) {
        self.paused = Some(pause);
        let paused = self.match_only();
        self.send(Message::MatchPaused(paused));
    }

    fn resume(&mut self) {
        self.paused = None;
        let resumed = self.match_only();
        self.send(Message::MatchUnpaused(resumed));
    }

    fn move_cars(&mut self, step: f64) {
        let mut pickups = Vec::new();
        for (index, car) in self.cars.iter_mut().enumerate() {
            if let Some((left, _)) = &mut car.demolished {
                *left -= step;
                if *left > 0.0 {
                    car.speed = 0.0;
                    continue;
                }
                car.demolished = None;
                car.boost = 33.0;
            }

            car.decision -= step;
            if car.decision <= 0.0 {
                car.decision = self.random.between(0.4, 2.5);
                car.boosting = car.boost > 0.0 && self.random.below(2) == 0;
                car.in_air = self.random.below(4) == 0;
                car.target_speed = if car.boosting {
                    self.random.between(60.0, 82.8)
                } else {
                    self.random.between(10.0, 60.0)
                };
                if car.boost < 90.0 && self.random.below(3) == 0 {
                    let full = self.random.below(3) == 0;
                    let amount = if full { 100.0 } else { 12.0 };
                    car.boost = f64::min(car.boost + amount, 100.0);
                    pickups.push((index, amount, full));
                }
            }
            if car.boosting {
                // A full tank lasts three seconds.
                car.boost = f64::max(car.boost - step * 100.0 / 3.0, 0.0);
                car.boosting = car.boost > 0.0;
            }
            car.speed += (car.target_speed - car.speed) * (step * 2.0).min(1.0);
        }

        if self.phase == Phase::Playing && self.scenario.view != View::Player {
            for (index, amount, full) in pickups {
                let pickup = BoostPickup {
                    match_guid: self.guid.clone(),
                    player: self.reference(index),
                    location: self.random.location(),
                    boost_amount: amount,
                    boost_type: if full {
                        "BoostType_Pill"
                    } else {
                        "BoostType_Pad"
                    }
                    .into(),
                    replay: self.scenario.view == View::Replay,
                };
                self.send(Message::BoostPickup(pickup));
            }
        }
    }

    fn hit_ball(&mut self, step: f64) {
        self.ball_speed *= 1.0 - 0.1 * step;
        self.next_hit -= step;
        if self.next_hit <= 0.0 {
            self.next_hit = self.random.between(0.6, 3.0);
            let team = self.random.below(2);
            if let Some(player) = self.pick(team) {
                self.touch(player);
            }
        }
    }

    fn touch(&mut self, index: usize) {
        let before = self.ball_speed;
        self.ball_speed = self.random.between(25.0, 120.0);
        self.ball_team = Some(self.cars[index].team);
        self.cars[index].stats.touches += 1;
        self.last_touch = LastTouch {
            player: self.reference(index),
            speed: self.ball_speed,
        };
        let hit = BallHit {
            match_guid: self.guid.clone(),
            players: vec![self.reference(index)],
            ball: HitBall {
                pre_hit_speed: before,
                post_hit_speed: self.ball_speed,
                location: self.random.location(),
            },
        };
        self.send(Message::BallHit(hit));
    }

    /// Someone on this team who has a car, or anyone if none has.
    fn pick(&mut self, team: usize) -> Option<usize> {
        let of_team = |ready: bool| {
            self.cars
                .iter()
                .enumerate()
                .filter(|(_, car)| car.team == team && (!ready || car.demolished.is_none()))
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        };
        let mut choices = of_team(true);
        if choices.is_empty() {
            choices = of_team(false);
        }
        (!choices.is_empty()).then(|| choices[self.random.below(choices.len())])
    }

    fn stat(&mut self, name: &str, player: usize, other: Option<usize>) {
        let label = match name {
            "Shot" => "Shot on Goal",
            "Demolish" => "Demolition",
            other => other,
        };
        let stat = StatfeedEvent {
            match_guid: self.guid.clone(),
            event_name: name.into(),
            label: label.into(),
            main_target: self.reference(player),
            secondary_target: other.map(|other| self.reference(other)),
        };
        self.send(Message::StatfeedEvent(stat));
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.phase_time = 0.0;
    }

    fn send(&mut self, message: Message) {
        self.output.push(Output::Message(message));
    }

    fn match_only(&self) -> MatchOnly {
        MatchOnly {
            match_guid: self.guid.clone(),
        }
    }

    fn reference(&self, index: usize) -> PlayerRef {
        let car = &self.cars[index];
        PlayerRef {
            name: car.name.clone(),
            shortcut: car.shortcut,
            team_num: car.team as i64,
        }
    }

    fn presence(&self, index: usize) -> PlayerPresence {
        PlayerPresence {
            match_guid: self.guid.clone(),
            player_name: self.cars[index].name.clone(),
            primary_id: self.cars[index].id.clone(),
        }
    }

    /// The periodic state, which the game only sends during a match.
    pub fn state(&self) -> Option<Message> {
        if self.is_over() {
            return None;
        }
        let in_replay_file = self.scenario.view == View::Replay;
        let target = self
            .cars
            .iter()
            .position(|car| Some(car.shortcut) == self.target)
            .map(|index| self.reference(index));
        let game = Game {
            teams: (0..2)
                .map(|team| Team {
                    name: TEAMS[team].0.into(),
                    team_num: team as i64,
                    score: self.scores[team],
                    color_primary: TEAMS[team].1.into(),
                    color_secondary: "E5E5E5".into(),
                })
                .collect(),
            playlist_id: Some(if self.scenario.online { 11 } else { 0 }),
            time_seconds: self.last_clock,
            overtime: self.overtime,
            ball: Ball {
                speed: self.ball_speed,
                team_num: self.ball_team.map_or(NO_TEAM, |team| team as i64),
            },
            replay: in_replay_file || matches!(self.phase, Phase::GoalReplay { .. }),
            has_winner: self.winner.is_some(),
            winner: self
                .winner
                .map(|team| TEAMS[team].0.into())
                .unwrap_or_default(),
            arena: self.scenario.arena.clone(),
            has_target: target.is_some(),
            target,
            frame: in_replay_file.then_some((self.elapsed * REPLAY_FPS) as i64),
            elapsed: in_replay_file.then_some(self.elapsed),
        };
        let players = self
            .cars
            .iter()
            .map(|car| car.describe(self.scenario.view != View::Player || car.shortcut == 1))
            .collect();
        Some(Message::UpdateState(Box::new(UpdateState {
            match_guid: self.guid.clone(),
            players,
            game,
        })))
    }
}

impl Car {
    fn describe(&self, shown: bool) -> Player {
        let player = Player {
            name: self.name.clone(),
            primary_id: self.id.clone(),
            shortcut: self.shortcut,
            team_num: self.team as i64,
            score: self.stats.score,
            goals: self.stats.goals,
            shots: self.stats.shots,
            assists: self.stats.assists,
            saves: self.stats.saves,
            touches: self.stats.touches,
            car_touches: 0,
            demos: self.stats.demos,
            ..Player::default()
        };
        if !shown {
            return player;
        }

        // The game leaves out the car fields that are zero or false.
        let flag = |value: bool| value.then_some(true);
        Player {
            has_car: Some(true),
            speed: Some(self.speed).filter(|speed| *speed > 0.0),
            boost: Some(self.boost as i64).filter(|boost| *boost > 0),
            boosting: flag(self.boosting),
            on_ground: flag(!self.in_air),
            supersonic: flag(self.speed >= SUPERSONIC),
            demolished: flag(self.demolished.is_some()),
            attacker: self.demolished.as_ref().map(|(_, by)| by.clone()),
            ..player
        }
    }
}

/// Centre of the goal defended by a team.
fn goal_mouth(team: usize) -> Vector {
    Vector {
        x: 0.0,
        y: if team == 0 { -5120.0 } else { 5120.0 },
        z: 320.0,
    }
}

/// SplitMix64: tiny, and gives the same match on every platform.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Somewhere on the pitch, in the game's units.
    fn location(&mut self) -> Vector {
        Vector {
            x: self.between(-4000.0, 4000.0),
            y: self.between(-5000.0, 5000.0),
            z: self.between(93.0, 1500.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(scenario: &Scenario) -> Vec<Output> {
        let mut world = World::new(scenario, 0);
        let mut output = Vec::new();
        for _ in 0..10_000 {
            output.append(&mut world.take_output());
            if world.is_over() {
                return output;
            }
            world.advance(0.1);
        }
        panic!("the match never ends");
    }

    #[test]
    fn every_built_in_scenario_ends_and_repeats_itself() {
        for name in crate::scenario::BUILT_IN {
            let scenario = Scenario::built_in(name).unwrap();
            let output = play(&scenario);
            assert!(matches!(
                output.last(),
                Some(Output::Message(Message::MatchDestroyed(_)))
            ));
            assert_eq!(output, play(&scenario), "{name}");
        }
    }

    #[test]
    fn moves_through_a_replay() {
        let mut world = World::new(&Scenario::built_in("replay").unwrap(), 0);
        let seconds = |world: &World| match world.state() {
            Some(Message::UpdateState(state)) => state.game.elapsed.unwrap(),
            _ => panic!("no state"),
        };
        for target in [100.0, 20.0] {
            world.command(&Command::SeekReplay {
                frame: None,
                time_seconds: Some(target),
            });
            assert!((seconds(&world) - target).abs() < 0.1);
        }
        world.command(&Command::SetGameSpeed { speed: 0.5 });
        world.advance(10.0);
        assert!((seconds(&world) - 25.0).abs() < 0.1);
    }

    #[test]
    fn ignores_the_camera_while_playing() {
        let mut world = World::new(&Scenario::default(), 0);
        world.command(&Command::ChangePOV {
            focus: Some(Focus::Player(5)),
            perspective: None,
        });
        assert_eq!(world.target, Some(1));
    }
}
