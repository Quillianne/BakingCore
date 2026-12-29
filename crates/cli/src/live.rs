use std::{
    fs::File,
    io::{BufWriter, Write, stdout},
    path::PathBuf,
    pin::pin,
    time::Duration,
};

use anyhow::{Context, bail};
use bakingcore::{
    Core, SubscribeOptions, Update,
    model::{Connection, EventKind, GameEvent, GameState, PlayerRef, SourceId},
};
use bakingcore_protocol::{
    Command,
    command::{self, Focus},
    recording::RecordingWriter,
};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::json;
use tokio::time::{Instant, timeout};

use crate::Address;

#[derive(Args)]
pub struct Watch {
    #[command(flatten)]
    address: Address,
    /// Print states and events as JSON, one per line
    #[arg(long)]
    json: bool,
    /// With `--json`, the most states to print per second
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=120))]
    rate: u32,
}

pub async fn watch(arguments: Watch) -> anyhow::Result<()> {
    let core = Core::new();
    let mut updates = core.subscribe(SubscribeOptions {
        state_interval: Duration::from_secs(1) / arguments.rate,
        ..SubscribeOptions::default()
    });
    core.follow(SourceId::local(), arguments.address.into())?;
    if !arguments.json {
        println!("Waiting for the game. Press Ctrl+C to stop.");
    }

    let mut output = stdout();
    // Created once, so that a signal that comes during other work is not lost.
    let mut stop = pin!(tokio::signal::ctrl_c());
    loop {
        let update = tokio::select! {
            update = updates.next() => update,
            stopped = &mut stop => return Ok(stopped?),
        };
        let line = match update {
            None => return Ok(()),
            Some(update) if arguments.json => match update {
                Update::State { source, state } => {
                    Some(json!({ "source": source, "state": *state }).to_string())
                }
                Update::Event { source, event } => {
                    Some(json!({ "source": source, "event": *event }).to_string())
                }
                Update::Lost(count) => Some(json!({ "lost": count }).to_string()),
                Update::Raw { .. } => None,
            },
            Some(Update::Event { source, event }) => {
                let state = core.state(&source).unwrap_or_default();
                describe(&event, &state)
            }
            Some(Update::Lost(count)) => Some(format!("({count} events were lost)")),
            Some(_) => None,
        };
        // The reader may be gone, as with `baking watch | head`.
        if let Some(line) = line
            && writeln!(output, "{line}").is_err()
        {
            return Ok(());
        }
    }
}

pub fn describe(event: &GameEvent, state: &GameState) -> Option<String> {
    let name = |player: &Option<PlayerRef>| {
        player
            .as_ref()
            .map_or_else(|| "nobody".into(), |player| player.name.clone())
    };
    let score = || {
        let scores: Vec<_> = state
            .current
            .iter()
            .flat_map(|current| &current.teams)
            .map(|team| format!("{} {}", team.name, team.score))
            .collect();
        scores.join(" - ")
    };
    let team = |number: u8| {
        state
            .current
            .iter()
            .flat_map(|current| &current.teams)
            .find(|team| team.number == number)
            .map_or_else(|| format!("team {number}"), |team| team.name.clone())
    };

    let text = match &event.kind {
        EventKind::Connected => "Connected to the game".into(),
        EventKind::Disconnected => "The game is gone".into(),
        EventKind::MatchStarted => "Match started".into(),
        EventKind::MatchLeft { .. } => "Match left".into(),
        EventKind::CountdownStarted => "Countdown".into(),
        EventKind::RoundStarted => "Go!".into(),
        EventKind::Paused => "Paused".into(),
        EventKind::Resumed => "Resumed".into(),
        EventKind::MatchEnded {
            winner: Some(number),
        } => {
            format!("Match ended, {} wins ({})", team(*number), score())
        }
        EventKind::MatchEnded { winner: None } => "Match cancelled".into(),
        EventKind::PodiumStarted => "Podium".into(),
        EventKind::GoalScored(goal) => {
            let assist = match &goal.assister {
                Some(assister) => format!(", assisted by {}", assister.name),
                None => String::new(),
            };
            format!(
                "GOAL by {} at {:.0} km/h{assist}",
                name(&goal.scorer),
                goal.speed
            )
        }
        EventKind::GoalReplayStarted => "Goal replay".into(),
        EventKind::GoalReplayEnded => "End of the goal replay".into(),
        EventKind::CrossbarHit { last_touch, .. } => {
            format!("Crossbar hit by {}", name(last_touch))
        }
        EventKind::StatEarned {
            label,
            player,
            other,
            ..
        } => match other {
            Some(other) => format!("{label}: {} on {}", name(player), other.name),
            None => format!("{label}: {}", name(player)),
        },
        EventKind::PlayerJoined { name, .. } => format!("{name} joined"),
        EventKind::PlayerLeft { name, .. } => format!("{name} left"),
        EventKind::ReplayLoaded(replay) if replay.file_name.is_empty() => "Replay loaded".into(),
        EventKind::ReplayLoaded(replay) => format!("Replay loaded: {}", replay.file_name),
        // Too frequent to be useful here.
        EventKind::ClockChanged(_)
        | EventKind::BallHit { .. }
        | EventKind::BoostPickedUp { .. }
        | EventKind::GoalReplayed(_)
        | EventKind::GoalReplayEnding => return None,
    };
    let clock = state.current.as_ref().map_or_else(
        || "      ".into(),
        |current| {
            let sign = if current.clock.overtime { '+' } else { ' ' };
            let seconds = current.clock.seconds.max(0);
            format!("{sign}{:>2}:{:02}", seconds / 60, seconds % 60)
        },
    );
    Some(format!("{clock}  {text}"))
}

#[derive(Args)]
pub struct Record {
    /// File to create
    file: PathBuf,
    #[command(flatten)]
    address: Address,
    /// Keep the real names and identifiers of the players
    #[arg(long)]
    keep_names: bool,
}

pub async fn record(arguments: Record) -> anyhow::Result<()> {
    // An existing recording may be the only one of its match.
    let file = File::create_new(&arguments.file)
        .with_context(|| format!("cannot create {}", arguments.file.display()))?;
    let mut recording = RecordingWriter::new(BufWriter::new(file), arguments.keep_names)?;

    let core = Core::new();
    let mut updates = core.subscribe(SubscribeOptions {
        raw: true,
        ..SubscribeOptions::default()
    });
    core.follow(SourceId::local(), arguments.address.into())?;
    println!("Waiting for a match. Press Ctrl+C to stop and save.");

    let mut start = None;
    let mut count = 0_u64;
    let mut saves = tokio::time::interval(Duration::from_secs(1));
    // Created once, so that a signal that comes during other work is not lost.
    let mut stop = pin!(tokio::signal::ctrl_c());
    loop {
        let update = tokio::select! {
            update = updates.next() => update,
            _ = saves.tick() => {
                recording.flush()?;
                continue;
            }
            stopped = &mut stop => {
                stopped?;
                break;
            }
        };
        match update {
            Some(Update::Raw { message, .. }) => {
                let start = *start.get_or_insert_with(|| {
                    println!("Recording.");
                    Instant::now()
                });
                recording.write(start.elapsed(), &message)?;
                count += 1;
            }
            Some(Update::Lost(lost)) => println!("The disk is too slow, {lost} messages lost."),
            Some(_) => {}
            None => break,
        }
    }
    recording.finish()?;
    println!("{count} messages saved in {}.", arguments.file.display());
    Ok(())
}

#[derive(Args)]
pub struct Send {
    #[command(flatten)]
    address: Address,
    #[command(subcommand)]
    order: Order,
}

#[derive(Subcommand)]
pub enum Order {
    /// Pause the match or the replay
    Pause,
    Resume,
    /// Show or hide the game's interface
    Hud {
        state: HudState,
    },
    /// Move the camera, while spectating or in a replay
    Camera {
        /// `ball`, or the number of a player
        focus: Option<String>,
        #[arg(long, value_enum)]
        view: Option<CameraView>,
    },
    /// Open a replay by its file name
    Load {
        file_name: String,
    },
    /// Go to a time in the replay, in seconds
    Seek {
        seconds: f64,
    },
    /// Change the speed of the replay, 1 being the normal speed
    Speed {
        speed: f64,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum HudState {
    Show,
    Hide,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum CameraView {
    Fly,
    SoftAttach,
    HardAttach,
    PlayerView,
    AutoCam,
    Director,
}

impl TryFrom<Order> for Command {
    type Error = anyhow::Error;

    fn try_from(order: Order) -> anyhow::Result<Self> {
        Ok(match order {
            Order::Pause => Self::SetMatchPaused { paused: true },
            Order::Resume => Self::SetMatchPaused { paused: false },
            Order::Hud { state } => Self::SetHUDVisibility {
                visible: matches!(state, HudState::Show),
            },
            Order::Camera { focus, view } => Self::ChangePOV {
                focus: focus.map(Focus::try_from).transpose()?,
                perspective: view.map(|view| match view {
                    CameraView::Fly => command::CameraView::Fly,
                    CameraView::SoftAttach => command::CameraView::SoftAttach,
                    CameraView::HardAttach => command::CameraView::HardAttach,
                    CameraView::PlayerView => command::CameraView::PlayerView,
                    CameraView::AutoCam => command::CameraView::AutoCam,
                    CameraView::Director => command::CameraView::Director,
                }),
            },
            Order::Load { file_name } => Self::LoadReplay {
                file_name: Some(file_name),
                path: None,
            },
            Order::Seek { seconds } => Self::SeekReplay {
                frame: None,
                time_seconds: Some(seconds),
            },
            Order::Speed { speed } => Self::SetGameSpeed { speed },
        })
    }
}

pub async fn send(arguments: Send) -> anyhow::Result<()> {
    let command = Command::try_from(arguments.order)?;
    command.validate()?;

    let core = Core::new();
    let source = SourceId::local();
    let mut updates = core.subscribe(SubscribeOptions::default());
    core.follow(source.clone(), arguments.address.into())?;
    let connected = async {
        while let Some(update) = updates.next().await {
            if matches!(update, Update::State { state, .. } if state.connection == Connection::Connected)
            {
                return;
            }
        }
    };
    if timeout(Duration::from_secs(8), connected).await.is_err() {
        bail!("the game does not answer: is it running, with its Stats API on?");
    }
    core.send(&source, "baking", command).await?;
    println!("Sent. The game does not say whether it obeyed.");
    Ok(())
}
