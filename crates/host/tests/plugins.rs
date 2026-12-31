//! The example plugins and a few broken ones, run by the real host and fed by
//! the simulator. Needs Node.js.

use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use bakingcore::{
    Core, GameAddress, PcRequest, RemoteCaller,
    model::{Connection, GameState, SourceId},
};
use bakingcore_api::{
    keys::Keys,
    manifest::PageKind,
    names::Name,
    rpc::{Packet, RpcError, SuggestedPc, code},
};
use bakingcore_catalog::archive::Archive;
use bakingcore_host::{
    Account, Block, Host, HostError, HostOptions, KeyStore, PackageFile, SceneLink, ShortcutId,
    Status,
};
use bakingcore_simulator::{Options, Program, Scenario, Simulator};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    net::TcpStream,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

const PATIENCE: Duration = Duration::from_secs(25);

struct Bench {
    folder: tempfile::TempDir,
    core: Core,
    host: Host,
}

impl Bench {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let core = Core::new();
        let host = start(&core, folder.path()).await;
        Self { folder, core, host }
    }

    /// Copies an example and gives it the SDK, as `npm install` would.
    fn example(&self, name: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let target = self.folder.path().join("sources").join(name);
        copy(&root.join("../../examples").join(name), &target);
        self.add_sdk(&target);
        target
    }

    /// Writes a small plugin.
    fn plugin(&self, id: &str, manifest: Value, script: &str) -> PathBuf {
        let folder = self.folder.path().join("sources").join(id);
        let mut full = json!({
            "id": id, "name": id, "version": "1.0.0", "api": 1, "author": "a", "license": "MIT",
            "logic": { "node": "main.mjs" },
            "files": ["node_modules"]
        });
        full.as_object_mut()
            .unwrap()
            .extend(manifest.as_object().unwrap().clone());
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("baking.json"), full.to_string()).unwrap();
        fs::write(folder.join("main.mjs"), script).unwrap();
        self.add_sdk(&folder);
        folder
    }

    fn add_sdk(&self, plugin: &Path) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let sdk = plugin.join("node_modules/@bakingcore/sdk");
        fs::create_dir_all(&sdk).unwrap();
        fs::copy(root.join("assets/sdk.js"), sdk.join("index.js")).unwrap();
        fs::write(
            sdk.join("package.json"),
            r#"{ "name": "@bakingcore/sdk", "type": "module", "exports": "./index.js" }"#,
        )
        .unwrap();
    }

    async fn wait_for(&self, plugin: &Name, wanted: impl Fn(&Status) -> bool) -> Status {
        let mut changes = self.host.changes();
        let wait = async {
            loop {
                let status = self.host.status(plugin).expect("the plugin exists");
                if wanted(&status) {
                    return status;
                }
                changes.changed().await.unwrap();
            }
        };
        timeout(PATIENCE, wait).await.unwrap_or_else(|_| {
            panic!("{plugin} stays {:?}", self.host.status(plugin));
        })
    }

    async fn running(&self, plugin: &Name) {
        self.wait_for(plugin, |status| *status == Status::Running)
            .await;
    }
}

async fn start(core: &Core, folder: &Path) -> Host {
    let options = HostOptions {
        port: 0,
        catalog: None,
        key_store: KeyStore::Given([7; 32]),
        ..HostOptions::new(folder.join("data"))
    };
    Host::start(core.clone(), options).await.unwrap()
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        // Left by `npm install`, and full of links.
        if entry.file_name() == "node_modules" {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A page, seen from the server.
struct Page {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    /// Notifications that came while waiting for an answer.
    early: VecDeque<Packet>,
}

impl Page {
    async fn open(url: &str) -> Self {
        let mut page = Self::connect(url).await;
        let (_, token) = url.split_once("#token=").unwrap();
        page.request("hello", json!({ "token": token, "protocol": 1 }))
            .await
            .unwrap();
        page
    }

    async fn connect(url: &str) -> Self {
        let address = url.strip_prefix("http://").unwrap();
        let (host, _) = address.split_once('/').unwrap();
        let (socket, _) = connect_async(format!("ws://{host}/api")).await.unwrap();
        Self {
            socket,
            next_id: 0,
            early: VecDeque::new(),
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.next_id += 1;
        let id = self.next_id;
        let packet = Packet::request(id, method, params);
        self.socket
            .send(Message::text(packet.encode()))
            .await
            .unwrap();
        loop {
            let packet = self.receive().await.expect("the connection is open");
            if packet.id == Some(id.into()) {
                return match packet.error {
                    Some(error) => Err(error),
                    None => Ok(packet.result.unwrap()),
                };
            }
            self.early.push_back(packet);
        }
    }

    async fn call(&mut self, item: &str, input: Value) -> Result<Value, RpcError> {
        self.request("functions.call", json!({ "item": item, "input": input }))
            .await
    }

    async fn receive(&mut self) -> Option<Packet> {
        loop {
            let message = timeout(PATIENCE, self.socket.next())
                .await
                .expect("nothing comes")?;
            match message.ok()? {
                Message::Text(text) => return Some(Packet::parse(&text).unwrap()),
                Message::Close(_) => return None,
                _ => {}
            }
        }
    }

    /// Waits for a notification whose parameters suit.
    async fn until(&mut self, method: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let wait = async {
            loop {
                let packet = match self.early.pop_front() {
                    Some(packet) => packet,
                    None => self.receive().await.expect("the connection is open"),
                };
                if packet.method.as_deref() == Some(method) && wanted(&packet.params) {
                    return packet.params;
                }
            }
        };
        timeout(PATIENCE, wait).await.expect("it never comes")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scene_shows_what_another_plugin_counts() {
    let bench = Bench::new().await;
    let options = Options {
        tcp_port: 0,
        websocket_port: 0,
        speed: 40.0,
        packet_rate: 60,
        wait_for_client: true,
        ..Options::default()
    };
    let scenario = Scenario::built_in("overtime").unwrap();
    let simulator = Simulator::start(Program::Scenario(scenario), options)
        .await
        .unwrap();

    let counter = bench.example("goal-counter");
    let counter = bench.host.install(&counter).await.unwrap();
    let overlay = bench.example("goal-overlay");
    let overlay = bench.host.install(&overlay).await.unwrap();
    bench.running(&counter).await;

    let mut scene = Page::open(&bench.host.scene_url(&overlay, "score", None).unwrap()).await;
    scene
        .request("game.subscribe", json!({ "maxRate": 10 }))
        .await
        .unwrap();
    scene
        .request("data.subscribe", json!({ "item": "example.goals@1/count" }))
        .await
        .unwrap();
    let address = GameAddress {
        websocket_port: Some(simulator.websocket_port()),
        ..GameAddress::default()
    };
    bench.core.follow(SourceId::local(), address).unwrap();
    scene
        .until("game.state", |p| p["state"]["match"]["phase"] == "playing")
        .await;
    // Two goals during the match and one in overtime, each replayed once.
    let total = json!({ "blue": 1, "orange": 2 });
    scene
        .until("data.changed", |params| params["value"] == total)
        .await;

    // Its address may leak, so a scene has few rights.
    let refused = [
        scene.call("example.goals@1/reset", Value::Null).await,
        scene.request("storage.keys", json!({})).await,
        scene
            .request(
                "game.send",
                json!({ "command": { "Command": "SetMatchPaused", "Data": { "bPaused": true } } }),
            )
            .await,
        scene
            .request(
                "data.publish",
                json!({ "item": "example.goals@1/count", "value": total }),
            )
            .await,
    ];
    for answer in refused {
        assert_eq!(answer.unwrap_err().code, code::FORBIDDEN);
    }

    // The count outlives the app.
    bench.host.stop().await;
    let host = start(&bench.core, bench.folder.path()).await;
    let mut panel = Page::open(&host.panel_url(&overlay, "settings").unwrap()).await;
    panel
        .request("data.subscribe", json!({ "item": "example.goals@1/count" }))
        .await
        .unwrap();
    panel
        .until("data.changed", |params| params["value"] == total)
        .await;
    panel
        .call("example.goals@1/reset", Value::Null)
        .await
        .unwrap();
    panel
        .until("data.changed", |params| params["value"]["orange"] == 0)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_can_follow_the_games_of_several_pcs() {
    let bench = Bench::new().await;
    let counter = bench.example("goal-counter");
    bench.host.install(&counter).await.unwrap();
    let overlay = bench.example("goal-overlay");
    let overlay = bench.host.install(&overlay).await.unwrap();
    let mut scene = Page::open(&bench.host.scene_url(&overlay, "score", None).unwrap()).await;
    scene.request("sources.subscribe", json!({})).await.unwrap();
    let none = |params: &Value| params["sources"] == json!([]);
    scene.until("sources.changed", none).await;

    let mut feeds = Vec::new();
    for (id, name) in [("pc-1", "Gaming"), ("pc-2", "Laptop")] {
        feeds.push(bench.core.feed(SourceId(id.into()), name).unwrap());
    }
    bench.core.set_active(SourceId("pc-2".into()));
    let source = |id: &str, name: &str, active: bool, connection: &str| json!({ "id": id, "name": name, "active": active, "connection": connection });
    let both = json!([
        source("pc-1", "Gaming", false, "searching"),
        source("pc-2", "Laptop", true, "searching"),
    ]);
    scene
        .until("sources.changed", |params| params["sources"] == both)
        .await;

    let options = json!({ "source": "pc-1" });
    scene.request("game.subscribe", options).await.unwrap();
    let _commands = feeds[0].connect();
    feeds[0].state(GameState {
        connection: Connection::Connected,
        current: None,
    });
    let connected =
        |params: &Value| params["source"] == "pc-1" && params["state"]["connection"] == "connected";
    scene.until("game.state", connected).await;
}

/// The state that a page receives first when it asks for the active game.
async fn game_of(page: &mut Page) -> Value {
    page.request("game.subscribe", json!({})).await.unwrap();
    let state = page.until("game.state", |_| true).await;
    state["source"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn each_link_of_a_scene_follows_its_own_game() {
    let bench = Bench::new().await;
    let [one, two] = ["pc-1", "pc-2"].map(|id| SourceId(id.into()));
    let _feeds = [&one, &two].map(|id| bench.core.feed(id.clone(), "PC").unwrap());
    bench.core.set_active(one.clone());
    bench
        .host
        .install(&bench.example("goal-counter"))
        .await
        .unwrap();
    let overlay = bench.example("goal-overlay");
    let id = bench.host.install(&overlay).await.unwrap();
    let links = |host: &Host| {
        let plugins = host.plugins().into_iter();
        let mut plugins = plugins.filter(|plugin| plugin.manifest.id == id);
        plugins.next().unwrap().links
    };

    let main = bench.host.scene_url(&id, "score", None).unwrap();
    let mut page = Page::open(&main).await;
    assert_eq!(game_of(&mut page).await, "pc-1");

    let pinned = SceneLink {
        name: " Right ".into(),
        source: Some(two.clone()),
        ..SceneLink::main("score", None)
    };
    bench.host.add_link(&id, pinned).unwrap();
    let mut added = links(&bench.host).remove(0);
    assert_eq!(added.name, "Right");
    let link = added.id.unwrap();
    let url = bench.host.link_url(&id, link).unwrap();
    let mut second = Page::open(&url).await;
    assert_eq!(game_of(&mut second).await, "pc-2");
    second
        .request("sources.subscribe", json!({}))
        .await
        .unwrap();
    let listed = second.until("sources.changed", |_| true).await;
    let active: Vec<_> = listed["sources"].as_array().unwrap().iter().collect();
    assert_eq!(active[0]["active"], false);
    assert_eq!(active[1]["active"], true);

    // The page loads again with its new game, at the same address, and the main
    // link notices nothing.
    added.source = Some(SourceId("gone".into()));
    bench.host.change_link(&id, added.clone()).unwrap();
    while second.receive().await.is_some() {}
    let mut second = Page::open(&url).await;
    assert_eq!(game_of(&mut second).await, "gone");
    page.request("log", json!({ "level": "info", "message": "" }))
        .await
        .unwrap();

    // The main link can have its own game too.
    let mut own = SceneLink::main("score", None);
    own.source = Some(two.clone());
    bench.host.change_link(&id, own.clone()).unwrap();
    while page.receive().await.is_some() {}
    let mut page = Page::open(&main).await;
    assert_eq!(game_of(&mut page).await, "pc-2");
    assert_eq!(links(&bench.host), [own, added]);

    // Above the game, whatever the links say.
    let above = |source| {
        let kind = PageKind::Scene;
        bench.host.in_game_url(&id, "score", None, kind, source)
    };
    let url_above = above(Some(&one)).unwrap();
    assert_eq!(above(Some(&one)).unwrap(), url_above);
    assert_eq!(game_of(&mut Page::open(&url_above).await).await, "pc-1");

    bench.host.remove_link(&id, link).unwrap();
    while second.receive().await.is_some() {}
    assert!(bench.host.link_url(&id, link).is_err());
    assert_eq!(links(&bench.host).len(), 1);
    bench
        .host
        .change_link(&id, SceneLink::main("score", None))
        .unwrap();
    assert!(links(&bench.host).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn installs_from_the_folder_where_a_plugin_is_built() {
    let bench = Bench::new().await;
    let folder = bench.plugin("test.built", json!({ "files": ["sounds"] }), "");
    for file in ["sounds/horn.ogg", "src/main.ts", "node_modules/tool/cli.js"] {
        let file = folder.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }
    // npm makes such links to the tools, and to the packages of other folders.
    #[cfg(unix)]
    for (target, link) in [("../tool/cli.js", ".bin"), ("../../src", "linked")] {
        let link = folder.join("node_modules").join(link);
        fs::create_dir_all(&link).unwrap();
        std::os::unix::fs::symlink(target, link.join("tool")).unwrap();
    }
    let id = bench.host.install(&folder).await.unwrap();

    let installed = bench.folder.path().join("data/plugins").join(id.as_str());
    let mut names: Vec<_> = fs::read_dir(installed)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["baking.json", "main.mjs", "sounds"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn plugins_follow_those_they_need() {
    let bench = Bench::new().await;
    let overlay = bench.example("goal-overlay");
    let overlay = bench.host.install(&overlay).await.unwrap();
    assert!(matches!(
        bench.host.status(&overlay),
        Some(Status::Blocked(Block::Missing { .. }))
    ));

    let counter = bench.example("goal-counter");
    let counter = bench.host.install(&counter).await.unwrap();
    assert_eq!(bench.host.status(&overlay), Some(Status::Running));
    bench.running(&counter).await;

    let url = bench.host.scene_url(&overlay, "score", None).unwrap();
    let mut scene = Page::open(&url).await;
    bench.host.set_enabled(&counter, false).await.unwrap();
    assert_eq!(bench.host.status(&counter), Some(Status::Disabled));
    assert!(scene.receive().await.is_none(), "the scene must be closed");

    bench.host.set_enabled(&counter, true).await.unwrap();
    bench.running(&counter).await;
    assert_eq!(bench.host.scene_url(&overlay, "score", None).unwrap(), url);
    Page::open(&url).await;

    bench.host.uninstall(&counter).await.unwrap();
    assert_eq!(bench.host.plugins().len(), 1);
    assert!(matches!(
        bench.host.set_enabled(&counter, true).await,
        Err(HostError::UnknownPlugin(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn installs_a_plugin_from_a_file() {
    let bench = Bench::new().await;
    let pack = |version: &str, script: &str| {
        let folder = bench.plugin("test.file", json!({ "version": version }), script);
        // Bundled, as a real package would be.
        fs::copy(
            folder.join("node_modules/@bakingcore/sdk/index.js"),
            folder.join("sdk.mjs"),
        )
        .unwrap();
        let mut manifest: Value =
            serde_json::from_slice(&fs::read(folder.join("baking.json")).unwrap()).unwrap();
        manifest["files"] = json!(["sdk.mjs"]);
        fs::write(folder.join("baking.json"), manifest.to_string()).unwrap();
        let bytes = Archive::from_folder(&folder).unwrap().to_bytes().unwrap();
        PackageFile::from_bytes(&bytes).unwrap()
    };
    let script = r#"import { connect } from "./sdk.mjs"; await (await connect()).ready();"#;
    let first = pack("1.0.0", script);
    let id = bench.host.install_package(&first).await.unwrap();
    bench.running(&id).await;

    let second = pack("1.1.0", script);
    bench.host.install_package(&second).await.unwrap();
    bench.running(&id).await;
    assert_eq!(bench.host.plugins()[0].manifest.version.minor, 1);

    // One that is not right changes nothing.
    let folder = bench.plugin("test.file", json!({ "version": "1.2.0" }), script);
    fs::remove_file(folder.join("main.mjs")).unwrap();
    let bytes = Archive::from_folder(&folder).unwrap().to_bytes().unwrap();
    let broken = PackageFile::from_bytes(&bytes).unwrap();
    assert!(bench.host.install_package(&broken).await.is_err());
    assert_eq!(bench.host.plugins()[0].manifest.version.minor, 1);
    assert_eq!(bench.host.status(&id), Some(Status::Running));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_crashes_is_restarted_then_left_alone() {
    let bench = Bench::new().await;
    let folder = bench.plugin("test.crash", json!({}), "process.exit(3);");
    let crash = bench.host.install(&folder).await.unwrap();
    bench
        .wait_for(&crash, |s| matches!(s, Status::Restarting { .. }))
        .await;

    // The others do not notice.
    let counter = bench.example("goal-counter");
    let counter = bench.host.install(&counter).await.unwrap();
    bench.running(&counter).await;

    let status = bench
        .wait_for(&crash, |s| matches!(s, Status::Failed { .. }))
        .await;
    assert!(matches!(status, Status::Failed { reason } if reason.contains('3')));
    assert_eq!(bench.host.status(&counter), Some(Status::Running));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_keeps_a_secret_that_its_pages_and_files_do_not_show() {
    let bench = Bench::new().await;
    let script = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
const before = await baking.secrets.get("token");
await baking.secrets.set("token", "very private");
await baking.secrets.set("other", "gone soon");
await baking.secrets.delete("other");
await baking.storage.set("seen", [before, await baking.secrets.get("token"), await baking.secrets.get("other")]);
await baking.ready();
"#;
    let pages = json!({
        "web": "web",
        "pages": { "settings": { "kind": "panel", "title": "Settings", "file": "settings.html" } },
    });
    let folder = bench.plugin("test.account", pages, script);
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/settings.html"), "").unwrap();
    let plugin = bench.host.install(&folder).await.unwrap();
    bench.running(&plugin).await;

    let mut panel = Page::open(&bench.host.panel_url(&plugin, "settings").unwrap()).await;
    let key = json!({ "key": "token" });
    let refused = panel.request("secrets.get", key).await.unwrap_err();
    assert_eq!(refused.code, code::FORBIDDEN);
    let seen = panel.request("storage.get", json!({ "key": "seen" })).await;
    assert_eq!(seen.unwrap(), json!([null, "very private", null]));

    // Still there after a new start, and never readable in the files.
    bench.host.stop().await;
    for file in fs::read_dir(bench.folder.path().join("data/storage")).unwrap() {
        let content = fs::read(file.unwrap().path()).unwrap();
        let text = String::from_utf8_lossy(&content);
        // Once, in what the plugin itself chose to store above.
        assert!(
            !text
                .replace("[null,\"very private\",null]", "")
                .contains("very private")
        );
    }
    let host = start(&bench.core, bench.folder.path()).await;
    let mut panel = Page::open(&host.panel_url(&plugin, "settings").unwrap()).await;
    let after = async {
        let wanted = json!(["very private", "very private", null]);
        while panel
            .request("storage.get", json!({ "key": "seen" }))
            .await
            .unwrap()
            != wanted
        {
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(PATIENCE, after).await.unwrap();
}

/// Reads and changes the accounts of the user.
async fn install_accounts(bench: &Bench) -> Name {
    let script = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
await baking.call("baking.accounts@1/add", { id: "Epic|ab12|0" });
await baking.call("baking.accounts@1/add", { id: "Steam|1001" });
await baking.ready();
"#;
    let manifest = json!({
        "web": "web",
        "pages": {
            "panel": { "kind": "panel", "title": "Panel", "file": "page.html" },
            "scene": { "kind": "scene", "title": "Scene", "file": "page.html" },
        },
        "uses": { "baking.accounts": { "version": "1.0", "optional": true } },
    });
    let folder = bench.plugin("test.accounts", manifest, script);
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/page.html"), "").unwrap();
    let plugin = bench.host.install(&folder).await.unwrap();
    bench.running(&plugin).await;
    plugin
}

#[tokio::test(flavor = "multi_thread")]
async fn plugins_share_the_accounts_of_the_user() {
    let bench = Bench::new().await;
    let plugin = install_accounts(&bench).await;
    let account = |id: &str, name: Option<&str>| Account {
        id: id.into(),
        name: name.map(Into::into),
    };
    let ids = |accounts: &[Account]| accounts.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
    // The player of the simulator is nobody.
    let epic = "Epic|ab12";
    assert_eq!(bench.host.accounts().unwrap().mine, [account(epic, None)]);

    let mut panel = Page::open(&bench.host.panel_url(&plugin, "panel").unwrap()).await;
    let list = json!({ "item": "baking.accounts@1/list" });
    panel.request("data.subscribe", list.clone()).await.unwrap();
    panel
        .until("data.changed", |p| p["value"]["mine"][0]["id"] == epic)
        .await;

    // A page proposes, and only the user decides.
    let console = json!({ "id": "PS4|987654321", "name": "Brioche" });
    let added = panel.call("baking.accounts@1/add", console.clone()).await;
    assert_eq!(added.unwrap_err().code, code::FORBIDDEN);
    let propose = "baking.accounts@1/propose";
    panel.call(propose, console.clone()).await.unwrap();
    let accounts = bench.host.accounts().unwrap();
    assert_eq!(ids(&accounts.mine), [epic]);
    let proposed = account("PS4|987654321", Some("Brioche"));
    assert_eq!(accounts.proposed[0].account, proposed);
    bench.host.answer_account(&plugin, false).unwrap();
    let accounts = bench.host.accounts().unwrap();
    assert!(accounts.proposed.is_empty() && accounts.removed.is_empty());
    panel.call(propose, console.clone()).await.unwrap();
    bench.host.answer_account(&plugin, true).unwrap();
    panel
        .until("data.changed", |p| p["value"]["mine"][1] == console)
        .await;
    panel.call(propose, console).await.unwrap();
    assert!(bench.host.accounts().unwrap().proposed.is_empty());
    let bot = json!({ "id": "Unknown|0|0", "name": "Bot" });
    let refused = panel.call(propose, bot).await;
    assert_eq!(refused.unwrap_err().code, code::INVALID_PARAMS);

    let mut scene = Page::open(&bench.host.scene_url(&plugin, "scene", None).unwrap()).await;
    let hidden = scene.request("data.subscribe", list).await;
    assert_eq!(hidden.unwrap_err().code, code::FORBIDDEN);

    // What the user removed does not come back when the plugin starts again.
    bench.host.decide_account(epic, false).unwrap();
    bench.host.stop().await;
    let host = start(&bench.core, bench.folder.path()).await;
    let mut changes = host.changes();
    while host.status(&plugin) != Some(Status::Running) {
        changes.changed().await.unwrap();
    }
    let accounts = host.accounts().unwrap();
    assert_eq!(ids(&accounts.mine), ["PS4|987654321"]);
    assert_eq!(ids(&accounts.removed), [epic]);
}

#[tokio::test(flavor = "multi_thread")]
async fn learns_who_plays_on_this_pc() {
    let folder = tempfile::tempdir().unwrap();
    let core = Core::new();
    let options = HostOptions {
        port: 0,
        catalog: None,
        simulated_accounts: true,
        ..HostOptions::new(folder.path())
    };
    let host = Host::start(core.clone(), options).await.unwrap();
    let options = Options {
        tcp_port: 0,
        websocket_port: 0,
        speed: 20.0,
        wait_for_client: true,
        ..Options::default()
    };
    let scenario = Scenario::built_in("player").unwrap();
    let simulator = Simulator::start(Program::Scenario(scenario), options)
        .await
        .unwrap();
    let address = GameAddress {
        websocket_port: Some(simulator.websocket_port()),
        ..GameAddress::default()
    };
    let mut changes = host.changes();
    core.follow(SourceId::local(), address).unwrap();
    let learnt = async {
        while host.accounts().unwrap().mine.is_empty() {
            changes.changed().await.unwrap();
        }
    };
    timeout(PATIENCE, learnt).await.unwrap();
    let mine = host.accounts().unwrap().mine;
    assert_eq!(mine.len(), 1);
    assert!(mine[0].id.starts_with("Steam|10") && mine[0].name.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_suggests_pcs_while_it_runs() {
    let bench = Bench::new().await;
    let script = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
await baking.suggestPcs([{ name: "Studio", address: "100.64.0.7" }]);
await baking.ready();
"#;
    let folder = bench.plugin("test.vpn", json!({}), script);
    let vpn = bench.host.install(&folder).await.unwrap();
    bench.running(&vpn).await;
    let studio = SuggestedPc {
        name: "Studio".into(),
        address: "100.64.0.7".into(),
    };
    assert_eq!(bench.host.suggested_pcs(), [(vpn.clone(), studio)]);
    bench.host.set_enabled(&vpn, false).await.unwrap();
    let mut changes = bench.host.changes();
    let gone = async {
        while !bench.host.suggested_pcs().is_empty() {
            changes.changed().await.unwrap();
        }
    };
    timeout(PATIENCE, gone).await.unwrap();
}

const SHARED: &str = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
baking.handle("test.shared@1/where", (_, caller) => [caller.plugin, caller.pc ?? null]);
baking.handle("test.shared@1/private", () => 1);
baking.handle("test.shared@1/show", () => baking.pages.open("test"));
await baking.ready();
"#;

/// A plugin present on two PCs, whose panel uses it.
async fn install_shared(bench: &Bench, minor: u32) -> Name {
    let manifest = json!({
        "api": 3,
        "provides": ["shared.json"],
        "pages": {
            "test": { "kind": "panel", "title": "Test", "file": "index.html" },
            "settings": { "kind": "settings", "title": "Test", "file": "index.html" }
        }
    });
    let folder = bench.plugin("test.shared", manifest, SHARED);
    let contract = json!({
        "name": "test.shared", "version": format!("1.{minor}"),
        "functions": { "where": { "remote": true }, "private": {}, "show": {} }
    });
    fs::write(folder.join("shared.json"), contract.to_string()).unwrap();
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/index.html"), "").unwrap();
    bench.host.install(&folder).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_calls_itself_on_another_pc() {
    let [here, there] = [Bench::new().await, Bench::new().await];
    let source = SourceId("there".into());
    let mut feed = here.core.feed(source.clone(), "There").unwrap();
    let _commands = feed.connect();
    let mut requests = feed.pc_requests();
    let id = install_shared(&here, 1).await;
    // Stands for the link between the two PCs.
    let caller = Arc::new(Mutex::new(RemoteCaller {
        pc: "Here".into(),
        trusted: false,
        plugins: BTreeSet::new(),
    }));
    let core = there.core.clone();
    let allowed = Arc::clone(&caller);
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            let PcRequest::Call(call, answer) = request else {
                continue;
            };
            let caller = allowed.lock().unwrap().clone();
            answer.give(core.receive_call(call, caller).await);
        }
    });

    let mut page = Page::open(&here.host.panel_url(&id, "test").unwrap()).await;
    let ask = |name: &str| json!({ "item": format!("test.shared@1/{name}"), "source": "there" });
    let missing = page.request("functions.call", ask("where")).await;
    assert_eq!(missing.unwrap_err().code, code::MISSING_THERE);

    install_shared(&there, 0).await;
    let refused = page.request("functions.call", ask("where")).await;
    assert_eq!(refused.unwrap_err().code, code::REFUSED_THERE);
    caller.lock().unwrap().plugins.insert(id.clone());
    let outdated = page.request("functions.call", ask("where")).await;
    assert_eq!(outdated.unwrap_err().code, code::MISSING_THERE);

    install_shared(&there, 1).await;
    let answer = page.request("functions.call", ask("where")).await;
    assert_eq!(answer, Ok(json!(["test.shared", "Here"])));
    let private = page.request("functions.call", ask("private")).await;
    assert_eq!(private.unwrap_err().code, code::FORBIDDEN);

    let mut local = ask("where");
    local["source"] = "local".into();
    let answer = page.request("functions.call", local).await;
    assert_eq!(answer, Ok(json!(["test.shared", null])));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_shows_one_of_its_panels() {
    let bench = Bench::new().await;
    let id = install_shared(&bench, 0).await;
    let mut openings = bench.host.openings();
    let mut page = Page::open(&bench.host.panel_url(&id, "test").unwrap()).await;
    page.call("test.shared@1/show", Value::Null).await.unwrap();
    let opened = timeout(PATIENCE, openings.recv()).await.unwrap();
    assert_eq!(opened, Ok((id.clone(), "test".into())));

    // The settings are a panel, which another one can open.
    let mut settings = Page::open(&bench.host.panel_url(&id, "settings").unwrap()).await;
    settings
        .call("test.shared@1/show", Value::Null)
        .await
        .unwrap();
    timeout(PATIENCE, openings.recv()).await.unwrap().unwrap();
    let asked = page
        .request("pages.open", json!({ "page": "settings" }))
        .await;
    assert_eq!(asked, Ok(Value::Null));
    let opened = timeout(PATIENCE, openings.recv()).await.unwrap();
    assert_eq!(opened, Ok((id, "settings".into())));

    let unknown = page.request("pages.open", json!({ "page": "other" })).await;
    assert_eq!(unknown.unwrap_err().code, code::UNKNOWN_ITEM);
}

const CALLS: &str = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
baking.handle("test.calls@1/double", (n) => n * 2);
baking.handle("test.calls@1/lie", () => "not a number");
baking.handle("test.calls@1/fail", () => { throw new Error("no luck"); });
baking.handle("test.calls@1/hang", () => new Promise(() => {}));
baking.handle("test.calls@1/die", () => process.exit(1));
baking.handle("test.calls@1/publishWrong", () =>
  baking.publish("test.calls@1/value", "text").then(() => 0, (error) => error.code));
await baking.ready();
"#;

#[tokio::test(flavor = "multi_thread")]
async fn calls_between_plugins_always_end() {
    let bench = Bench::new().await;
    let folder = bench.plugin(
        "test.calls",
        json!({
            "provides": ["calls.json"],
            "pages": { "test": { "kind": "panel", "title": "Test", "file": "index.html" } }
        }),
        CALLS,
    );
    let number = json!({ "output": { "type": "number" } });
    let contract = json!({
        "name": "test.calls", "version": "1.0",
        "data": { "value": { "type": "number" } },
        "functions": {
            "double": { "input": { "type": "number" }, "output": { "type": "number" } },
            "lie": number, "fail": number, "hang": number, "die": number,
            "publishWrong": number, "absent": number
        }
    });
    fs::write(folder.join("calls.json"), contract.to_string()).unwrap();
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/index.html"), "").unwrap();
    let id = bench.host.install(&folder).await.unwrap();

    // Called at once: the call waits for the plugin to be ready.
    let mut page = Page::open(&bench.host.panel_url(&id, "test").unwrap()).await;
    assert_eq!(
        page.call("test.calls@1/double", json!(21)).await,
        Ok(json!(42))
    );
    assert_eq!(
        page.call("test.calls@1/publishWrong", Value::Null).await,
        Ok(json!(code::CONTRACT))
    );
    for (item, input, expected) in [
        ("test.calls@1/double", json!("text"), code::CONTRACT),
        ("test.calls@1/lie", Value::Null, code::CONTRACT),
        ("test.calls@1/fail", Value::Null, code::FAILED),
        ("test.calls@1/absent", Value::Null, code::FAILED),
        ("test.calls@1/unknown", Value::Null, code::UNKNOWN_ITEM),
        ("test.other@1/double", json!(1), code::UNKNOWN_ITEM),
        ("test.calls@1/die", Value::Null, code::UNAVAILABLE),
    ] {
        let error = page.call(item, input).await.unwrap_err();
        assert_eq!(error.code, expected, "{item}: {error}");
    }
    let hang = json!({ "item": "test.calls@1/hang", "timeoutMs": 300 });
    // Also proves that the plugin came back after `die`.
    bench.running(&id).await;
    let error = page.request("functions.call", hang).await.unwrap_err();
    assert_eq!(error.code, code::TIMEOUT);
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_strangers_out() {
    let bench = Bench::new().await;
    let counter = bench.example("goal-counter");
    bench.host.install(&counter).await.unwrap();
    let folder = bench.example("goal-overlay");
    let overlay = bench.host.install(&folder).await.unwrap();
    let url = bench.host.scene_url(&overlay, "score", None).unwrap();

    let mut stranger = Page::connect(&url).await;
    let hello = json!({ "token": "0".repeat(64), "protocol": 1 });
    let refused = stranger.request("hello", hello).await.unwrap_err();
    assert_eq!(refused.code, code::FORBIDDEN);
    assert!(stranger.receive().await.is_none());

    let mut hasty = Page::connect(&url).await;
    assert!(hasty.request("game.subscribe", json!({})).await.is_err());

    // A website opened in a browser says where it comes from.
    let mut request = format!("ws://127.0.0.1:{}/api", bench.host.port())
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("origin", "https://evil.example".parse().unwrap());
    assert!(connect_async(request).await.is_err());

    // The old address no longer works once renewed.
    let mut open = Page::open(&url).await;
    let renewed = bench.host.renew_scene_url(&overlay, "score", None).unwrap();
    assert_ne!(renewed, url);
    assert!(open.receive().await.is_none());
    Page::open(&renewed).await;

    // Only the `web` folder is served.
    let port = bench.host.port();
    assert!(
        get(port, "/plugins/example.goal-overlay/score.html")
            .await
            .starts_with("HTTP/1.1 200")
    );
    assert!(get(port, "/sdk.js").await.contains("text/javascript"));
    for path in [
        "/plugins/example.goal-overlay/../baking.json",
        "/plugins/example.goal-overlay/%2e%2e/baking.json",
        "/plugins/example.goal-overlay/..%2fbaking.json",
        "/plugins/example.goal-counter/main.js",
        "/plugins/unknown.plugin/score.html",
    ] {
        assert!(get(port, path).await.starts_with("HTTP/1.1 404"), "{path}");
    }
}

/// Sends the path as it is, which most clients refuse to do.
async fn get(port: u16, path: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

/// A plugin whose page shows elements of others, and one that adds an element.
async fn overlay_and_element(bench: &Bench) -> (Name, Name, PathBuf) {
    let folder = bench.plugin(
        "test.overlay",
        json!({
            "logic": null,
            "provides": ["overlay.json"],
            "pages": { "main": { "kind": "scene", "title": "Main", "file": "index.html" } }
        }),
        "",
    );
    let contract =
        json!({ "name": "test.overlay", "version": "1.0", "points": { "elements": {} } });
    fs::write(folder.join("overlay.json"), contract.to_string()).unwrap();
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/index.html"), "").unwrap();
    let overlay = bench.host.install(&folder).await.unwrap();

    let folder = bench.plugin(
        "test.element",
        json!({
            "logic": null,
            "uses": { "example.goals": "1.0" },
            "extends": [{ "point": "test.overlay@1/elements", "entry": "score.js" }]
        }),
        "",
    );
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/score.js"), "first").unwrap();
    let counter = bench.example("goal-counter");
    let counter = bench.host.install(&counter).await.unwrap();
    bench.running(&counter).await;
    let element = bench.host.load_from(&folder).await.unwrap();
    (overlay, element, folder)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_element_has_a_new_address_once_reloaded() {
    let bench = Bench::new().await;
    let (overlay, element, folder) = overlay_and_element(&bench).await;
    let mut page = Page::open(&bench.host.scene_url(&overlay, "main", None).unwrap()).await;
    page.request(
        "extensions.subscribe",
        json!({ "point": "test.overlay@1/elements" }),
    )
    .await
    .unwrap();
    let address = |params: &Value| params["entries"][0]["baseUrl"].as_str().map(str::to_owned);
    let before = address(&page.until("extensions.changed", |_| true).await).unwrap();
    let port = bench.host.port();
    let served = get(port, &format!("{before}score.js")).await;
    assert!(served.ends_with("first"), "{served}");

    fs::write(folder.join("web/score.js"), "second").unwrap();
    bench.host.reload(&element).await.unwrap();
    let changed = page
        .until("extensions.changed", |params| {
            address(params).is_some_and(|address| address != before)
        })
        .await;
    let after = address(&changed).unwrap();
    let served = get(port, &format!("{after}score.js")).await;
    assert!(served.ends_with("second"), "{served}");
    let outside = get(port, &format!("{after}../baking.json")).await;
    assert!(outside.starts_with("HTTP/1.1 404"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_element_uses_what_its_own_plugin_declared() {
    let bench = Bench::new().await;
    let (overlay, element, _) = overlay_and_element(&bench).await;
    let mut page = Page::open(&bench.host.scene_url(&overlay, "main", None).unwrap()).await;
    let count = "example.goals@1/count";

    let undeclared = page.request("data.subscribe", json!({ "item": count }));
    assert_eq!(undeclared.await.unwrap_err().code, code::UNKNOWN_ITEM);
    // This plugin adds nothing to the overlay.
    let params = json!({ "item": count, "for": "example.goal-counter" });
    let stranger = page.request("data.subscribe", params);
    assert_eq!(stranger.await.unwrap_err().code, code::FORBIDDEN);
    let params = json!({ "item": "test.overlay@1/elements", "for": element });
    let undeclared = page.request("data.subscribe", params);
    assert_eq!(undeclared.await.unwrap_err().code, code::UNKNOWN_ITEM);

    page.request("data.subscribe", json!({ "item": count, "for": element }))
        .await
        .unwrap();
    page.until("data.changed", |params| params["value"]["blue"] == 0)
        .await;
    // The page is still a scene.
    let params = json!({ "item": "example.goals@1/reset", "for": element });
    let reset = page.request("functions.call", params);
    assert_eq!(reset.await.unwrap_err().code, code::FORBIDDEN);

    bench.host.set_enabled(&element, false).await.unwrap();
    let gone = page.request("data.subscribe", json!({ "item": count, "for": element }));
    assert_eq!(gone.await.unwrap_err().code, code::FORBIDDEN);
}

const EDITOR: &str = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
baking.handle("test.editor@1/set", (scenes) => baking.pages.setVariants("main", scenes)
  .then(() => null, (error) => error.code));
await baking.ready();
"#;

#[tokio::test(flavor = "multi_thread")]
async fn each_scene_made_by_the_user_has_its_address() {
    let bench = Bench::new().await;
    let folder = bench.plugin(
        "test.editor",
        json!({
            "provides": ["editor.json"],
            "pages": {
                "main": { "kind": "scene", "title": "Main", "file": "index.html" },
                "edit": { "kind": "panel", "title": "Edit", "file": "index.html" }
            }
        }),
        EDITOR,
    );
    let contract = json!({ "name": "test.editor", "version": "1.0", "functions": { "set": {} } });
    fs::write(folder.join("editor.json"), contract.to_string()).unwrap();
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/index.html"), "").unwrap();
    let id = bench.host.install(&folder).await.unwrap();
    let mut panel = Page::open(&bench.host.panel_url(&id, "edit").unwrap()).await;
    let set = "test.editor@1/set";
    let (a, b) = (
        json!({ "id": "1a", "title": "A" }),
        json!({ "id": "b", "title": "B" }),
    );
    assert_eq!(panel.call(set, json!([a, b])).await, Ok(Value::Null));
    let twice = panel.call(set, json!([a, a])).await;
    assert_eq!(twice, Ok(json!(code::INVALID_PARAMS)));

    let address = |variant: &str| json!({ "page": "main", "variant": variant });
    let mut urls = Vec::new();
    for variant in ["1a", "b"] {
        let url = panel.request("pages.address", address(variant)).await;
        let url = url.unwrap().as_str().unwrap().to_owned();
        assert_eq!(
            bench.host.scene_url(&id, "main", Some(variant)).unwrap(),
            url
        );
        urls.push(url);
    }
    assert_ne!(urls[0], urls[1]);
    let unknown = panel.request("pages.address", address("c")).await;
    assert_eq!(unknown.unwrap_err().code, code::UNKNOWN_ITEM);

    let mut first = Page::open(&urls[0]).await;
    let mut second = Page::connect(&urls[1]).await;
    let (_, token) = urls[1].split_once("#token=").unwrap();
    let hello = json!({ "token": token, "protocol": 1 });
    let welcome = second.request("hello", hello).await.unwrap();
    assert_eq!(welcome["variant"], "b");
    let refused = second.request("pages.address", address("1a")).await;
    assert_eq!(refused.unwrap_err().code, code::FORBIDDEN);

    // Removing one closes it, and leaves the other alone.
    let renamed = json!({ "id": "b", "title": "New" });
    assert_eq!(panel.call(set, json!([renamed])).await, Ok(Value::Null));
    assert!(first.receive().await.is_none());
    second
        .request("game.subscribe", json!({ "maxRate": 0 }))
        .await
        .unwrap();
    let renewed = panel.request("pages.renewAddress", address("b")).await;
    let renewed = renewed.unwrap().as_str().unwrap().to_owned();
    assert_ne!(renewed, urls[1]);
    while second.receive().await.is_some() {}

    // All of it outlives the app.
    bench.host.stop().await;
    let host = start(&bench.core, bench.folder.path()).await;
    let variants = &host.plugins()[0].variants["main"];
    assert_eq!(json!(variants), json!([renamed]));
    let kept = host.scene_url(&id, "main", Some("b")).unwrap();
    let token = |url: &str| url.split_once('#').unwrap().1.to_owned();
    assert_eq!(token(&kept), token(&renewed));
    Page::open(&kept).await;
}

const REMOVER: &str = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
let made = [{ id: "a", title: "A" }, { id: "b", title: "B" }];
const save = (remove) => baking.pages.setVariants("main", made, { remove });
baking.handle("test.maker@1/remove", async ({ id }) => {
  if (id === "b") throw new Error("b is needed");
  made = made.filter((one) => one.id !== id);
  await save("test.maker@1/remove");
});
baking.handle("test.maker@1/save", ({ remove }) => save(remove).then(() => null, (error) => error.code));
await save("test.maker@1/remove");
await baking.ready();
"#;

#[tokio::test(flavor = "multi_thread")]
async fn the_app_has_a_plugin_delete_a_scene_of_the_user() {
    let bench = Bench::new().await;
    let folder = bench.plugin(
        "test.maker",
        json!({
            "provides": ["maker.json"],
            "pages": {
                "main": { "kind": "scene", "title": "Main", "file": "index.html" },
                "edit": { "kind": "panel", "title": "Edit", "file": "index.html" }
            }
        }),
        REMOVER,
    );
    let functions = json!({ "remove": {}, "save": {} });
    let contract = json!({ "name": "test.maker", "version": "1.0", "functions": functions });
    fs::write(folder.join("maker.json"), contract.to_string()).unwrap();
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/index.html"), "").unwrap();
    let id = bench.host.install(&folder).await.unwrap();
    bench.running(&id).await;
    let made = || {
        let plugin = bench.host.plugins().remove(0);
        let ids = plugin.variants.get("main").into_iter().flatten();
        let ids: Vec<_> = ids.map(|variant| variant.id.clone()).collect();
        (ids, plugin.removable.contains("main"))
    };
    assert_eq!(made(), (vec!["a".into(), "b".into()], true));

    bench.host.remove_variant(&id, "main", "a").await.unwrap();
    assert_eq!(made(), (vec!["b".into()], true));
    let refused = bench.host.remove_variant(&id, "main", "b").await;
    assert!(refused.unwrap_err().to_string().contains("b is needed"));
    assert_eq!(made(), (vec!["b".into()], true));

    // The function must be its own, and a list without it cannot be changed here.
    let mut panel = Page::open(&bench.host.panel_url(&id, "edit").unwrap()).await;
    let save = "test.maker@1/save";
    for unknown in ["test.maker@1/other", "test.others@1/remove"] {
        let answer = panel.call(save, json!({ "remove": unknown })).await;
        assert_eq!(answer, Ok(json!(code::UNKNOWN_ITEM)));
    }
    assert_eq!(panel.call(save, json!({})).await, Ok(Value::Null));
    assert_eq!(made(), (vec!["b".into()], false));
    assert!(bench.host.remove_variant(&id, "main", "b").await.is_err());
}

const PRESSED: &str = r#"
import { connect } from "@bakingcore/sdk";
const baking = await connect();
let count = 0;
baking.shortcuts.onPress("pause", () => baking.publish("test.keys@1/count", ++count));
await baking.ready();
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_learns_which_of_its_shortcuts_was_pressed() {
    let bench = Bench::new().await;
    let manifest = json!({
        "provides": ["keys.json"],
        "pages": { "main": { "kind": "panel", "title": "Main", "file": "index.html" } },
        "shortcuts": {
            "pause": { "title": "Pause", "default": "Shift+Control+KeyP" },
            "other": { "title": "Other" }
        }
    });
    let folder = bench.plugin("test.keys", manifest, PRESSED);
    let contract = json!({ "name": "test.keys", "version": "1.0", "data": { "count": {} } });
    fs::write(folder.join("keys.json"), contract.to_string()).unwrap();
    fs::create_dir_all(folder.join("web")).unwrap();
    fs::write(folder.join("web/index.html"), "").unwrap();
    let id = bench.host.install(&folder).await.unwrap();
    let rival = json!({
        "logic": null,
        "shortcuts": { "same": { "title": "Same", "default": "Control+Shift+KeyP" } }
    });
    let rival = bench.plugin("test.rival", rival, "");
    let rival = bench.host.install(&rival).await.unwrap();
    bench.running(&id).await;

    let shortcut = |plugin: &Name, name: &str| ShortcutId {
        plugin: plugin.clone(),
        shortcut: name.into(),
    };
    let pause = shortcut(&id, "pause");
    let keys: Keys = "Control+Shift+KeyP".parse().unwrap();
    // The plugin that came first has the keys.
    let wanted = bench.host.wanted_shortcuts().unwrap();
    assert_eq!(wanted, [(keys.clone(), pause.clone())].into());

    let mut panel = Page::open(&bench.host.panel_url(&id, "main").unwrap()).await;
    panel
        .request("shortcuts.subscribe", json!({}))
        .await
        .unwrap();
    let at_first = panel.until("shortcuts.changed", |_| true).await;
    let expected = json!([
        { "name": "other", "title": "Other", "keys": null, "works": false },
        { "name": "pause", "title": "Pause", "keys": "Control+Shift+KeyP", "works": false },
    ]);
    assert_eq!(at_first["shortcuts"], expected);
    bench.host.set_working_shortcuts([pause.clone()].into());
    panel
        .until("shortcuts.changed", |p| p["shortcuts"][1]["works"] == true)
        .await;

    // A plugin only hears its own shortcuts.
    let other = shortcut(&rival, "same");
    bench.host.press_shortcut(other).unwrap();
    bench.host.press_shortcut(pause.clone()).unwrap();
    let pressed = panel.until("shortcuts.pressed", |_| true).await;
    assert_eq!(pressed["shortcut"], "pause");
    // Not before, since the count may come before the news of the press.
    let count = json!({ "item": "test.keys@1/count" });
    panel.request("data.subscribe", count).await.unwrap();
    panel
        .until("data.changed", |params| params["value"] == 1)
        .await;
    let unknown = bench.host.press_shortcut(shortcut(&id, "absent"));
    assert!(matches!(unknown, Err(HostError::UnknownShortcut { .. })));

    // Turned off, then changed by the user, which outlives the app.
    bench.host.choose_shortcut(&pause, None).unwrap();
    let wanted = bench.host.wanted_shortcuts().unwrap();
    assert_eq!(wanted.get(&keys), Some(&shortcut(&rival, "same")));
    let chosen: Keys = "Alt+F2".parse().unwrap();
    bench.host.choose_shortcut(&pause, Some(&chosen)).unwrap();
    bench.host.set_enabled(&rival, false).await.unwrap();
    bench.host.stop().await;
    let host = start(&bench.core, bench.folder.path()).await;
    assert_eq!(host.wanted_shortcuts().unwrap(), [(chosen, pause)].into());
}
