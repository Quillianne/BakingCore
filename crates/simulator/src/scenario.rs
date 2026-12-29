//! What happens in a simulated match.

use serde::{Deserialize, Serialize};

/// From where the simulated match is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    /// As the first blue player: the cars of the other team are hidden.
    #[default]
    Player,
    Spectator,
    /// A replay file, which can be moved through and slowed down.
    Replay,
}

/// Describes a match. Anything left out of a file takes its default value, so
/// `{}` is a complete scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Scenario {
    pub view: View,
    /// Online matches have an identifier, local ones do not.
    pub online: bool,
    pub team_size: u8,
    pub match_seconds: u32,
    pub arena: String,
    /// The same seed gives the same match.
    pub seed: u64,
    /// The player skips goal replays.
    pub skip_goal_replays: bool,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// Seconds played since the first kick-off. Countdowns, goal replays and
    /// pauses do not count.
    pub at: f64,
    #[serde(flatten)]
    pub action: Action,
}

/// Teams are `0` for blue and `1` for orange.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Action {
    Goal {
        team: u8,
    },
    Save {
        team: u8,
    },
    /// A player of this team demolishes an opponent.
    Demolition {
        team: u8,
    },
    Crossbar {
        team: u8,
    },
    Pause {
        seconds: f64,
    },
    /// The last player of this team leaves.
    Leave {
        team: u8,
    },
    /// The connection to the game drops, while the match goes on.
    Disconnect {
        seconds: f64,
    },
    /// The match stops with no winner.
    Cancel,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            view: View::Player,
            online: true,
            team_size: 2,
            match_seconds: 300,
            arena: "Stadium_P".into(),
            seed: 1,
            skip_goal_replays: false,
            steps: vec![
                step(12.0, Action::Crossbar { team: 1 }),
                step(20.0, Action::Goal { team: 0 }),
                step(48.0, Action::Demolition { team: 0 }),
                step(75.0, Action::Save { team: 1 }),
                step(90.0, Action::Goal { team: 1 }),
                step(150.0, Action::Demolition { team: 1 }),
                step(200.0, Action::Goal { team: 1 }),
                step(230.0, Action::Save { team: 0 }),
                step(260.0, Action::Goal { team: 0 }),
                step(285.0, Action::Goal { team: 0 }),
            ],
        }
    }
}

/// Names of the scenarios that come with the simulator.
pub const BUILT_IN: [&str; 7] = [
    "player",
    "spectator",
    "overtime",
    "disconnect",
    "offline",
    "cancelled",
    "replay",
];

impl Scenario {
    pub fn built_in(name: &str) -> Option<Self> {
        let default = Self::default();
        Some(match name {
            "player" => default,
            "spectator" => Self {
                view: View::Spectator,
                team_size: 3,
                ..default
            },
            // One goal each, then a goal after the clock has run out.
            "overtime" => Self {
                view: View::Spectator,
                match_seconds: 60,
                steps: vec![
                    step(15.0, Action::Goal { team: 0 }),
                    step(40.0, Action::Goal { team: 1 }),
                    step(75.0, Action::Goal { team: 1 }),
                ],
                ..default
            },
            "disconnect" => Self {
                match_seconds: 60,
                steps: vec![
                    step(10.0, Action::Goal { team: 0 }),
                    step(20.0, Action::Disconnect { seconds: 4.0 }),
                    step(40.0, Action::Goal { team: 0 }),
                ],
                ..default
            },
            "offline" => Self {
                online: false,
                team_size: 1,
                ..default
            },
            "cancelled" => Self {
                steps: vec![
                    step(10.0, Action::Leave { team: 1 }),
                    step(12.0, Action::Pause { seconds: 5.0 }),
                    step(20.0, Action::Cancel),
                ],
                ..default
            },
            "replay" => Self {
                view: View::Replay,
                online: false,
                ..default
            },
            _ => return None,
        })
    }

    /// Checks what the types alone do not.
    pub fn validate(&self) -> Result<(), InvalidScenario> {
        if !(1..=4).contains(&self.team_size) {
            return Err(InvalidScenario::TeamSize);
        }
        if self.match_seconds == 0 {
            return Err(InvalidScenario::Length);
        }
        for step in &self.steps {
            let duration = match step.action {
                Action::Pause { seconds } | Action::Disconnect { seconds } => seconds,
                _ => 0.0,
            };
            if ![step.at, duration].iter().all(|v| (0.0..1e6).contains(v)) {
                return Err(InvalidScenario::Time);
            }
            let team = match step.action {
                Action::Goal { team }
                | Action::Save { team }
                | Action::Demolition { team }
                | Action::Crossbar { team }
                | Action::Leave { team } => team,
                _ => 0,
            };
            if team > 1 {
                return Err(InvalidScenario::Team);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidScenario {
    #[error("a team has between 1 and 4 players")]
    TeamSize,
    #[error("a match lasts at least one second")]
    Length,
    #[error("a time cannot be negative")]
    Time,
    #[error("a team is 0 for blue or 1 for orange")]
    Team,
}

fn step(at: f64, action: Action) -> Step {
    Step { at, action }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_scenario_is_valid() {
        for name in BUILT_IN {
            Scenario::built_in(name).unwrap().validate().unwrap();
        }
        assert_eq!(Scenario::built_in("nothing"), None);
    }

    #[test]
    fn reads_a_scenario_file() {
        let text = r#"{ "view": "spectator", "teamSize": 1,
            "steps": [{ "at": 5, "do": "goal", "team": 1 }, { "at": 9, "do": "cancel" }] }"#;
        let scenario: Scenario = serde_json::from_str(text).unwrap();
        assert_eq!(scenario.view, View::Spectator);
        assert_eq!(scenario.match_seconds, 300);
        assert_eq!(
            scenario.steps,
            [
                step(5.0, Action::Goal { team: 1 }),
                step(9.0, Action::Cancel)
            ]
        );
        assert!(serde_json::from_str::<Scenario>(r#"{ "veiw": "player" }"#).is_err());
    }

    #[test]
    fn refuses_impossible_values() {
        let with = |action| Scenario {
            steps: vec![step(1.0, action)],
            ..Scenario::default()
        };
        assert!(with(Action::Goal { team: 2 }).validate().is_err());
        assert!(with(Action::Pause { seconds: -1.0 }).validate().is_err());
    }
}
