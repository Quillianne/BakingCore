use std::path::PathBuf;

use anyhow::bail;
use bakingcore::game_config::{GameConfig, find_installations};
use clap::Args;

#[derive(Args)]
pub struct Arguments {
    /// Folder of the game, the one that contains `TAGame`. Found by itself for
    /// Steam, Epic Games and Heroic
    #[arg(long)]
    folder: Option<PathBuf>,
    /// Turn the Stats API on, after saving the original file
    #[arg(long, conflicts_with = "restore")]
    enable: bool,
    /// States per second, from 1 to 120
    #[arg(long, default_value_t = 60, requires = "enable")]
    rate: u32,
    /// Put the original file back
    #[arg(long)]
    restore: bool,
}

pub fn run(arguments: Arguments) -> anyhow::Result<()> {
    let folders = match arguments.folder {
        Some(folder) => vec![folder],
        None => find_installations(),
    };
    if folders.is_empty() {
        bail!("Rocket League was not found; give its folder with --folder");
    }

    for folder in folders {
        let config = GameConfig::open(&folder)?;
        println!("{}", config.path().display());
        if arguments.restore {
            config.restore()?;
            println!("  The original file is back. Restart the game.");
        } else if arguments.enable {
            if config.enable(arguments.rate)? {
                println!("  The Stats API is on. Restart the game.");
            } else {
                println!("  Nothing to change.");
            }
        }

        let settings = config.read()?;
        if settings.is_enabled() {
            println!(
                "  On: {} states per second, WebSocket port {}, TCP port {}",
                settings.packet_rate, settings.websocket_port, settings.tcp_port
            );
        } else {
            println!("  Off. Use --enable to turn it on.");
        }
    }
    Ok(())
}
