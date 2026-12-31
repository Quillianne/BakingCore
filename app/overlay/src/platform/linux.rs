//! Linux: layer-shell on Wayland where it exists, X11 everywhere else.

use std::{
    env,
    os::unix::process::CommandExt,
    process::{Command, exit},
};

use gtk::{cairo::Region, gdk, prelude::*};
use tao::{
    event_loop::EventLoop,
    platform::unix::{WindowBuilderExtUnix, WindowExtUnix},
    window::{Window, WindowBuilder},
};

use super::{layer_shell::LayerShell, x11::X11};
use crate::place::{Area, Game, Target};

const BACKEND: &str = "GDK_BACKEND";

/// Chooses between Wayland and X11. This must be done before GTK starts, but only
/// GTK can tell what the desktop supports: if the choice was wrong, the process
/// starts again.
pub fn prepare() {
    if env::var_os("WAYLAND_DISPLAY").is_none() || env::var_os(BACKEND).is_some() {
        return;
    }
    if gtk::init().is_ok() && is_wayland() && LayerShell::new().is_some() {
        return;
    }
    let program = match env::current_exe() {
        Ok(program) => program,
        Err(_) => return,
    };
    let error = Command::new(program)
        .args(env::args_os().skip(1))
        .env(BACKEND, "x11")
        .exec();
    eprintln!("the window cannot start again: {error}");
    exit(1);
}

pub fn set_up<T>(_: &mut EventLoop<T>) {}

pub fn builder() -> WindowBuilder {
    super::common_builder().with_default_vbox(false)
}

fn is_wayland() -> bool {
    gdk::Display::default().is_some_and(|display| display.backend().is_wayland())
}

pub struct Desktop {
    /// `None` when the window goes through X11.
    layer: Option<LayerShell>,
    /// Finds the game. Can be missing on Wayland.
    x11: Option<X11>,
}

impl Desktop {
    pub fn new() -> Self {
        let layer = if is_wayland() {
            LayerShell::new()
        } else {
            None
        };
        Self {
            layer,
            x11: X11::connect(),
        }
    }

    pub fn adopt(&self, window: &Window) {
        let window = window.gtk_window();
        window.set_decorated(false);
        match &self.layer {
            Some(layer) => layer.cover(window),
            // Window managers put full screen games above windows that ask to stay
            // on top, so ours must not go through them.
            None => {
                window.connect_realize(|window| {
                    if let Some(window) = window.window() {
                        window.set_override_redirect(true);
                    }
                });
            }
        }
    }

    pub fn game(&mut self, editing: bool) -> Game {
        let game = self
            .x11
            .as_mut()
            .map_or(Game::Unknown, |x11| x11.game(editing));
        // The game may use Wayland directly, and X11 then knows nothing of it.
        if game == Game::Missing && self.layer.is_some() {
            return Game::Unknown;
        }
        game
    }

    pub fn place(&mut self, window: &Window, target: Target) {
        let window = window.gtk_window();
        if let Some(layer) = &self.layer {
            // Without a choice, the desktop takes the screen in use.
            if let Target::Area(area) = target
                && let Some(monitor) = monitor_of(area)
            {
                layer.set_monitor(window, &monitor);
            }
            return;
        }
        let scale = window.scale_factor().max(1);
        let area = match target {
            Target::Area(area) => gdk::Rectangle::new(
                area.x / scale,
                area.y / scale,
                area.width as i32 / scale,
                area.height as i32 / scale,
            ),
            Target::Screen => match main_monitor() {
                Some(monitor) => monitor.geometry(),
                None => return,
            },
        };
        window.move_(area.x(), area.y());
        window.resize(area.width(), area.height());
    }

    /// At once, unlike what `tao` does: only a window that is there can take the
    /// keyboard.
    pub fn set_visible(&self, window: &Window, visible: bool) {
        let window = window.gtk_window();
        if visible {
            window.show_all();
        } else {
            window.hide();
        }
        window.display().sync();
    }

    /// Puts one of our windows above the others. Layer-shell has no way to ask, so
    /// a scene chosen in the menu is then above it until the menu opens again.
    pub fn raise(&self, window: &Window) {
        if self.layer.is_none()
            && let Some(window) = window.gtk_window().window()
        {
            window.raise();
        }
    }

    /// The game goes above when it fills the screen.
    pub fn keep(&mut self, window: &Window, _: Target) {
        if self.layer.is_none()
            && let Some(x11) = &self.x11
            && let Some(window) = x11_window(window)
        {
            x11.raise(window);
        }
    }

    pub fn set_editing(&mut self, window: &Window, on: bool) {
        let gtk = window.gtk_window();
        // An empty region lets every click through.
        let region = (!on).then(Region::create);
        gtk.input_shape_combine_region(region.as_ref());
        if let Some(layer) = &self.layer {
            layer.set_keyboard(gtk, on);
        } else if let Some(x11) = &mut self.x11
            && let Some(window) = x11_window(window)
        {
            if on {
                x11.take_keyboard(window);
            } else {
                x11.give_keyboard_back(window);
            }
        }
    }
}

fn x11_window(window: &Window) -> Option<u32> {
    let window = window.gtk_window().window()?;
    let window = window.downcast::<gdkx11::X11Window>().ok()?;
    Some(window.xid() as u32)
}

fn main_monitor() -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    display.primary_monitor().or_else(|| display.monitor(0))
}

fn monitor_of(area: Area) -> Option<gdk::Monitor> {
    let (x, y) = area.center();
    gdk::Display::default()?.monitor_at_point(x, y)
}
