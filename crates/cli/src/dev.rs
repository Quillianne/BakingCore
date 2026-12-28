use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;
use bakingcore::{Core, GameAddress, model::SourceId};
use bakingcore_api::{manifest::PageKind, names::Name};
use bakingcore_host::{DEFAULT_PORT, Host, HostOptions, Package, Status};
use bakingcore_simulator::{Options, Program, Simulator};
use clap::Args;
use notify::{EventKind, RecursiveMode, Watcher};
use tokio::{sync::mpsc, time::sleep};

use crate::simulate::scenario;

/// A build tool writes several files in a row: this waits for the last one.
const SETTLE: Duration = Duration::from_millis(250);

#[derive(Args)]
pub struct Dev {
    /// Folders of the plugins, each with its `baking.json`
    #[arg(required = true)]
    folders: Vec<PathBuf>,
    /// The match to simulate: a built-in scenario or a JSON file
    #[arg(long, default_value = "player")]
    scenario: String,
    /// How fast the simulated match goes
    #[arg(long, default_value_t = 1.0)]
    speed: f64,
    /// Follow the real game instead
    #[arg(long, conflicts_with_all = ["scenario", "speed"])]
    game: bool,
    /// Port of the local server
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// The Node.js program to use
    #[arg(long, default_value = "node")]
    node: PathBuf,
}

pub async fn run(arguments: Dev) -> anyhow::Result<()> {
    let core = Core::new();
    let mut address = GameAddress::default();
    // Held until the end, since the simulator stops when dropped.
    let _simulator = if arguments.game {
        None
    } else {
        let options = Options {
            tcp_port: 0,
            websocket_port: 0,
            speed: arguments.speed,
            repeat: true,
            ..Options::default()
        };
        let program = Program::Scenario(scenario(&arguments.scenario)?);
        let simulator = Simulator::start(program, options).await?;
        address.websocket_port = Some(simulator.websocket_port());
        address.tcp_port = Some(simulator.tcp_port());
        Some(simulator)
    };
    core.follow(SourceId::local(), address)?;

    // Apart from the app's own folder, so that nothing done here affects it.
    let data = env::home_dir()
        .context("this user has no home folder")?
        .join(".baking-dev");
    let host = Host::start(
        core,
        HostOptions {
            data_folder: data,
            port: arguments.port,
            node: arguments.node,
        },
    )
    .await?;

    let (changed, mut changes) = mpsc::unbounded_channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !matches!(event.kind, EventKind::Access(_))
        {
            let _ = changed.send(event.paths);
        }
    })?;
    let mut plugins = BTreeMap::new();
    for folder in &arguments.folders {
        // Changes are reported with full paths.
        let folder = std::fs::canonicalize(folder)
            .with_context(|| format!("cannot open {}", folder.display()))?;
        let id = host.load_from(&folder).await?;
        watcher.watch(&folder, RecursiveMode::Recursive)?;
        show_pages(&host, &id)?;
        plugins.insert(folder, id);
    }
    println!("Watching for changes. Press Ctrl+C to stop.");

    let mut news = host.changes();
    let mut shown = BTreeMap::new();
    loop {
        show_statuses(&host, &mut shown);
        tokio::select! {
            _ = news.changed() => {}
            Some(mut paths) = changes.recv() => {
                sleep(SETTLE).await;
                while let Ok(more) = changes.try_recv() {
                    paths.extend(more);
                }
                let touched: BTreeSet<_> = paths
                    .iter()
                    .filter_map(|path| owner(&plugins, path))
                    .collect();
                for id in touched {
                    match host.reload(id).await {
                        Ok(()) => println!("{id} reloaded"),
                        Err(error) => println!("{id} not reloaded: {error}"),
                    }
                }
            }
            stopped = tokio::signal::ctrl_c() => {
                host.stop().await;
                return Ok(stopped?);
            }
        }
    }
}

/// The plugin a file belongs to, unless it is one that does not matter.
fn owner<'a>(plugins: &'a BTreeMap<PathBuf, Name>, path: &Path) -> Option<&'a Name> {
    let (inside, id) = plugins
        .iter()
        .find_map(|(folder, id)| Some((path.strip_prefix(folder).ok()?, id)))?;
    let ignored = inside
        .components()
        .any(|part| matches!(part.as_os_str().to_str(), Some("node_modules" | ".git")));
    (!ignored).then_some(id)
}

fn show_pages(host: &Host, id: &Name) -> anyhow::Result<()> {
    let plugins = host.plugins();
    let pages = plugins
        .iter()
        .filter(|plugin| plugin.manifest.id == *id)
        .flat_map(|plugin| &plugin.manifest.pages);
    for (name, page) in pages {
        let (kind, url) = match page.kind {
            PageKind::Panel => ("Panel", host.panel_url(id, name)?),
            PageKind::Scene => ("Scene", host.scene_url(id, name)?),
        };
        println!("{kind} \"{}\": {url}", page.title);
    }
    Ok(())
}

fn show_statuses(host: &Host, shown: &mut BTreeMap<Name, (Status, Vec<String>)>) {
    for plugin in host.plugins() {
        let id = plugin.manifest.id;
        let current = (plugin.status, plugin.problems);
        if shown.get(&id) == Some(&current) {
            continue;
        }
        let text = match &current.0 {
            Status::Disabled => "disabled".into(),
            Status::Blocked(reason) => format!("cannot run: {reason}"),
            Status::Starting => "starting".into(),
            Status::Running => "running".into(),
            Status::Restarting { reason } => format!("stopped, will restart: {reason}"),
            Status::Failed { reason } => {
                format!("stopped too many times, change a file to try again: {reason}")
            }
        };
        println!("{id} {text}");
        for problem in &current.1 {
            println!("{id} problem: {problem}");
        }
        shown.insert(id, current);
    }
}

#[derive(Args)]
pub struct Check {
    /// Folders of the plugins, each with its `baking.json`
    #[arg(required = true)]
    folders: Vec<PathBuf>,
}

pub fn check(arguments: Check) -> anyhow::Result<()> {
    let mut mistakes = 0;
    for folder in &arguments.folders {
        match Package::load(folder) {
            Ok(package) => {
                let manifest = package.manifest;
                println!("{} {}: no mistake found", manifest.id, manifest.version);
            }
            Err(error) => {
                mistakes += 1;
                println!("{error}");
            }
        }
    }
    anyhow::ensure!(mistakes == 0, "{mistakes} plugin(s) to correct");
    Ok(())
}
