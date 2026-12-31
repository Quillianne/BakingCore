//! Puts the parts together.

use std::{
    io::{BufRead, Write, stdin, stdout},
    path::PathBuf,
    process::exit,
    sync::Arc,
    time::Duration,
};

use serde_json::Value;
use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::Window,
};
use wry::WebContext;

use crate::{
    message::{News, Order, Scene, State, Where},
    page::{Asked, File, Page},
    place::{Target as Place, decide},
    platform::{self, Desktop},
    shortcut::Shortcut,
};

/// How often to look at the game's window. Moving it shows the delay, which
/// happens once in a while, and looking costs very little.
const LOOK_EVERY: Duration = Duration::from_millis(100);

pub struct Options {
    /// Where the web view keeps its files.
    pub data_folder: PathBuf,
    /// Opens the menu, and gives the hand back. See [`crate::is_shortcut`].
    pub shortcut: String,
    pub menu: Menu,
}

/// The page of the menu, which comes from the app.
pub struct Menu {
    /// Starts with `baking://localhost/` to get it from `file`.
    pub address: String,
    /// Gives a file by its path, without a slash at the start.
    pub file: Files,
    /// Opens a link of a panel in the browser. Done by this process because it has
    /// the keyboard: the browser would stay behind the game otherwise.
    pub open: Box<dyn Fn(&str) + Send + Sync>,
}

pub type Files = Box<dyn Fn(&str) -> Option<File> + Send + Sync>;

pub(crate) enum Signal {
    Order(Order),
    /// Time to look at the game's window.
    Look,
    /// The app is gone or wants no more window.
    End,
    /// The shortcut was pressed.
    Toggle,
    /// The page gives the hand back.
    Done,
    /// From the page of the menu.
    Asked(Asked),
}

type Failure = Box<dyn std::error::Error>;
type Target = EventLoopWindowTarget<Signal>;

/// Shows the windows until the app closes our standard input.
pub fn run(options: Options) -> ! {
    platform::prepare();
    let mut event_loop = EventLoopBuilder::<Signal>::with_user_event().build();
    platform::set_up(&mut event_loop);
    let mut overlay = Overlay::new(&event_loop, options);
    read_orders(event_loop.create_proxy());
    look_regularly(event_loop.create_proxy());

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        let Event::UserEvent(signal) = event else {
            return;
        };
        let result = match signal {
            Signal::Order(order) => overlay.obey(order, target),
            Signal::Look => {
                overlay.look();
                Ok(())
            }
            Signal::Toggle => overlay.toggle(target),
            Signal::Done => {
                overlay.leave();
                Ok(())
            }
            Signal::Asked(asked) => {
                overlay.answer(asked);
                Ok(())
            }
            Signal::End => {
                *control_flow = ControlFlow::Exit;
                Ok(())
            }
        };
        if let Err(error) = result {
            tell(&News::Failed(error.to_string()));
            exit(1);
        }
    })
}

/// A window and its page. It is only made once there is something to show, since
/// a web view takes memory from the game.
struct Layer {
    window: Window,
    page: Page,
    visible: bool,
}

impl Layer {
    fn set_visible(&mut self, visible: bool, desktop: &Desktop) {
        if self.visible != visible {
            self.visible = visible;
            desktop.set_visible(&self.window, visible);
        }
    }
}

struct Overlay {
    scene: Option<Layer>,
    menu: Option<Layer>,
    /// After the pages, which need it to stay alive.
    context: WebContext,
    desktop: Desktop,
    signals: EventLoopProxy<Signal>,
    shortcut: Option<Shortcut>,
    files: Arc<Menu>,
    wanted: Option<Wanted>,
    /// What the menu offers.
    content: Value,
    editing: bool,
    menu_open: bool,
    /// Where the game is, or `None` while nothing can be above it.
    target: Option<Place>,
    told: Option<State>,
}

struct Wanted {
    scene: Option<Scene>,
    on_screen: bool,
    connected: bool,
}

impl Overlay {
    fn new(event_loop: &EventLoop<Signal>, options: Options) -> Self {
        let signals = event_loop.create_proxy();
        let shortcut = Shortcut::listen(&options.shortcut, move || {
            let _ = signals.send_event(Signal::Toggle);
        });
        Self {
            scene: None,
            menu: None,
            context: WebContext::new(Some(options.data_folder)),
            desktop: Desktop::new(),
            signals: event_loop.create_proxy(),
            shortcut,
            files: Arc::new(options.menu),
            wanted: None,
            content: Value::Null,
            editing: false,
            menu_open: false,
            target: None,
            told: None,
        }
    }

    fn obey(&mut self, order: Order, target: &Target) -> Result<(), Failure> {
        match order {
            Order::Show {
                scene,
                on_screen,
                connected,
            } => {
                if scene.is_none() {
                    self.edit(false);
                } else if self.scene.is_none() {
                    self.scene = Some(self.new_scene(target)?);
                }
                self.wanted = Some(Wanted {
                    scene,
                    on_screen,
                    connected,
                });
                self.show_page();
            }
            Order::Offer { content } => {
                self.content = content;
                self.fill_menu();
            }
            Order::Edit { on } => {
                if on {
                    self.close_menu();
                }
                self.edit(on);
            }
            Order::Menu { on: true } => self.open_menu(target)?,
            Order::Menu { on: false } => self.close_menu(),
        }
        self.look();
        Ok(())
    }

    fn new_scene(&mut self, target: &Target) -> Result<Layer, Failure> {
        let window = self.new_window(target)?;
        let shortcut = self.shortcut.as_ref().map(Shortcut::for_page);
        let signals = self.signals.clone();
        let page = Page::new(&window, &mut self.context, shortcut.as_ref(), signals)?;
        self.desktop.set_editing(&window, false);
        Ok(Layer {
            window,
            page,
            visible: false,
        })
    }

    fn new_menu(&mut self, target: &Target) -> Result<Layer, Failure> {
        let window = self.new_window(target)?;
        let shortcut = self.shortcut.as_ref().map(Shortcut::for_page);
        let page = Page::of_menu(
            &window,
            &mut self.context,
            shortcut.as_ref(),
            self.signals.clone(),
            &self.files,
        )?;
        Ok(Layer {
            window,
            page,
            visible: false,
        })
    }

    fn new_window(&self, target: &Target) -> Result<Window, Failure> {
        let window = platform::builder().build(target)?;
        self.desktop.adopt(&window);
        Ok(window)
    }

    /// The shortcut gives the hand back if we have it, whatever is open.
    fn toggle(&mut self, target: &Target) -> Result<(), Failure> {
        if self.menu_open || self.editing {
            self.leave();
            return Ok(());
        }
        self.open_menu(target)
    }

    fn leave(&mut self) {
        self.close_menu();
        self.edit(false);
    }

    fn answer(&mut self, asked: Asked) {
        match asked {
            Asked::Ready => self.fill_menu(),
            Asked::Edit => {
                self.close_menu();
                self.edit(true);
            }
            Asked::Choose { scene } => tell(&News::Chosen(scene)),
        }
    }

    fn open_menu(&mut self, target: &Target) -> Result<(), Failure> {
        // A game that has the screen for itself would hide the menu, or close
        // itself to let it appear.
        let hidden = self
            .told
            .is_some_and(|state| state.place == Where::FullScreen);
        let Some(place) = self.target.filter(|_| !self.menu_open && !hidden) else {
            return Ok(());
        };
        self.edit(false);
        if self.menu.is_none() {
            self.menu = Some(self.new_menu(target)?);
        }
        if let Some(menu) = &mut self.menu {
            self.desktop.place(&menu.window, place);
            menu.set_visible(true, &self.desktop);
            self.desktop.set_editing(&menu.window, true);
            menu.page.focus();
        }
        self.menu_open = true;
        self.tell();
        Ok(())
    }

    fn close_menu(&mut self) {
        if !self.menu_open {
            return;
        }
        self.menu_open = false;
        if let Some(menu) = &mut self.menu {
            // First, since the system gives the focus to any window once ours is
            // hidden.
            self.desktop.set_editing(&menu.window, false);
            menu.set_visible(false, &self.desktop);
        }
        self.tell();
    }

    fn fill_menu(&self) {
        if let Some(menu) = &self.menu {
            menu.page.offer(&self.content);
        }
    }

    /// Nothing to edit while the scene is hidden.
    fn edit(&mut self, on: bool) {
        let on = on && self.scene.as_ref().is_some_and(|scene| scene.visible);
        if on == self.editing {
            return;
        }
        self.editing = on;
        self.show_page();
        if let Some(scene) = &self.scene {
            self.desktop.set_editing(&scene.window, on);
            if on {
                scene.page.focus();
            }
        }
        self.tell();
    }

    fn show_page(&mut self) {
        let wanted = self.wanted.as_ref();
        let Some(wanted) = wanted.and_then(|wanted| wanted.scene.as_ref()) else {
            return;
        };
        let address = match &wanted.editor {
            Some(editor) if self.editing => editor,
            _ => &wanted.address,
        };
        if let Some(scene) = &mut self.scene {
            scene.page.show(address);
        }
    }

    /// Follows the game's window.
    fn look(&mut self) {
        let Some(wanted) = &self.wanted else { return };

        let game = self.desktop.game(self.editing || self.menu_open);
        let (place, target) = decide(wanted.on_screen, wanted.connected, game);
        let has_scene = wanted.scene.is_some();
        if target.is_none() {
            // The user left the game, and would not understand why the mouse
            // is still ours on the way back.
            self.leave();
        }
        let moved = target != self.target;
        self.target = target;
        let mut covered = false;
        if let Some(scene) = &mut self.scene {
            match target.filter(|_| has_scene) {
                Some(target) => {
                    if moved || !scene.visible {
                        // A window goes above the others when it appears.
                        covered = !scene.visible;
                        self.desktop.place(&scene.window, target);
                        scene.set_visible(true, &self.desktop);
                    } else if !self.menu_open {
                        self.desktop.keep(&scene.window, target);
                    }
                }
                None => scene.set_visible(false, &self.desktop),
            }
        }
        if let Some(menu) = self.menu.as_ref().filter(|_| self.menu_open)
            && let Some(target) = target
        {
            if moved {
                self.desktop.place(&menu.window, target);
            } else {
                self.desktop.keep(&menu.window, target);
            }
            if covered {
                self.desktop.raise(&menu.window);
            }
        }
        self.tell_place(place);
    }

    fn tell_place(&mut self, place: Where) {
        let state = State {
            place,
            editing: self.editing,
            menu: self.menu_open,
            shortcut: self.shortcut.as_ref().is_some_and(Shortcut::works),
        };
        if self.told != Some(state) {
            self.told = Some(state);
            tell(&News::State(state));
        }
    }

    fn tell(&mut self) {
        if let Some(State { place, .. }) = self.told {
            self.tell_place(place);
        }
    }
}

/// The event loop has a way to wait for a moment, but on Linux it sleeps past it.
fn look_regularly(signals: EventLoopProxy<Signal>) {
    std::thread::spawn(move || {
        while signals.send_event(Signal::Look).is_ok() {
            std::thread::sleep(LOOK_EVERY);
        }
    });
}

fn read_orders(signals: EventLoopProxy<Signal>) {
    std::thread::spawn(move || {
        for line in stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(order) => {
                    let _ = signals.send_event(Signal::Order(order));
                }
                Err(error) => eprintln!("this order is not understood: {error}"),
            }
        }
        let _ = signals.send_event(Signal::End);
    });
}

fn tell(news: &News) {
    let line = serde_json::to_string(news).unwrap_or_default();
    let mut output = stdout().lock();
    // If nobody listens any more, our input ends too.
    let _ = writeln!(output, "{line}").and_then(|()| output.flush());
}
