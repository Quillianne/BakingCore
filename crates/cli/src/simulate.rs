use std::{
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
};

use anyhow::Context;
use bakingcore_protocol::{
    DEFAULT_TCP_PORT, DEFAULT_WEBSOCKET_PORT, DataEncoding, recording::read_recording,
};
use bakingcore_simulator::{BUILT_IN, Options, Program, Scenario, Simulator};
use clap::{Args, ValueEnum};

#[derive(Args)]
pub struct Arguments {
    /// A built-in scenario (player, spectator, overtime, disconnect, offline,
    /// cancelled, replay) or a JSON file
    #[arg(default_value = "player")]
    scenario: String,
    /// Play a recorded match instead of a scenario
    #[arg(long, value_name = "FILE", conflicts_with = "scenario")]
    recording: Option<PathBuf>,
    /// States per second
    #[arg(long, default_value_t = 30)]
    rate: u32,
    /// How fast time passes
    #[arg(long, default_value_t = 1.0)]
    speed: f64,
    /// Give another match with the same scenario
    #[arg(long)]
    seed: Option<u64>,
    /// Stop after one match
    #[arg(long)]
    once: bool,
    /// Begin when someone connects
    #[arg(long)]
    wait: bool,
    #[arg(long, default_value_t = DEFAULT_WEBSOCKET_PORT)]
    websocket_port: u16,
    #[arg(long, default_value_t = DEFAULT_TCP_PORT)]
    tcp_port: u16,
    /// How `Data` is written: as text like the game, or as documented
    #[arg(long, value_enum, default_value_t = Data::Text)]
    data: Data,
}

#[derive(Clone, Copy, ValueEnum)]
enum Data {
    Text,
    Object,
}

pub async fn run(arguments: Arguments) -> anyhow::Result<()> {
    let program = match &arguments.recording {
        Some(path) => {
            let file = File::open(path).with_context(|| path.display().to_string())?;
            let messages =
                read_recording(BufReader::new(file)).with_context(|| path.display().to_string())?;
            Program::Recording(messages)
        }
        None => {
            let mut scenario = scenario(&arguments.scenario)?;
            scenario.seed = arguments.seed.unwrap_or(scenario.seed);
            Program::Scenario(scenario)
        }
    };
    let options = Options {
        tcp_port: arguments.tcp_port,
        websocket_port: arguments.websocket_port,
        packet_rate: arguments.rate,
        speed: arguments.speed,
        encoding: match arguments.data {
            Data::Text => DataEncoding::Text,
            Data::Object => DataEncoding::Object,
        },
        repeat: !arguments.once,
        wait_for_client: arguments.wait,
    };

    let simulator = Simulator::start(program, options).await?;
    println!(
        "Simulating Rocket League on ws://127.0.0.1:{} and TCP port {}. Press Ctrl+C to stop.",
        simulator.websocket_port(),
        simulator.tcp_port()
    );
    tokio::select! {
        () = simulator.finished() => Ok(()),
        stopped = tokio::signal::ctrl_c() => Ok(stopped?),
    }
}

pub fn scenario(name: &str) -> anyhow::Result<Scenario> {
    if let Some(scenario) = Scenario::built_in(name) {
        return Ok(scenario);
    }
    let text = fs::read_to_string(Path::new(name)).with_context(|| {
        format!(
            "`{name}` is neither a readable file nor a built-in scenario ({})",
            BUILT_IN.join(", ")
        )
    })?;
    serde_json::from_str(&text).with_context(|| format!("`{name}` is not a valid scenario"))
}
