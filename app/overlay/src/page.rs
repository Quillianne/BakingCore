//! The web view, and what the page in it can ask for.

use std::path::Path;

use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

use crate::window::Signal;

/// What a page sends to give the hand back to the game.
const DONE: &str = "done";

/// The page is shown in OBS and in the app too, so it only relies on what every
/// page has: `window.close()` and the Escape key.
///
/// The shortcut is watched here as well because Wayland no longer gives it to
/// X11 programs once this window has the keyboard.
const SCRIPT: &str = r#"(() => {
  const shortcut = SHORTCUT;
  const done = () => window.ipc?.postMessage("done");
  if (window === window.top) window.close = done;
  window.addEventListener("keydown", (event) => {
    // Named after the letter written on the key, whatever its place.
    const code = /^[a-z]$/i.test(event.key) ? "Key" + event.key.toUpperCase() : event.code;
    const { ctrlKey, shiftKey, altKey, metaKey } = event;
    const pressed = { code, ctrlKey, shiftKey, altKey, metaKey };
    const isShortcut = shortcut && Object.keys(pressed).every((key) => pressed[key] === shortcut[key]);
    if (isShortcut) event.preventDefault();
    if (isShortcut || (event.key === "Escape" && !event.defaultPrevented && window === window.top)) done();
  });
})();"#;

pub struct Page {
    view: WebView,
    /// The view needs it to stay alive.
    _context: WebContext,
    /// The address asked for, which the browser may show differently.
    current: Option<String>,
    loads: u64,
}

impl Page {
    pub fn new(
        window: &Window,
        data_folder: &Path,
        shortcut: Option<serde_json::Value>,
        signals: EventLoopProxy<Signal>,
    ) -> wry::Result<Self> {
        let mut context = WebContext::new(Some(data_folder.into()));
        let shortcut = shortcut.unwrap_or_default().to_string();
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_transparent(true)
            .with_focused(false)
            .with_accept_first_mouse(true)
            .with_hotkeys_zoom(false)
            .with_initialization_script(SCRIPT.replace("SHORTCUT", &shortcut))
            .with_ipc_handler(move |request| {
                if request.body() == DONE {
                    let _ = signals.send_event(Signal::Done);
                }
            })
            // Only pages of the app. A page cannot take the window elsewhere.
            .with_navigation_handler(|url| {
                url.starts_with("http://127.0.0.1:") || url.starts_with("about:")
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny);

        #[cfg(target_os = "linux")]
        let view = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            builder.build_gtk(window.gtk_window())?
        };
        #[cfg(not(target_os = "linux"))]
        let view = builder.build(window)?;

        Ok(Self {
            view,
            _context: context,
            current: None,
            loads: 0,
        })
    }

    /// Goes to a page, unless it is already there.
    pub fn show(&mut self, url: &str) {
        if self.current.as_deref() == Some(url) {
            return;
        }
        self.loads += 1;
        if let Err(error) = self.view.load_url(&with_number(url, self.loads)) {
            eprintln!("the page cannot be loaded: {error}");
        }
        self.current = Some(url.into());
    }

    pub fn focus(&self) {
        let _ = self.view.focus();
    }
}

/// Two addresses that only differ after `#`, by their token for example, are the
/// same page for a browser, which would not load it again.
fn with_number(url: &str, number: u64) -> String {
    let (page, fragment) = match url.split_once('#') {
        Some((page, fragment)) => (page, format!("#{fragment}")),
        None => (url, String::new()),
    };
    let separator = if page.contains('?') { '&' } else { '?' };
    format!("{page}{separator}load={number}{fragment}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_an_address_before_its_token() {
        assert_eq!(
            with_number("http://127.0.0.1:1/a.html#token=x", 2),
            "http://127.0.0.1:1/a.html?load=2#token=x"
        );
        assert_eq!(with_number("/a?b=c", 3), "/a?b=c&load=3");
    }
}
