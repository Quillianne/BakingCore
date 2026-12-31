//! The game does not run on macOS. The window covers the screen instead, to try
//! overlays with a simulated match.

use tao::{
    dpi::PhysicalPosition,
    event_loop::EventLoop,
    platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS},
    window::{Window, WindowBuilder},
};

use crate::place::{Game, Target};

pub fn prepare() {}

/// Without an icon in the Dock.
pub fn set_up<T>(event_loop: &mut EventLoop<T>) {
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
}

pub fn builder() -> WindowBuilder {
    super::common_builder()
        .with_decorations(false)
        .with_has_shadow(false)
        .with_always_on_top(true)
        .with_visible_on_all_workspaces(true)
}

pub struct Desktop;

impl Desktop {
    pub fn new() -> Self {
        Self
    }

    pub fn adopt(&self, _: &Window) {}

    pub fn game(&mut self, _editing: bool) -> Game {
        Game::Missing
    }

    pub fn place(&mut self, window: &Window, _: Target) {
        if let Some(monitor) = window.primary_monitor() {
            window.set_outer_position(monitor.position());
            window.set_inner_size(monitor.size());
        } else {
            window.set_outer_position(PhysicalPosition::new(0, 0));
        }
    }

    pub fn set_visible(&self, window: &Window, visible: bool) {
        window.set_visible(visible);
    }

    /// Puts one of our windows above the others.
    pub fn raise(&self, window: &Window) {
        window.set_focus();
    }

    pub fn keep(&mut self, _: &Window, _: Target) {}

    pub fn set_editing(&mut self, window: &Window, on: bool) {
        if let Err(error) = window.set_ignore_cursor_events(!on) {
            eprintln!("clicks cannot be let through: {error}");
        }
        if on {
            window.set_focus();
        }
    }
}
