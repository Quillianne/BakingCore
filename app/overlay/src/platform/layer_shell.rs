//! The layer-shell protocol of Wayland, through the library `gtk-layer-shell`.
//!
//! The library is looked for when the window opens. Without it the window goes
//! through XWayland, so the app runs on systems that do not have it.

#![allow(unsafe_code)]

use std::ffi::c_int;

use gtk::{ffi::GtkWindow, glib::translate::ToGlibPtr};
use libloading::{Library, Symbol};

const LIBRARY: &str = "libgtk-layer-shell.so.0";
const LAYER_OVERLAY: c_int = 3;
const EDGES: [c_int; 4] = [0, 1, 2, 3];
/// Cover panels and docks too.
const IGNORE_OTHERS: c_int = -1;
const KEYBOARD_NONE: c_int = 0;
const KEYBOARD_EXCLUSIVE: c_int = 1;

pub struct LayerShell {
    /// Never unloaded: it changes how GTK handles windows for good.
    library: &'static Library,
}

impl LayerShell {
    /// `None` if the library is not there or the desktop does not support it.
    /// GTK must have started.
    pub fn new() -> Option<Self> {
        // SAFETY: the library does nothing by itself when it is loaded.
        let library = unsafe { Library::new(LIBRARY) }.ok()?;
        let library: &'static Library = Box::leak(Box::new(library));
        let supported = {
            // SAFETY: this is its type in gtk-layer-shell.h.
            let is_supported: Symbol<unsafe extern "C" fn() -> c_int> =
                unsafe { library.get(b"gtk_layer_is_supported") }.ok()?;
            // SAFETY: GTK has started.
            unsafe { is_supported() != 0 }
        };
        supported.then_some(Self { library })
    }

    /// Puts a window above all others, on a whole screen. Must be called before
    /// the window is realized.
    pub fn cover(&self, window: &gtk::ApplicationWindow) {
        self.call(window, b"gtk_layer_init_for_window", &[]);
        self.call(window, b"gtk_layer_set_layer", &[LAYER_OVERLAY]);
        for edge in EDGES {
            self.call(window, b"gtk_layer_set_anchor", &[edge, 1]);
        }
        self.call(window, b"gtk_layer_set_exclusive_zone", &[IGNORE_OTHERS]);
    }

    pub fn set_keyboard(&self, window: &gtk::ApplicationWindow, on: bool) {
        let mode = if on {
            KEYBOARD_EXCLUSIVE
        } else {
            KEYBOARD_NONE
        };
        self.call(window, b"gtk_layer_set_keyboard_mode", &[mode]);
    }

    pub fn set_monitor(&self, window: &gtk::ApplicationWindow, monitor: &gtk::gdk::Monitor) {
        type SetMonitor = unsafe extern "C" fn(*mut GtkWindow, *mut gtk::gdk::ffi::GdkMonitor);
        // SAFETY: this is its type in gtk-layer-shell.h, and both objects live
        // during the call.
        unsafe {
            if let Ok(function) = self.library.get::<SetMonitor>(b"gtk_layer_set_monitor") {
                function(pointer(window), monitor.to_glib_none().0);
            }
        }
    }

    /// Calls a function that takes a window, then up to two integers.
    fn call(&self, window: &gtk::ApplicationWindow, name: &[u8], values: &[c_int]) {
        type One = unsafe extern "C" fn(*mut GtkWindow);
        type Two = unsafe extern "C" fn(*mut GtkWindow, c_int);
        type Three = unsafe extern "C" fn(*mut GtkWindow, c_int, c_int);
        let window = pointer(window);
        // SAFETY: the number of values given above matches gtk-layer-shell.h, and
        // the window lives during the call.
        let result = unsafe {
            match *values {
                [] => self.library.get::<One>(name).map(|f| f(window)),
                [a] => self.library.get::<Two>(name).map(|f| f(window, a)),
                [a, b, ..] => self.library.get::<Three>(name).map(|f| f(window, a, b)),
            }
        };
        if let Err(error) = result {
            eprintln!("{LIBRARY} is too old: {error}");
        }
    }
}

fn pointer(window: &gtk::ApplicationWindow) -> *mut GtkWindow {
    let window: &gtk::Window = window.as_ref();
    window.to_glib_none().0
}
