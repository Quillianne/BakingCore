use std::{
    collections::BTreeMap,
    env,
    io::{Write, stdin, stdout},
    net::IpAddr,
    path::PathBuf,
    pin::pin,
    time::Duration,
};

use anyhow::{Context, bail};
use bakingcore::{
    Core, Sources, SubscribeOptions, Update,
    model::{Connection, SourceId},
};
use bakingcore_link::{
    DEFAULT_PORT, Link, Listening, Network, Peer, PeerId, PeerStatus, Permissions, interfaces,
};
use bakingcore_protocol::Command;
use clap::{Args, Subcommand};
use serde_json::json;
use tokio::time::{sleep, timeout};

use crate::{
    Address,
    live::{Order, describe},
};

#[derive(Subcommand)]
pub enum Task {
    /// Show a code, let another PC pair with this one, and share the game
    Open(Open),
    /// Pair with a PC that shows a code, and follow its game
    Join(Join),
    /// Connect to the PCs already paired
    Run(Run),
    /// Show the paired PCs and the networks of this one
    List(Folder),
    /// Look for PCs on the same local network
    Find(Folder),
    /// Change what this PC and another do for each other
    Set(Set),
    /// Send a command to the game of a paired PC that accepts it
    Send(Send),
    /// Undo the pairing with a PC
    Forget(Forget),
}

/// Where the paired PCs are remembered.
#[derive(Args)]
pub struct Folder {
    /// Folder that holds the paired PCs and the key of this one
    #[arg(long, value_name = "FOLDER")]
    data: Option<PathBuf>,
}

impl Folder {
    fn start(&self, core: &Core) -> anyhow::Result<Link> {
        let folder = match &self.data {
            Some(folder) => folder.clone(),
            // Apart from the app's own folder, so that nothing done here affects
            // it.
            None => env::home_dir()
                .context("this user has no home folder")?
                .join(".baking-link"),
        };
        Ok(Link::start(core.clone(), &folder)?)
    }
}

/// What the two PCs do for each other.
#[derive(Args)]
struct Rights {
    /// Let the other PC follow the game of this one
    #[arg(long)]
    share: bool,
    /// Also let it send commands to the game
    #[arg(long, requires = "share")]
    commands: bool,
    /// Follow the game of the other PC
    #[arg(long)]
    follow: bool,
}

impl Rights {
    fn or(self, default: Permissions) -> Permissions {
        if self.share || self.follow {
            Permissions {
                share_game: self.share,
                accept_commands: self.commands,
                follow_game: self.follow,
            }
        } else {
            default
        }
    }
}

#[derive(Args)]
pub struct Open {
    /// Where other PCs can reach this one: `all`, `tailscale`, the name of a
    /// network from `list`, or an address of this PC
    #[arg(long, default_value = "all", value_parser = network)]
    network: Network,
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// `--share` if none is given
    #[command(flatten)]
    rights: Rights,
    #[command(flatten)]
    run: Run,
}

#[derive(Args)]
pub struct Join {
    /// Name of the other PC on the network, or its IP address, with the port if
    /// it is not the usual one
    address: String,
    /// The code shown by the other PC. Asked if absent
    #[arg(long)]
    code: Option<String>,
    /// `--follow` if none is given
    #[command(flatten)]
    rights: Rights,
    #[command(flatten)]
    run: Run,
}

#[derive(Args)]
pub struct Run {
    /// Print states and events as JSON, one per line
    #[arg(long)]
    json: bool,
    /// How this PC introduces itself, from now on. The name of the system if
    /// empty
    #[arg(long)]
    name: Option<String>,
    /// Where the game of this PC listens
    #[command(flatten)]
    game: Address,
    #[command(flatten)]
    folder: Folder,
}

impl Run {
    fn start(&self, core: &Core) -> anyhow::Result<Link> {
        let link = self.folder.start(core)?;
        if let Some(name) = &self.name {
            link.set_name(name)?;
        }
        Ok(link)
    }
}

#[derive(Args)]
pub struct Set {
    /// Name of the PC, or the beginning of its identifier
    pc: String,
    /// Let it follow the game of this PC
    #[arg(long, value_name = "YES_OR_NO", value_parser = yes_or_no)]
    share: Option<bool>,
    /// Let it send commands to the game of this PC
    #[arg(long, value_name = "YES_OR_NO", value_parser = yes_or_no)]
    commands: Option<bool>,
    /// Follow its game
    #[arg(long, value_name = "YES_OR_NO", value_parser = yes_or_no)]
    follow: Option<bool>,
    /// Call it otherwise
    #[arg(long)]
    name: Option<String>,
    /// Reach it there, or wait for it to connect with `none`
    #[arg(long)]
    address: Option<String>,
    #[command(flatten)]
    folder: Folder,
}

#[derive(Args)]
pub struct Send {
    /// Name of the PC, or the beginning of its identifier
    pc: String,
    #[command(flatten)]
    folder: Folder,
    #[command(subcommand)]
    order: Order,
}

#[derive(Args)]
pub struct Forget {
    /// Name of the PC, or the beginning of its identifier
    pc: String,
    #[command(flatten)]
    folder: Folder,
}

fn network(text: &str) -> Result<Network, String> {
    Ok(match text {
        "all" => Network::All,
        "tailscale" => Network::Tailscale,
        text => match text.parse::<IpAddr>() {
            Ok(address) => Network::Address(address),
            Err(_) => {
                let known = interfaces().into_iter().map(|one| one.name);
                let names: Vec<_> = known.collect();
                if !names.iter().any(|name| name == text) {
                    return Err(format!("this PC has: {}", names.join(", ")));
                }
                Network::Interface(text.into())
            }
        },
    })
}

fn yes_or_no(text: &str) -> Result<bool, String> {
    match text {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err("write `yes` or `no`".into()),
    }
}

pub async fn run(task: Task) -> anyhow::Result<()> {
    let core = Core::new();
    match task {
        Task::Open(arguments) => open(core, arguments).await,
        Task::Join(arguments) => join(core, arguments).await,
        Task::Run(arguments) => {
            let link = arguments.start(&core)?;
            if link.peers().is_empty() {
                bail!("no PC is paired: use `open` on one and `join` on the other");
            }
            follow(core, link, arguments.game, arguments.json).await
        }
        Task::List(folder) => {
            let link = folder.start(&core)?;
            list(&link).await;
            link.stop().await;
            Ok(())
        }
        Task::Find(folder) => find(folder.start(&core)?).await,
        Task::Set(arguments) => {
            let link = arguments.folder.start(&core)?;
            let peer = choose(&link, &arguments.pc)?;
            let mut permissions = peer.permissions;
            for (choice, value) in [
                (&mut permissions.share_game, arguments.share),
                (&mut permissions.accept_commands, arguments.commands),
                (&mut permissions.follow_game, arguments.follow),
            ] {
                *choice = value.unwrap_or(*choice);
            }
            link.set_permissions(&peer.id, permissions)?;
            if let Some(name) = arguments.name {
                link.rename(&peer.id, &name)?;
            }
            if let Some(address) = arguments.address {
                let address = Some(address.as_str()).filter(|address| *address != "none");
                link.set_address(&peer.id, address)?;
            }
            show(&choose(&link, peer.id.as_str())?);
            link.stop().await;
            Ok(())
        }
        Task::Send(arguments) => send(core, arguments).await,
        Task::Forget(arguments) => {
            let link = arguments.folder.start(&core)?;
            let peer = choose(&link, &arguments.pc)?;
            link.forget(&peer.id)?;
            println!("{} is no longer paired.", peer.name);
            link.stop().await;
            Ok(())
        }
    }
}

async fn open(core: Core, arguments: Open) -> anyhow::Result<()> {
    let link = arguments.run.start(&core)?;
    let listening = Listening {
        network: arguments.network,
        port: arguments.port,
    };
    let mut changes = link.changes();
    link.listen(Some(listening))?;
    let status = async {
        loop {
            let status = link.listening();
            if !status.addresses.is_empty() || status.problem.is_some() {
                return status;
            }
            let _ = changes.changed().await;
        }
    };
    let status = timeout(Duration::from_secs(5), status).await?;
    if status.addresses.is_empty() {
        bail!(status.problem.unwrap_or_default());
    }
    if let Some(problem) = status.problem {
        eprintln!("{problem}");
    }

    let permissions = arguments.rights.or(Permissions {
        share_game: true,
        ..Permissions::default()
    });
    let code = link.open_pairing(permissions)?;
    eprintln!("Code: {}", code.code);
    eprintln!("On the other PC, within ten minutes, with one of these addresses:");
    for address in status.addresses {
        eprintln!("  baking link join {address}");
    }
    follow(core, link, arguments.run.game, arguments.run.json).await
}

async fn join(core: Core, arguments: Join) -> anyhow::Result<()> {
    let link = arguments.run.start(&core)?;
    let code = match arguments.code {
        Some(code) => code,
        None => {
            eprint!("Code shown by the other PC: ");
            let read = || {
                let mut line = String::new();
                stdin().read_line(&mut line).map(|_| line)
            };
            tokio::task::spawn_blocking(read).await??
        }
    };
    let permissions = arguments.rights.or(Permissions {
        follow_game: true,
        ..Permissions::default()
    });
    let id = link.pair(&arguments.address, &code, permissions).await?;
    eprintln!("Paired with {}.", choose(&link, id.as_str())?.name);
    follow(core, link, arguments.run.game, arguments.run.json).await
}

/// Shows what happens on every PC until the user stops.
async fn follow(core: Core, link: Link, game: Address, as_json: bool) -> anyhow::Result<()> {
    let mut updates = core.subscribe(SubscribeOptions {
        sources: Sources::All,
        state_interval: Duration::from_secs(1),
        raw: false,
    });
    core.follow(SourceId::local(), game.into())?;
    core.set_name(&SourceId::local(), &link.name());
    eprintln!("Press Ctrl+C to stop.");

    let mut changes = link.changes();
    let mut shown = BTreeMap::new();
    let mut output = stdout();
    // Created once, so that a signal that comes during other work is not lost.
    let mut stop = pin!(tokio::signal::ctrl_c());
    loop {
        show_changes(&link, &mut shown);
        let update = tokio::select! {
            update = updates.next() => update,
            _ = changes.changed() => continue,
            stopped = &mut stop => {
                link.stop().await;
                return Ok(stopped?);
            }
        };
        let line = match update {
            None => return Ok(()),
            Some(Update::State { source, state }) if as_json => {
                Some(json!({ "source": source, "state": *state }).to_string())
            }
            Some(Update::Event { source, event }) if as_json => {
                Some(json!({ "source": source, "event": *event }).to_string())
            }
            Some(Update::Event { source, event }) => {
                let state = core.state(&source).unwrap_or_default();
                let mut sources = core.sources().into_iter();
                let name = match sources.find(|known| known.id == source) {
                    Some(known) if source != SourceId::local() => known.name,
                    _ => "this PC".into(),
                };
                describe(&event, &state).map(|text| format!("[{name}] {text}"))
            }
            Some(Update::Lost(count)) => {
                eprintln!("({count} events were lost)");
                None
            }
            Some(_) => None,
        };
        // The reader may be gone, as with `baking link run | head`.
        if let Some(line) = line
            && writeln!(output, "{line}").is_err()
        {
            return Ok(());
        }
    }
}

/// Says who comes, who goes, and what they allow.
fn show_changes(link: &Link, shown: &mut BTreeMap<PeerId, PeerStatus>) {
    let peers = link.peers();
    shown.retain(|id, _| peers.iter().any(|peer| peer.id == *id));
    for peer in peers {
        if shown.get(&peer.id) != Some(&peer.status) {
            eprintln!("{}: {}", peer.name, describe_status(&peer.status));
            shown.insert(peer.id, peer.status);
        }
    }
}

fn describe_status(status: &PeerStatus) -> String {
    match status {
        PeerStatus::Connected {
            address,
            shares_game,
            accepts_commands,
        } => {
            let offer = match (shares_game, accepts_commands) {
                (false, _) => "does not share its game",
                (true, false) => "shares its game",
                (true, true) => "shares its game and takes commands",
            };
            format!("connected ({address}), {offer}")
        }
        PeerStatus::Offline { problem: None } => "not connected".into(),
        PeerStatus::Offline {
            problem: Some(problem),
        } => format!("not connected, {problem}"),
    }
}

async fn list(link: &Link) {
    println!("This PC: {} ({})", link.name(), link.id());
    for interface in interfaces() {
        let addresses: Vec<_> = interface.addresses.iter().map(IpAddr::to_string).collect();
        let tailscale = if interface.tailscale {
            " (Tailscale)"
        } else {
            ""
        };
        println!("  {}{tailscale}: {}", interface.name, addresses.join(", "));
    }
    // Leaves them the time to answer.
    let mut changes = link.changes();
    let all_known = async {
        while link.peers().iter().any(|peer| {
            peer.address.is_some() && peer.status == PeerStatus::Offline { problem: None }
        }) {
            let _ = changes.changed().await;
        }
    };
    let _ = timeout(Duration::from_secs(4), all_known).await;
    for peer in link.peers() {
        show(&peer);
    }
}

fn show(peer: &Peer) {
    println!("{} ({})", peer.name, peer.id);
    println!("  {}", describe_status(&peer.status));
    match &peer.address {
        Some(address) => println!("  Reached at {address}"),
        None => println!("  Connects by itself to this PC"),
    }
    let yes = |value| if value { "yes" } else { "no" };
    println!(
        "  Follow its game: {}. Share the game of this PC: {}, with commands: {}",
        yes(peer.permissions.follow_game),
        yes(peer.permissions.share_game),
        yes(peer.permissions.share_game && peer.permissions.accept_commands),
    );
}

async fn send(core: Core, arguments: Send) -> anyhow::Result<()> {
    let command = Command::try_from(arguments.order)?;
    command.validate()?;

    let link = arguments.folder.start(&core)?;
    let peer = choose(&link, &arguments.pc)?;
    if !peer.permissions.follow_game {
        bail!("this PC does not follow {}: see `set --follow`", peer.name);
    }
    let mut sources = core.watch_sources();
    let playing = async {
        while !sources
            .borrow_and_update()
            .iter()
            .any(|known| known.id == peer.source && known.connection == Connection::Connected)
        {
            let _ = sources.changed().await;
        }
    };
    let found = timeout(Duration::from_secs(10), playing).await;
    if found.is_err() {
        let status = choose(&link, peer.id.as_str())?.status;
        bail!(
            "the game of {} cannot be reached: {}",
            peer.name,
            describe_status(&status),
        );
    }
    core.send(&peer.source, "baking", command).await?;
    println!("Sent. The game does not say whether it obeyed.");
    link.stop().await;
    Ok(())
}

async fn find(link: Link) -> anyhow::Result<()> {
    let mut discovery = link.discover()?;
    let mut nearby = Vec::new();
    let search = async {
        while let Some(found) = discovery.next().await {
            nearby = found;
        }
    };
    tokio::select! {
        () = search => {}
        () = sleep(Duration::from_secs(4)) => {}
    }
    if nearby.is_empty() {
        println!("No PC found. Those on Tailscale never show up: type their address instead.");
    }
    for pc in nearby {
        println!("{}: {}", pc.name, pc.addresses.join(", "));
    }
    Ok(())
}

fn choose(link: &Link, text: &str) -> anyhow::Result<Peer> {
    let peers = link.peers();
    let mut found = peers.into_iter().filter(|peer| {
        peer.name.eq_ignore_ascii_case(text)
            || (text.len() >= 4 && peer.id.as_str().starts_with(text))
    });
    match (found.next(), found.next()) {
        (Some(peer), None) => Ok(peer),
        (Some(_), Some(_)) => bail!("several PCs match `{text}`: give an identifier from `list`"),
        (None, _) => bail!("no paired PC is called `{text}`: see `list`"),
    }
}
