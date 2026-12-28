//! Puts the parts together.

use std::{
    io::{BufRead, Write, stdin, stdout},
    path::PathBuf,
    process::exit,
    time::Duration,
};

use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::Window,
};

use crate::{
    message::{News, Order, State, Where},
    page::Page,
    place::{Target, decide},
    platform::{self, Desktop},
    shortcut::Shortcut,
};

/// How often to look at the game's window. Moving it shows the delay, which
/// happens once in a while, and looking costs very little.
const LOOK_EVERY: Duration = Duration::from_millis(100);

pub struct Options {
    /// Where the web view keeps its files.
    pub data_folder: PathBuf,
    /// Makes the window clickable, and back. See [`crate::is_shortcut`].
    pub shortcut: String,
}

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
}

/// Shows the window until the app closes our standard input.
pub fn run(options: Options) -> ! {
    platform::prepare();
    let mut event_loop = EventLoopBuilder::<Signal>::with_user_event().build();
    platform::set_up(&mut event_loop);
    let mut overlay = match Overlay::new(&event_loop, options) {
        Ok(overlay) => overlay,
        Err(error) => {
            tell(&News::Failed(error.to_string()));
            exit(1);
        }
    };
    read_orders(event_loop.create_proxy());
    look_regularly(event_loop.create_proxy());

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Signal::Order(order)) => {
                overlay.obey(order);
                overlay.look();
            }
            Event::UserEvent(Signal::Look) => overlay.look(),
            Event::UserEvent(Signal::Toggle) => overlay.edit(!overlay.editing),
            Event::UserEvent(Signal::Done) => overlay.edit(false),
            Event::UserEvent(Signal::End) => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

struct Overlay {
    window: Window,
    page: Page,
    desktop: Desktop,
    shortcut: Option<Shortcut>,
    wanted: Option<Wanted>,
    editing: bool,
    /// Where the window is, or `None` while it is hidden.
    target: Option<Target>,
    told: Option<State>,
}

struct Wanted {
    scene: String,
    editor: Option<String>,
    on_screen: bool,
    connected: bool,
}

impl Overlay {
    fn new(
        event_loop: &EventLoop<Signal>,
        options: Options,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let target: &EventLoopWindowTarget<Signal> = event_loop;
        let window = platform::builder().build(target)?;
        let mut desktop = Desktop::new(&window);
        let signals = event_loop.create_proxy();
        let shortcut = Shortcut::listen(&options.shortcut, move || {
            let _ = signals.send_event(Signal::Toggle);
        });
        let page = Page::new(
            &window,
            &options.data_folder,
            shortcut.as_ref().map(Shortcut::for_page),
            event_loop.create_proxy(),
        )?;
        desktop.set_editing(&window, false);
        Ok(Self {
            window,
            page,
            desktop,
            shortcut,
            wanted: None,
            editing: false,
            target: None,
            told: None,
        })
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Show {
                scene,
                editor,
                on_screen,
                connected,
            } => {
                self.wanted = Some(Wanted {
                    scene,
                    editor,
                    on_screen,
                    connected,
                });
                self.show_page();
            }
            Order::Edit { on } => self.edit(on),
        }
    }

    /// Nothing to edit while the window is hidden.
    fn edit(&mut self, on: bool) {
        let on = on && self.target.is_some();
        if on == self.editing {
            return;
        }
        self.editing = on;
        self.show_page();
        self.desktop.set_editing(&self.window, on);
        if on {
            self.page.focus();
        }
        self.tell();
    }

    fn show_page(&mut self) {
        let Some(wanted) = &self.wanted else { return };
        let page = match &wanted.editor {
            Some(editor) if self.editing => editor,
            _ => &wanted.scene,
        };
        self.page.show(page);
    }

    /// Follows the game's window.
    fn look(&mut self) {
        let Some(wanted) = &self.wanted else { return };

        let game = self.desktop.game(self.editing);
        let (place, target) = decide(wanted.on_screen, wanted.connected, game);
        if target.is_none() {
            // The user left the game, and would not understand why the mouse
            // is still ours on the way back.
            self.edit(false);
        }
        if target != self.target {
            match target {
                Some(target) => {
                    self.desktop.place(&self.window, target);
                    if self.target.is_none() {
                        self.window.set_visible(true);
                    }
                }
                None => self.window.set_visible(false),
            }
            self.target = target;
        } else if target.is_some() {
            self.desktop.stay_above(&self.window);
        }
        self.tell_place(place);
    }

    fn tell_place(&mut self, place: Where) {
        let state = State {
            place,
            editing: self.editing,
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
