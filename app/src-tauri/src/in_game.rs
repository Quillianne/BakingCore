//! Runs the windows that show a scene and a menu above the game.
//!
//! They are this same program, started again with [`ARGUMENT`]. It lives as long as
//! there is a scene to show, or a game above which the menu can open, and comes
//! back if it crashes.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use bakingcore::{
    Sources, SubscribeOptions, Subscription, Update,
    model::{Connection, SourceId},
};
use bakingcore_api::{names::Name, text::Text};
use bakingcore_overlay::{File, Menu, News, Options, Order, State, Where};
use serde::{Deserialize, Serialize};
use tauri::{Context, Wry};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::watch,
    time::{Instant, sleep, timeout},
};

use crate::{
    backend::Backend,
    open,
    problem::{Code, Problem},
};

/// First argument of the program when it is only this window. The folder of the
/// web view and the shortcut come next.
const ARGUMENT: &str = "--in-game-window";
/// Asks the app that already runs to make the window clickable, or not any more.
/// For desktops where the shortcut cannot work: they can run a command instead.
pub const EDIT_ARGUMENT: &str = "--edit-in-game";
/// The same for the menu.
pub const MENU_ARGUMENT: &str = "--in-game-menu";
/// The page of the menu, built with the interface of the app.
const MENU_PAGE: &str = "menu.html";

/// A window that lasts this long did not fail to start.
const STEADY: Duration = Duration::from_secs(10);
const ATTEMPTS: u32 = 3;
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
const STATE_INTERVAL: Duration = Duration::from_secs(1);

/// What the user chose to show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct InGameSettings {
    /// Only the menu is there without a scene.
    pub scene: Option<SceneId>,
    /// The game that the scene shows. At first the one under the window, and the
    /// main one if absent.
    pub source: Option<String>,
    /// Opens the menu, and gives the hand back. Written as in web pages.
    pub shortcut: String,
}

impl Default for InGameSettings {
    fn default() -> Self {
        Self {
            scene: None,
            source: Some(SourceId::local().0),
            shortcut: "Control+Shift+KeyO".into(),
        }
    }
}

/// What the menu shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MenuView {
    /// `en` or `fr`.
    pub language: String,
    pub panels: Vec<MenuPanel>,
    pub scenes: Vec<MenuScene>,
    /// The one above the game.
    pub scene: Option<SceneId>,
    /// The last panel that a plugin wanted to show while the menu was open.
    pub wanted: Option<WantedPanel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct WantedPanel {
    pub address: String,
    /// Tells apart two requests for the same panel.
    pub number: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MenuPanel {
    #[cfg_attr(test, ts(type = "string | Record<string, string>"))]
    pub title: Text,
    pub address: String,
    /// It has no place among the tools: only its plugin opens it.
    pub is_settings: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MenuScene {
    pub id: SceneId,
    #[cfg_attr(test, ts(type = "string | Record<string, string>"))]
    pub title: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SceneId {
    #[cfg_attr(test, ts(type = "string"))]
    pub plugin: Name,
    pub page: String,
    pub variant: Option<String>,
}

/// How the window is doing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct InGame {
    pub place: Place,
    /// The mouse goes to the scene rather than to the game.
    pub editing: bool,
    /// The menu is open, and has the mouse and the keyboard.
    pub menu: bool,
    /// The shortcut can be used. Another program may have taken it.
    pub shortcut: bool,
    /// Why the window cannot open, when `place` is `failed`.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// No scene was chosen, and there is no game or no panel for the menu.
    Off,
    /// The scene was removed, or its plugin is off.
    NoScene,
    Starting,
    /// The game is not there.
    Waiting,
    /// The user is in another window.
    Behind,
    Shown,
    /// Shown, but the game has the screen for itself and may hide it.
    FullScreen,
    Failed,
}

impl From<Place> for InGame {
    fn from(place: Place) -> Self {
        Self {
            place,
            editing: false,
            menu: false,
            shortcut: true,
            reason: None,
        }
    }
}

impl From<State> for InGame {
    fn from(state: State) -> Self {
        Self {
            place: match state.place {
                Where::Waiting => Place::Waiting,
                Where::Behind => Place::Behind,
                Where::Shown => Place::Shown,
                Where::FullScreen => Place::FullScreen,
            },
            editing: state.editing,
            menu: state.menu,
            shortcut: state.shortcut,
            reason: None,
        }
    }
}

/// Becomes the windows if the program was started for that. `context` holds the
/// files of the interface.
pub fn run_if_asked(context: Context<Wry>) -> Context<Wry> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == ARGUMENT)
        && let Some(data_folder) = arguments.next()
        && let Some(shortcut) = arguments.next().and_then(|text| text.into_string().ok())
    {
        bakingcore_overlay::run(Options {
            data_folder: data_folder.into(),
            shortcut,
            menu: menu(context),
        });
    }
    context
}

fn menu(context: Context<Wry>) -> Menu {
    // While developing, the files are not in the program.
    let address = if tauri::is_dev() {
        format!("http://localhost:1420/{MENU_PAGE}")
    } else {
        format!("baking://localhost/{MENU_PAGE}")
    };
    let file = move |path: &str| {
        let kind = match path.rsplit_once('.')?.1 {
            "html" => "text/html",
            "js" => "text/javascript",
            "css" => "text/css",
            "woff2" => "font/woff2",
            "woff" => "font/woff",
            _ => return None,
        };
        let bytes = context.assets().get(&path.into())?.into_owned().into();
        Some(File { kind, bytes })
    };
    Menu {
        address,
        file: Box::new(file),
        open: Box::new(|address| {
            if let Err(error) = open::url(address) {
                eprintln!("the browser cannot be opened: {error}");
            }
        }),
    }
}

/// What the window has to do at the moment.
struct Plan {
    show: Order,
    offer: Order,
    shortcut: String,
}

/// Keeps the window as the user wants it, until the app closes.
pub async fn run(backend: Arc<Backend>, program: PathBuf, data_folder: PathBuf) {
    let mut changes = Changes::of(&backend);
    let mut failures = 0;
    loop {
        let plan = match plan(&backend).await {
            Ok(plan) => plan,
            Err(place) => {
                backend.in_game.send_replace(place.into());
                failures = 0;
                changes.next().await;
                continue;
            }
        };
        backend.in_game.send_replace(Place::Starting.into());
        let start = Instant::now();
        let reason = match Window::open(&program, &data_folder, &plan.shortcut) {
            Ok(mut window) => {
                let end = window.follow(&backend, &mut changes, plan).await;
                window.close().await;
                end
            }
            Err(error) => Err(error.to_string()),
        };
        let Err(reason) = reason else {
            failures = 0;
            continue;
        };
        tracing::warn!(reason, "the in-game window ended by itself");
        failures = if start.elapsed() > STEADY {
            1
        } else {
            failures + 1
        };
        if failures < ATTEMPTS {
            sleep(Duration::from_secs(failures.into())).await;
            continue;
        }
        backend.in_game.send_replace(InGame {
            reason: Some(reason),
            ..Place::Failed.into()
        });
        // Only a choice of the user is a reason to believe that it will work.
        changes.choice().await;
        failures = 0;
    }
}

/// Gives the reason to show nothing, if there is one.
async fn plan(backend: &Backend) -> Result<Plan, Place> {
    let InGameSettings { scene, source, .. } = backend.settings().in_game;
    let source = source.map(SourceId);
    let addresses = match &scene {
        Some(id) => backend.scene_addresses(id, source.as_ref()).await,
        None => None,
    };
    let menu = backend.menu().await;
    // Without the game, a menu alone would wait for nothing.
    let menu_is_useful = backend.is_game_here() && !menu.panels.is_empty();
    if addresses.is_none() && !menu_is_useful {
        return Err(if scene.is_some() {
            Place::NoScene
        } else {
            Place::Off
        });
    }
    Ok(Plan {
        offer: Order::Offer {
            content: serde_json::to_value(menu).unwrap_or_default(),
        },
        show: Order::Show {
            scene: addresses,
            // There is no game to cover.
            on_screen: backend.simulation().await.is_some(),
            connected: backend.is_game_here(),
        },
        shortcut: backend.free_shortcut.borrow().clone(),
    })
}

/// Everything that can change the plan.
struct Changes {
    choices: watch::Receiver<u64>,
    plugins: watch::Receiver<u64>,
    game: Subscription,
    connection: Option<Connection>,
}

impl Changes {
    fn of(backend: &Backend) -> Self {
        Self {
            choices: backend.in_game_choices.subscribe(),
            plugins: backend.plugin_changes.subscribe(),
            game: backend.follow_updates(SubscribeOptions {
                // The one of another PC is not on this screen.
                sources: Sources::Only(SourceId::local()),
                state_interval: STATE_INTERVAL,
                ..SubscribeOptions::default()
            }),
            connection: None,
        }
    }

    async fn next(&mut self) {
        loop {
            tokio::select! {
                Ok(()) = self.choices.changed() => return,
                Ok(()) = self.plugins.changed() => return,
                update = self.game.next() => match update {
                    Some(Update::State { state, .. }) => {
                        let connection = Some(state.connection);
                        if self.connection != connection {
                            self.connection = connection;
                            return;
                        }
                    }
                    Some(_) => {}
                    // The app closes.
                    None => std::future::pending().await,
                },
            }
        }
    }

    async fn choice(&mut self) {
        if self.choices.changed().await.is_err() {
            std::future::pending().await
        }
    }
}

/// The user chose a scene in the menu, or none.
fn choose(backend: &Backend, scene: Option<serde_json::Value>) {
    let scene = scene.map(serde_json::from_value).transpose();
    let result = match scene {
        Ok(scene) => backend.show_in_game(scene),
        Err(error) => Err(Problem::new(Code::Other, error)),
    };
    if let Err(problem) = result {
        tracing::warn!(detail = problem.detail, "the overlay cannot be changed");
    }
}

struct Window {
    child: Child,
    orders: ChildStdin,
    news: Lines<BufReader<ChildStdout>>,
}

impl Window {
    fn open(program: &Path, data_folder: &Path, shortcut: &str) -> std::io::Result<Self> {
        let mut command = Command::new(program);
        command
            .arg(ARGUMENT)
            .arg(data_folder)
            .arg(shortcut)
            // Given by the tools that drive the app in its tests. They are for the
            // window of the app only.
            .env_remove("WEBVIEW2_USER_DATA_FOLDER")
            .env_remove("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            // Otherwise a black window opens when the app is built to debug it.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let missing = || std::io::Error::other("the window has no input or output");
        Ok(Self {
            orders: child.stdin.take().ok_or_else(missing)?,
            news: BufReader::new(child.stdout.take().ok_or_else(missing)?).lines(),
            child,
        })
    }

    /// Returns when another window is needed, or none, and fails if it ends by
    /// itself.
    async fn follow(
        &mut self,
        backend: &Backend,
        changes: &mut Changes,
        first: Plan,
    ) -> Result<(), String> {
        let Plan {
            mut show,
            mut offer,
            shortcut,
        } = first;
        let mut orders = backend.in_game_orders.subscribe();
        self.tell(&show).await?;
        self.tell(&offer).await?;
        loop {
            tokio::select! {
                line = self.news.next_line() => {
                    let line = line.map_err(|error| error.to_string())?;
                    let line = line.ok_or("it closed")?;
                    match serde_json::from_str(&line) {
                        Ok(News::State(state)) => {
                            backend.in_game.send_replace(state.into());
                        }
                        Ok(News::Chosen(scene)) => choose(backend, scene),
                        Ok(News::Failed(reason)) => return Err(reason),
                        // Libraries may write there too.
                        Err(_) => tracing::debug!(line, "said by the in-game window"),
                    }
                }
                Ok(order) = orders.recv() => self.tell(&order).await?,
                () = changes.next() => {
                    let Ok(plan) = plan(backend).await else { return Ok(()) };
                    if plan.shortcut != shortcut {
                        return Ok(());
                    }
                    if plan.show != show {
                        show = plan.show;
                        self.tell(&show).await?;
                    }
                    if plan.offer != offer {
                        offer = plan.offer;
                        self.tell(&offer).await?;
                    }
                }
            }
        }
    }

    async fn tell(&mut self, order: &Order) -> Result<(), String> {
        let line = serde_json::to_string(order).map_err(|error| error.to_string())? + "\n";
        let write = self.orders.write_all(line.as_bytes()).await;
        write.map_err(|error| error.to_string())
    }

    /// It ends when its input does.
    async fn close(self) {
        let Self {
            mut child, orders, ..
        } = self;
        drop(orders);
        if timeout(STOP_TIMEOUT, child.wait()).await.is_err() {
            let _ = child.kill().await;
        }
    }
}
