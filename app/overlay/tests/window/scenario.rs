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

use bakingcore_overlay::{News, Options, Order, State, Where, run};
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

/// A square 100 pixels from the corner. The rest is transparent.
fn page(color: &str, script: &str) -> String {
    format!(
        "<!doctype html><body style='margin:0;overflow:hidden'>\
         <div style='position:fixed;left:100px;top:100px;width:200px;height:200px;background:{color}'></div>\
         <script>{script}</script>"
    )
}

pub fn main() {
    let mut arguments = env::args().skip(1);
    match arguments.next().as_deref() {
        Some("game") => game(),
        Some("overlay") => run(Options {
            data_folder: arguments.next().unwrap().into(),
            shortcut: "Control+Shift+KeyO".into(),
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

    let show = |on_screen| Order::Show {
        scene: format!("{address}/scene#token=secret"),
        editor: Some(format!("{address}/editor?language=fr#token=secret")),
        on_screen,
        connected: true,
    };
    step("waits for the game");
    overlay.order(&show(false));
    overlay.wait_for(Where::Waiting, false, FIRST_START);

    step("covers the game, and only it");
    let mut game = Game::start(&folder);
    // It begins in the corner, before the desktop places it.
    let (x, y) = game.wait_for_corner(|corner| corner != (0, 0));
    overlay.wait(Where::Shown, false);
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.wait_for_color(x + 400, y + 200, BLUE);

    step("lets clicks through");
    desktop.click(x + 200, y + 200);
    game.wait_for_click();

    step("becomes clickable with the shortcut, and shows the editor");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, true);
    desktop.wait_for_color(x + 200, y + 200, GREEN);
    desktop.click(x + 200, y + 200);
    wait_for_request(&requests, "/clicked");
    game.expect_no_click();

    step("gives the hand back when the page asks");
    desktop.click(x + 400, y + 200);
    overlay.wait(Where::Shown, false);
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.click(x + 200, y + 200);
    game.wait_for_click();

    step("gives the hand back with Escape, then with the shortcut");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, true);
    desktop.wait_for_color(x + 200, y + 200, GREEN);
    desktop.press_escape();
    overlay.wait(Where::Shown, false);
    desktop.press_shortcut();
    overlay.wait(Where::Shown, true);
    desktop.press_shortcut();
    overlay.wait(Where::Shown, false);
    desktop.wait_for_color(x + 200, y + 200, RED);

    step("follows the game");
    game.tell("move");
    let (x, y) = game.wait_for_corner(|corner| corner != (x, y));
    desktop.wait_for_color(x + 200, y + 200, RED);
    desktop.wait_for_color(x + 400, y + 200, BLUE);

    step("hides while the game is minimized, and leaves the mouse");
    desktop.press_shortcut();
    overlay.wait(Where::Shown, true);
    game.tell("hide");
    overlay.wait(Where::Behind, false);
    game.tell("show");
    overlay.wait(Where::Shown, false);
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
    overlay.wait(Where::Waiting, false);

    step("covers the screen without the game");
    overlay.order(&show(true));
    overlay.wait(Where::Shown, false);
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

    fn wait(&self, place: Where, editing: bool) {
        self.wait_for(place, editing, PATIENCE);
    }

    fn wait_for(&self, place: Where, editing: bool, patience: Duration) {
        let wanted = State {
            place,
            editing,
            shortcut: true,
        };
        loop {
            let line = self
                .news
                .recv_timeout(patience)
                .unwrap_or_else(|_| panic!("the window never said {wanted:?}"));
            println!("  {line}");
            if serde_json::from_str::<News>(&line).unwrap() == News::State(wanted) {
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
