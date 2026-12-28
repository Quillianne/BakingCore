//! `baking`, the command line tool of BakingCore.

mod game;
mod live;
mod simulate;

use clap::{Args, Parser, Subcommand};
use tracing_subscriber::EnvFilter;

use bakingcore::GameAddress;
use bakingcore_protocol::{DEFAULT_TCP_PORT, DEFAULT_WEBSOCKET_PORT};

#[derive(Parser)]
#[command(version, about = "Follow, record and simulate Rocket League matches")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Play a match in place of Rocket League
    Simulate(simulate::Arguments),
    /// Show what happens in the game
    Watch(live::Watch),
    /// Save a match to a file, to play it again with `simulate --recording`
    Record(live::Record),
    /// Send a command to the game
    Send(live::Send),
    /// See whether the game's Stats API is on, and turn it on or off
    Setup(game::Arguments),
}

/// Where the game listens.
#[derive(Args)]
struct Address {
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// Zero skips the WebSocket
    #[arg(long, default_value_t = DEFAULT_WEBSOCKET_PORT)]
    websocket_port: u16,
    /// Zero skips TCP
    #[arg(long, default_value_t = DEFAULT_TCP_PORT)]
    tcp_port: u16,
}

impl From<Address> for GameAddress {
    fn from(address: Address) -> Self {
        Self {
            host: address.host,
            websocket_port: Some(address.websocket_port).filter(|port| *port != 0),
            tcp_port: Some(address.tcp_port).filter(|port| *port != 0),
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,bakingcore_simulator=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();

    match Cli::parse().command {
        Task::Simulate(arguments) => simulate::run(arguments).await,
        Task::Watch(arguments) => live::watch(arguments).await,
        Task::Record(arguments) => live::record(arguments).await,
        Task::Send(arguments) => live::send(arguments).await,
        Task::Setup(arguments) => game::run(arguments),
    }
}
