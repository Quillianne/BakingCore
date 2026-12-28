//! `baking`, the command line tool of BakingCore.

mod catalog;
mod check;
mod create;
mod dev;
mod game;
mod link;
mod live;
mod pack;
mod simulate;

use clap::{Args, Parser, Subcommand};
use tracing_subscriber::EnvFilter;

use bakingcore::GameAddress;
use bakingcore_protocol::{DEFAULT_TCP_PORT, DEFAULT_WEBSOCKET_PORT};

#[derive(Parser)]
#[command(
    version,
    about = "Write plugins for BakingCore, and follow or simulate Rocket League matches"
)]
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
    /// Follow and share games between PCs
    #[command(subcommand)]
    Link(link::Task),
    /// Start a new plugin from the template
    Create(create::Create),
    /// Run plugins while writing them, and restart them at each change
    Dev(dev::Dev),
    /// Look for what the catalogue would refuse, without running anything
    Check(check::Check),
    /// Build a plugin and put it in a file that the app can install
    Pack(pack::Pack),
    /// Check, build and sign the plugins of a catalogue, for those who run one
    #[command(subcommand)]
    Catalog(catalog::Task),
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
    let cli = Cli::parse();
    // The author of a plugin wants to see everything that it says.
    let default = match cli.command {
        Task::Dev(_) => "info,bakingcore_simulator=warn",
        _ => "warn,bakingcore_simulator=info",
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();

    match cli.command {
        Task::Simulate(arguments) => simulate::run(arguments).await,
        Task::Watch(arguments) => live::watch(arguments).await,
        Task::Record(arguments) => live::record(arguments).await,
        Task::Send(arguments) => live::send(arguments).await,
        Task::Setup(arguments) => game::run(arguments),
        Task::Link(task) => link::run(task).await,
        Task::Dev(arguments) => dev::run(arguments).await,
        Task::Create(arguments) => create::run(arguments),
        Task::Check(arguments) => check::run(&arguments),
        Task::Pack(arguments) => pack::run(arguments).await,
        Task::Catalog(task) => catalog::run(task).await,
    }
}
