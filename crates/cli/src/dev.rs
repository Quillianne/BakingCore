use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    path::{Path, PathBuf},
    pin::pin,
    time::Duration,
};

use anyhow::Context;
use bakingcore::{Core, GameAddress, model::SourceId};
use bakingcore_api::{manifest::PageKind, names::Name};
use bakingcore_host::{DEFAULT_PORT, Host, HostOptions, ShortcutId, Status};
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
            wait_for_client: true,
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
            port: arguments.port,
            node: arguments.node,
            catalog: None,
            simulated_accounts: true,
            ..HostOptions::new(data)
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
        plugins.insert(folder, id);
    }
    println!("Watching for changes. Press Ctrl+C to stop.");
    show_shortcuts(&host);
    let mut typed = typed_lines();

    let mut news = host.changes();
    let mut shown = BTreeMap::new();
    let mut shown_pages = BTreeSet::new();
    // Created once, so that a signal that comes during other work is not lost.
    let mut stop = pin!(tokio::signal::ctrl_c());
    loop {
        show_pages(&host, &mut shown_pages);
        show_statuses(&host, &mut shown);
        accept_accounts(&host)?;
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
            Some(line) = typed.recv() => press(&host, line.trim()),
            stopped = &mut stop => {
                host.stop().await;
                return Ok(stopped?);
            }
        }
    }
}

/// Only the app can ask the user, so every account is accepted here.
fn accept_accounts(host: &Host) -> anyhow::Result<()> {
    for proposal in host.accounts()?.proposed {
        host.answer_account(&proposal.plugin, true)?;
        let (plugin, id) = (proposal.plugin, proposal.account.id);
        println!("{plugin} proposed the account {id}, which is now one of the user");
    }
    Ok(())
}

/// Only the app listens to the keyboard, so shortcuts are typed here.
fn show_shortcuts(host: &Host) {
    for plugin in host.plugins() {
        for shortcut in plugin.shortcuts {
            println!(
                "Shortcut \"{}\": type {}/{} to press it",
                shortcut.title, plugin.manifest.id, shortcut.name
            );
        }
    }
}

fn press(host: &Host, line: &str) {
    if line.is_empty() {
        return;
    }
    let id = line.split_once('/').and_then(|(plugin, shortcut)| {
        Some(ShortcutId {
            plugin: plugin.parse().ok()?,
            shortcut: shortcut.into(),
        })
    });
    match id.map(|id| host.press_shortcut(id)) {
        Some(Ok(())) => println!("{line} pressed"),
        Some(Err(error)) => println!("{error}"),
        None => println!("`{line}` is not a shortcut, such as author.plugin/pause"),
    }
}

/// In a thread of its own, since nothing can stop a program from waiting for
/// the next line.
fn typed_lines() -> mpsc::UnboundedReceiver<String> {
    let (sender, lines) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    lines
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

/// Shows the addresses that are new, since variants come and go.
fn show_pages(host: &Host, shown: &mut BTreeSet<String>) {
    for plugin in host.plugins() {
        let id = &plugin.manifest.id;
        for (name, page) in &plugin.manifest.pages {
            let title = page.title.in_english();
            let variants = plugin.variants.get(name).map_or(&[][..], Vec::as_slice);
            let mut addresses = Vec::new();
            match page.kind {
                PageKind::Panel => {
                    addresses.push((format!("Panel \"{title}\""), host.panel_url(id, name)));
                }
                PageKind::Settings => {
                    addresses.push((format!("Settings \"{title}\""), host.panel_url(id, name)));
                }
                PageKind::Scene if variants.is_empty() => {
                    addresses.push((format!("Scene \"{title}\""), host.scene_url(id, name, None)));
                }
                PageKind::Scene => addresses.extend(variants.iter().map(|variant| {
                    (
                        format!("Scene \"{title}: {}\"", variant.title),
                        host.scene_url(id, name, Some(&variant.id)),
                    )
                })),
            }
            for (label, address) in addresses {
                // It may have been removed in between.
                let Ok(address) = address else { continue };
                if shown.insert(address.clone()) {
                    println!("{label}: {address}");
                }
            }
        }
    }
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
