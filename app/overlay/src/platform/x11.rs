//! Finds the game's window through X11.
//!
//! This also works on Wayland, where the game runs through XWayland.

use std::time::{Duration, Instant};

use x11rb::{
    connection::Connection,
    errors::ReplyOrIdError,
    protocol::xproto::{
        Atom, AtomEnum, ConfigureWindowAux, ConnectionExt, InputFocus, MapState, StackMode, Window,
    },
    rust_connection::RustConnection,
};

use crate::place::{Area, Game};

/// The full title is `Rocket League (64-bit, DX11, Cooked)`. A shorter one would
/// also fit web pages about the game.
const TITLE: &str = "Rocket League (64-bit";
/// What Steam and Wine call the window, in lower case.
const CLASSES: [&str; 2] = ["steam_app_252950", "rocketleague.exe"];
const SEARCH_EVERY: Duration = Duration::from_secs(1);

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_WM_NAME,
    }
}

type Result<T> = std::result::Result<T, ReplyOrIdError>;

pub struct X11 {
    connection: RustConnection,
    root: Window,
    atoms: Atoms,
    game: Option<Window>,
    next_search: Instant,
    /// What had the keyboard before we took it.
    focus_before: Option<Window>,
}

impl X11 {
    pub fn connect() -> Option<Self> {
        let (connection, screen) = x11rb::connect(None).ok()?;
        let atoms = Atoms::new(&connection).ok()?.reply().ok()?;
        Some(Self {
            root: connection.setup().roots[screen].root,
            connection,
            atoms,
            game: None,
            next_search: Instant::now(),
            focus_before: None,
        })
    }

    /// `editing` tells that the keyboard is ours, so that no window seems active.
    pub fn game(&mut self, editing: bool) -> Game {
        let now = Instant::now();
        if self.game.is_none() && now >= self.next_search {
            self.next_search = now + SEARCH_EVERY;
            self.game = self.find().unwrap_or_default();
        }
        let Some(game) = self.game else {
            return Game::Missing;
        };
        self.look_at(game, editing).unwrap_or_else(|_| {
            // It was closed.
            self.game = None;
            Game::Missing
        })
    }

    fn look_at(&self, game: Window, editing: bool) -> Result<Game> {
        let map_state = self
            .connection
            .get_window_attributes(game)?
            .reply()?
            .map_state;
        let is_active = match self.active()? {
            // No window manager says anything.
            None => true,
            Some(0) => editing,
            Some(active) => active == game,
        };
        if map_state != MapState::VIEWABLE || !is_active {
            return Ok(Game::Behind);
        }
        let size = self.connection.get_geometry(game)?.reply()?;
        let corner = self
            .connection
            .translate_coordinates(game, self.root, 0, 0)?
            .reply()?;
        Ok(Game::Front {
            area: Area {
                x: corner.dst_x.into(),
                y: corner.dst_y.into(),
                width: size.width.into(),
                height: size.height.into(),
            },
            // The desktop draws full screen windows like the others.
            exclusive: false,
        })
    }

    fn active(&self) -> Result<Option<Window>> {
        let windows = self.windows_in(self.root, self.atoms._NET_ACTIVE_WINDOW)?;
        Ok(windows.first().copied())
    }

    fn find(&self) -> Result<Option<Window>> {
        for window in self.windows_in(self.root, self.atoms._NET_CLIENT_LIST)? {
            // A window that closes in between is not the one we want.
            if self.is_game(window).unwrap_or(false) {
                return Ok(Some(window));
            }
        }
        Ok(None)
    }

    fn is_game(&self, window: Window) -> Result<bool> {
        let class = self
            .text(window, AtomEnum::WM_CLASS.into())?
            .to_ascii_lowercase();
        if class.split('\0').any(|part| CLASSES.contains(&part)) {
            return Ok(true);
        }
        let mut title = self.text(window, self.atoms._NET_WM_NAME)?;
        if title.is_empty() {
            title = self.text(window, AtomEnum::WM_NAME.into())?;
        }
        Ok(title.starts_with(TITLE))
    }

    fn windows_in(&self, window: Window, property: Atom) -> Result<Vec<Window>> {
        let reply = self
            .connection
            .get_property(false, window, property, AtomEnum::WINDOW, 0, 4096)?
            .reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    fn text(&self, window: Window, property: Atom) -> Result<String> {
        let reply = self
            .connection
            .get_property(false, window, property, AtomEnum::ANY, 0, 256)?
            .reply()?;
        Ok(String::from_utf8_lossy(&reply.value).into_owned())
    }

    /// Puts our window back on top if the game went above it, which it does when
    /// it goes full screen or receives a click.
    pub fn raise(&self, window: Window) {
        let _ = self.try_raise(window);
    }

    fn try_raise(&self, window: Window) -> Result<()> {
        let Some(mut game) = self.game else {
            return Ok(());
        };
        // Window managers put windows in a frame, and only frames are stacked.
        let stack = loop {
            let tree = self.connection.query_tree(game)?.reply()?;
            if tree.parent == self.root || tree.parent == 0 {
                break self.connection.query_tree(self.root)?.reply()?.children;
            }
            game = tree.parent;
        };
        let height = |wanted| stack.iter().position(|window| *window == wanted);
        if height(game) > height(window) {
            let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
            self.connection.configure_window(window, &above)?;
            self.connection.flush()?;
        }
        Ok(())
    }

    /// Window managers ignore our window, so they never give it the keyboard.
    pub fn take_keyboard(&mut self, window: Window) {
        let take = || -> Result<Window> {
            let before = self.connection.get_input_focus()?.reply()?.focus;
            self.focus(window)?;
            Ok(before)
        };
        self.focus_before = take().ok();
    }

    /// Does nothing if the user already went to another window.
    pub fn give_keyboard_back(&mut self, window: Window) {
        let Some(before) = self.focus_before.take() else {
            return;
        };
        let has_focus = || -> Result<bool> {
            let focus = self.connection.get_input_focus()?.reply()?.focus;
            Ok(focus == window)
        };
        if has_focus().unwrap_or(false) {
            let _ = self.focus(before);
        }
    }

    fn focus(&self, window: Window) -> Result<()> {
        self.connection
            .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)?
            .check()?;
        Ok(())
    }
}
