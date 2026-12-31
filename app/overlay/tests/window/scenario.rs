use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use bakingcore_overlay::{File, Menu, News, Options, Order, Scene, State, Where, run};
use tao::{
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Fullscreen, Theme, WindowBuilder},
};

use crate::desktop::Desktop;

const TITLE: &str = "Rocket League (64-bit, DX11, Cooked)";
/// The program is looked for by name on Windows.
const PROGRAM: &str = "RocketLeague.exe";
const PATIENCE: Duration = Duration::from_secs(20);
/// The first web view of a new computer takes about ten seconds to start on
/// Windows, and sometimes far more.
const FIRST_START: Duration = Duration::from_secs(90);

const BLUE: [u8; 3] = [0, 0, 255];
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const YELLOW: [u8; 3] = [255, 255, 0];

/// Said instead of opening a browser.
const OPENED: &str = "opened ";
const LINK: &str = "https://example.com/activate?code=1";

/// Who has the mouse and the keyboard.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hand {
    Game,
    Editor,
    Menu,
}
use Hand::{Editor, Game as Player, Menu as InMenu};

/// A square 100 pixels from the corner. The rest is transparent.
fn page(color: &str, script: &str) -> String {
    format!(
        "<!doctype html><body style='margin:0;overflow:hidden'>\
         <div style='position:fixed;left:100px;top:100px;width:200px;height:200px;background:{color}'></div>\
         <script>{script}</script>"
    )
}

/// The menu has the same square, whose colour comes from the app, and a panel on
/// its right. It is opaque around them, unlike the scene.
const MENU: &str = "<!doctype html><body style='margin:0;overflow:hidden;background:#000'>\
    <div style='position:fixed;left:100px;top:100px;width:200px;height:200px'></div>\
    <iframe style='position:fixed;left:350px;top:100px;width:200px;height:200px;border:0' \
     sandbox='allow-scripts allow-same-origin allow-popups'></iframe>\
    <p style='position:fixed;left:100px;top:350px;width:200px;height:50px;margin:0;background:red'></p>\
    <script src='menu.js'></script>";
/// Scripts written in the page are refused.
const MENU_SCRIPT: &str = "const [square, choice] = document.querySelectorAll('div, p');\
    const ask = (value) => window.ipc.postMessage(JSON.stringify(value));\
    window.offer = ({ color, panel }) => {\
      square.style.background = color;\
      document.querySelector('iframe').src = panel;\
    };\
    square.onclick = () => ask({ type: 'edit' });\
    choice.onclick = () => ask({ type: 'choose', scene: 'other' });\
    ask({ type: 'ready' });";

fn menu_file(path: &str) -> Option<File> {
    let (kind, text) = match path {
        "menu.html" => ("text/html", MENU),
        "menu.js" => ("text/javascript", MENU_SCRIPT),
        _ => return None,
    };
    Some(File {
        kind,
        bytes: text.as_bytes().into(),
    })
}

pub fn main() {
    let mut arguments = env::args().skip(1);
    match arguments.next().as_deref() {
        Some("game") => game(),
        Some("overlay") => run(Options {
            data_folder: arguments.next().unwrap().into(),
            shortcut: "Control+Shift+KeyO".into(),
            menu: Menu {
                address: "baking://localhost/menu.html".into(),
                file: Box::new(menu_file),
                open: Box::new(|address| println!("{OPENED}{address}")),
            },
        }),
        // `cargo test` gives arguments of its own.
        _ => test(),
    }
}

fn test() {
    let folder = env::temp_dir().join(format!("baking-overlay-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let (address, requests) = serve();
    let desktop = Desktop::new();
    let mut overlay = Overlay::start(&folder);

    let scene = Scene {
        address: format!("{address}/scene#token=secret"),
        editor: Some(format!("{address}/editor?language=fr#token=secret")),
    };
    let show = |scene: Option<&Scene>, on_screen| Order::Show {
        scene: scene.cloned(),
        on_screen,
        connected: true,
    };
    overlay.order(&Order::Offer {
        content: serde_json::json!({
            "color": "rgb(255,255,0)",
            "panel": format!("{address}/panel"),
        }),
    });
    step("waits for the game");
    overlay.order(&show(Some(&scene), false));
    overlay.wait_for(Where::Waiting, Player, FIRST_START);

    step("covers the game, and only it");
    let mut game = Game::start(&folder);
    // It begins in the corner, before the desktop places it.
    let (x, y) = game.wait_for_corner(|corner| corner != (0, 0));
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.wait_for_color(x + 400, y + 200, BLUE);

    // As it does when the game's screen has another scale than the one of the app.
    #[cfg(windows)]
    {
        step("fits the game again when Windows changes its size");
        desktop.enlarge_overlay(PATIENCE);
        desktop.wait_for_color(x + 200, y + 200, RED);
    }

    step("lets clicks through");
    desktop.click(x + 200, y + 200);
    game.wait_for_click();

    step("opens the menu with the shortcut, and shows a panel");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, InMenu);
    desktop.wait_for_color(x + 200, y + 200, YELLOW);
    desktop.wait_for_color(x + 450, y + 200, GREEN);
    game.expect_no_click();

    step("says which scene was chosen in the menu");
    desktop.click(x + 200, y + 375);
    overlay.wait_for_choice("other");

    step("opens a link of a panel in the browser");
    desktop.click(x + 450, y + 280);
    overlay.wait_for_link(LINK);

    step("closes the menu with the shortcut, then with Escape");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.press_shortcut();
    overlay.wait(Where::Shown, InMenu);
    desktop.wait_for_color(x + 200, y + 200, YELLOW);
    desktop.press_escape();
    overlay.wait(Where::Shown, Player);

    step("closes the menu with Escape from a panel");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, InMenu);
    desktop.wait_for_color(x + 450, y + 200, GREEN);
    desktop.click(x + 450, y + 200);
    wait_for_request(&requests, "/panel-clicked");
    desktop.press_escape();
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(x + 200, y + 200, RED);
    game.expect_no_click();
    desktop.click(x + 200, y + 200);
    game.wait_for_click();

    step("becomes clickable from the menu, and shows the editor");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, InMenu);
    desktop.wait_for_color(x + 200, y + 200, YELLOW);
    desktop.click(x + 200, y + 200);
    overlay.wait(Where::Shown, Editor);
    desktop.wait_for_color(x + 200, y + 200, GREEN);
    desktop.click(x + 200, y + 200);
    wait_for_request(&requests, "/clicked");
    game.expect_no_click();

    step("gives the hand back when the page asks");
    desktop.click(x + 400, y + 200);
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.click(x + 200, y + 200);
    game.wait_for_click();

    step("edits when the app asks, until Escape or the shortcut");
    overlay.order(&Order::Edit { on: true });
    overlay.wait(Where::Shown, Editor);
    desktop.wait_for_color(x + 200, y + 200, GREEN);
    desktop.press_escape();
    overlay.wait(Where::Shown, Player);
    overlay.order(&Order::Edit { on: true });
    overlay.wait(Where::Shown, Editor);
    desktop.press_shortcut();
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(x + 200, y + 200, RED);

    step("follows the game");
    game.tell("move");
    let (x, y) = game.wait_for_corner(|corner| corner != (x, y));
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.wait_for_color(x + 400, y + 200, BLUE);

    step("hides while the game is minimized, and leaves the mouse");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, InMenu);
    game.tell("hide");
    overlay.wait(Where::Behind, Player);
    game.tell("show");
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(x + 200, y + 200, RED);

    step("stays above the game when it fills the screen");
    game.tell("fill");
    let (x, y) = game.wait_for_corner(|corner| corner == (0, 0));
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.click(x + 200, y + 200);
    game.wait_for_click();
    desktop.wait_for_color(x + 200, y + 200, RED);

    step("leaves with the game");
    drop(game);
    overlay.wait(Where::Waiting, Player);

    step("covers the screen without the game");
    overlay.order(&show(Some(&scene), true));
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(200, 200, RED);

    step("still opens the menu without a scene");
    overlay.order(&show(None, true));
    overlay.order(&Order::Menu { on: true });
    overlay.wait(Where::Shown, InMenu);
    desktop.wait_for_color(200, 200, YELLOW);

    step("keeps the menu above a scene that appears");
    overlay.order(&show(Some(&scene), true));
    thread::sleep(Duration::from_secs(1));
    desktop.wait_for_color(200, 200, YELLOW);
    overlay.order(&Order::Menu { on: false });
    overlay.wait(Where::Shown, Player);
    desktop.wait_for_color(200, 200, RED);

    step("ends with the app");
    overlay.end();
    let _ = fs::remove_dir_all(folder);
    println!("everything works");
}

fn step(name: &str) {
    println!("- {name}");
}

struct Overlay {
    child: Child,
    orders: Option<ChildStdin>,
    news: Receiver<String>,
}

impl Overlay {
    fn start(folder: &Path) -> Self {
        let mut child = Command::new(env::current_exe().unwrap())
            .arg("overlay")
            .arg(folder.join("web"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            orders: child.stdin.take(),
            news: lines(child.stdout.take().unwrap()),
            child,
        }
    }

    fn order(&mut self, order: &Order) {
        let text = serde_json::to_string(order).unwrap();
        writeln!(self.orders.as_mut().unwrap(), "{text}").unwrap();
    }

    fn wait(&self, place: Where, hand: Hand) {
        self.wait_for(place, hand, PATIENCE);
    }

    fn wait_for(&self, place: Where, hand: Hand, patience: Duration) {
        let wanted = State {
            place,
            editing: hand == Editor,
            menu: hand == InMenu,
            shortcut: true,
        };
        self.wait_for_news(&News::State(wanted), patience);
    }

    fn wait_for_choice(&self, scene: &str) {
        self.wait_for_news(&News::Chosen(Some(scene.into())), PATIENCE);
    }

    fn wait_for_link(&self, address: &str) {
        self.wait_for_line(&format!("{OPENED}{address}"), PATIENCE, |line| {
            line.strip_prefix(OPENED) == Some(address)
        });
    }

    fn wait_for_news(&self, wanted: &News, patience: Duration) {
        self.wait_for_line(&format!("{wanted:?}"), patience, |line| {
            serde_json::from_str::<News>(line).unwrap() == *wanted
        });
    }

    fn wait_for_line(&self, name: &str, patience: Duration, is_wanted: impl Fn(&str) -> bool) {
        loop {
            let line = self
                .news
                .recv_timeout(patience)
                .unwrap_or_else(|_| panic!("the window never said {name}"));
            println!("  {line}");
            if is_wanted(&line) {
                return;
            }
        }
    }

    fn end(mut self) {
        self.orders = None;
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < PATIENCE, "the window stays");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Game {
    child: Child,
    news: Receiver<String>,
}

impl Game {
    fn start(folder: &Path) -> Self {
        let program: PathBuf = folder.join(PROGRAM);
        fs::copy(env::current_exe().unwrap(), &program).unwrap();
        let mut child = Command::new(program)
            .arg("game")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            news: lines(child.stdout.take().unwrap()),
            child,
        }
    }

    fn tell(&mut self, order: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{order}").unwrap();
    }

    fn wait_for_corner(&self, wanted: impl Fn((i32, i32)) -> bool) -> (i32, i32) {
        loop {
            let line = self.news.recv_timeout(PATIENCE).expect("the game moves");
            if let Some((x, y)) = line.split_once(' ') {
                let corner = (x.parse().unwrap(), y.parse().unwrap());
                if wanted(corner) {
                    return corner;
                }
            }
        }
    }

    fn wait_for_click(&self) {
        loop {
            let line = self
                .news
                .recv_timeout(PATIENCE)
                .expect("the game receives the click");
            if line == "click" {
                return;
            }
        }
    }

    fn expect_no_click(&self) {
        thread::sleep(Duration::from_millis(500));
        assert!(self.news.try_iter().all(|line| line != "click"));
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A blue window that says where it is and when it is clicked.
fn game() {
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(TITLE)
        .with_theme(Some(Theme::Dark))
        .with_position(PhysicalPosition::new(150, 100))
        .with_inner_size(PhysicalSize::new(640, 480))
        .with_background_color((0, 0, 255, 255))
        .build(&event_loop)
        .unwrap();
    let signals = event_loop.create_proxy();
    thread::spawn(move || {
        for order in std::io::stdin().lines().map_while(Result::ok) {
            let _ = signals.send_event(order);
        }
    });
    let ticks = event_loop.create_proxy();
    thread::spawn(move || {
        while ticks.send_event(String::new()).is_ok() {
            thread::sleep(Duration::from_millis(100));
        }
    });
    let mut told = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(order) if order == "fill" => {
                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
            }
            Event::UserEvent(order) if order == "hide" => window.set_minimized(true),
            Event::UserEvent(order) if order == "show" => {
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(order) if order == "move" => {
                window.set_outer_position(PhysicalPosition::new(250, 160));
            }
            Event::WindowEvent {
                event:
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => println!("click"),
            _ => {}
        }
        if let Ok(corner) = window.inner_position()
            && told != Some(corner)
        {
            told = Some(corner);
            println!("{} {}", corner.x, corner.y);
        }
    });
}

fn lines(output: impl Read + Send + 'static) -> Receiver<String> {
    let (sender, receiver) = channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    receiver
}

/// Serves the scene and its editor, and tells what was asked for.
fn serve() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (sender, receiver) = channel();
    thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let sender = sender.clone();
            thread::spawn(move || {
                if let Some(path) = answer(stream) {
                    let _ = sender.send(path);
                }
            });
        }
    });
    (address, receiver)
}

fn answer(mut stream: TcpStream) -> Option<String> {
    let mut request = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    request.read_line(&mut first).ok()?;
    let mut header = String::new();
    while request.read_line(&mut header).ok()? > 2 {
        header.clear();
    }
    let path = first.split(' ').nth(1)?.split('?').next()?.to_owned();
    let body = match path.as_str() {
        "/scene" => page("rgb(255,0,0)", ""),
        "/editor" => page(
            "rgb(0,255,0)",
            "onclick = (event) => event.target.tagName === 'DIV' ? fetch('/clicked') : window.close()",
        ),
        // The same link as in plugins, at the bottom.
        "/panel" => format!(
            "<!doctype html><body style='background:rgb(0,255,0)'>\
             <a href='{LINK}' target='_blank' rel='noreferrer' \
             onclick='event.stopPropagation()' style='position:fixed;left:0;top:150px;width:200px;height:50px'></a>\
             <script>onclick = () => fetch('/panel-clicked')</script>"
        ),
        _ => String::new(),
    };
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    )
    .ok()?;
    Some(path)
}

fn wait_for_request(requests: &Receiver<String>, wanted: &str) {
    while requests
        .recv_timeout(PATIENCE)
        .expect("the page is clicked")
        != wanted
    {}
}

impl Desktop {
    fn wait_for_color(&self, x: i32, y: i32, wanted: [u8; 3]) {
        let start = Instant::now();
        loop {
            let color = self.color(x, y);
            // Screens may round colours.
            if color.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 12) {
                return;
            }
            assert!(
                start.elapsed() < PATIENCE,
                "the screen shows {color:?} at {x}, {y} instead of {wanted:?}"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
}
