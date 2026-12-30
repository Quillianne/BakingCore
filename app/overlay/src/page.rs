//! The web views, and what the pages in them can ask for.

use std::{borrow::Cow, sync::Arc};

use serde::Deserialize;
use serde_json::Value;
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{
    NewWindowResponse, WebContext, WebView, WebViewBuilder,
    http::{Response, StatusCode, header::CONTENT_TYPE},
};

use crate::window::{Menu, Signal};

/// What a page sends to give the hand back to the game.
const DONE: &str = "done";
/// Where the files of the menu are, for its page.
const FILES: &str = "baking";

/// The page is shown in OBS and in the app too, so it only relies on what every
/// page has: `window.close()` and the Escape key.
///
/// The shortcut is watched here as well because Wayland no longer gives it to
/// X11 programs once this window has the keyboard.
///
/// The panels in the menu have the keyboard when they are clicked, and only the
/// page around them can talk to the window.
const SCRIPT: &str = r#"(() => {
  const shortcut = SHORTCUT;
  const isMenu = IS_MENU;
  const isTop = window === window.top;
  const done = () => isTop ? window.ipc?.postMessage("done") : window.parent.postMessage("baking:done", "*");
  if (isTop) window.close = done;
  window.addEventListener("message", (event) => {
    if (event.data === "baking:done") done();
  });
  window.addEventListener("keydown", (event) => {
    // Named after the letter written on the key, whatever its place.
    const code = /^[a-z]$/i.test(event.key) ? "Key" + event.key.toUpperCase() : event.code;
    const { ctrlKey, shiftKey, altKey, metaKey } = event;
    const pressed = { code, ctrlKey, shiftKey, altKey, metaKey };
    const isShortcut = shortcut && Object.keys(pressed).every((key) => pressed[key] === shortcut[key]);
    if (isShortcut) event.preventDefault();
    // Escape first closes what a panel opened.
    const leaves = event.key === "Escape" && !event.defaultPrevented &&
      (isTop || (isMenu && !document.querySelector("dialog[open]")));
    if (isShortcut || leaves) done();
  });
})();"#;

/// What the page of the menu asks for.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Asked {
    /// It is there and waits for its content.
    Ready,
    /// Make the scene clickable.
    Edit,
    /// Show another scene, or none.
    Choose { scene: Option<Value> },
}

/// A file of the menu.
pub struct File {
    pub kind: &'static str,
    pub bytes: Cow<'static, [u8]>,
}

pub struct Page {
    view: WebView,
    /// The address asked for, which the browser may show differently.
    current: Option<String>,
    loads: u64,
}

impl Page {
    /// For a scene and its editor.
    pub fn new(
        window: &Window,
        context: &mut WebContext,
        shortcut: Option<&Value>,
        signals: EventLoopProxy<Signal>,
    ) -> wry::Result<Self> {
        let builder = builder(context, shortcut, false)
            .with_ipc_handler(move |request| {
                if request.body() == DONE {
                    let _ = signals.send_event(Signal::Done);
                }
            })
            // Only pages of the app. A page cannot take the window elsewhere.
            .with_navigation_handler(is_of_the_app);
        Self::build(builder, window)
    }

    /// For the menu, which shows panels.
    pub fn of_menu(
        window: &Window,
        context: &mut WebContext,
        shortcut: Option<&Value>,
        signals: EventLoopProxy<Signal>,
        menu: &Arc<Menu>,
    ) -> wry::Result<Self> {
        let files = Arc::clone(menu);
        let links = Arc::clone(menu);
        let own = [
            origin(&menu.address),
            format!("{FILES}://localhost/"),
            // How Windows writes it.
            format!("http://{FILES}.localhost/"),
        ];
        let builder = builder(context, shortcut, true)
            .with_ipc_handler(move |request| {
                let signal = if request.body() == DONE {
                    Signal::Done
                } else if let Ok(asked) = serde_json::from_str(request.body()) {
                    Signal::Asked(asked)
                } else {
                    return;
                };
                let _ = signals.send_event(signal);
            })
            .with_custom_protocol(FILES.into(), move |_, request| {
                answer((files.file)(request.uri().path().trim_start_matches('/')))
            })
            // Links of panels open in the browser, never in a window of ours.
            .with_new_window_req_handler(move |url, _| {
                if is_of_the_web(&url) {
                    let links = Arc::clone(&links);
                    // The system can take a while, and the web view waits here.
                    std::thread::spawn(move || (links.open)(&url));
                }
                NewWindowResponse::Deny
            })
            .with_navigation_handler(move |url| {
                is_of_the_app(url.clone()) || own.iter().any(|own| url.starts_with(own))
            })
            .with_url(&menu.address);
        Self::build(builder, window)
    }

    fn build(builder: WebViewBuilder, window: &Window) -> wry::Result<Self> {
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

    /// Gives the menu its content.
    pub fn offer(&self, content: &Value) {
        let script = format!("window.offer?.({content})");
        if let Err(error) = self.view.evaluate_script(&script) {
            eprintln!("the menu cannot be filled: {error}");
        }
    }

    pub fn focus(&self) {
        let _ = self.view.focus();
    }
}

fn builder<'a>(
    context: &'a mut WebContext,
    shortcut: Option<&Value>,
    is_menu: bool,
) -> WebViewBuilder<'a> {
    let shortcut = shortcut.unwrap_or(&Value::Null).to_string();
    let script = SCRIPT
        .replace("SHORTCUT", &shortcut)
        .replace("IS_MENU", &is_menu.to_string());
    WebViewBuilder::new_with_web_context(context)
        .with_transparent(true)
        .with_focused(false)
        .with_accept_first_mouse(true)
        .with_hotkeys_zoom(false)
        .with_initialization_script_for_main_only(script, !is_menu)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
}

fn is_of_the_app(url: String) -> bool {
    url.starts_with("http://127.0.0.1:") || url.starts_with("about:")
}

/// Other addresses could start programs.
fn is_of_the_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The part of an address that says who gives the page.
fn origin(address: &str) -> String {
    let host = address.find("://").map_or(0, |start| start + 3);
    let end = address[host..]
        .find('/')
        .map_or(address.len(), |end| host + end);
    format!("{}/", &address[..end])
}

fn answer(file: Option<File>) -> Response<Cow<'static, [u8]>> {
    let (status, kind, bytes) = match file {
        Some(file) => (StatusCode::OK, file.kind, file.bytes),
        None => (StatusCode::NOT_FOUND, "text/plain", Cow::default()),
    };
    let mut response = Response::new(bytes);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, wry::http::HeaderValue::from_static(kind));
    headers.insert(
        wry::http::header::CONTENT_SECURITY_POLICY,
        wry::http::HeaderValue::from_static(POLICY),
    );
    response
}

/// The page of the menu only needs its own files, and panels in frames.
const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data:; frame-src http://127.0.0.1:*; object-src 'none'; \
    base-uri 'none'; form-action 'none'";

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

    #[test]
    fn knows_who_gives_a_page() {
        assert_eq!(
            origin("baking://localhost/menu.html"),
            "baking://localhost/"
        );
        assert_eq!(origin("http://localhost:1420"), "http://localhost:1420/");
    }

    #[test]
    fn only_opens_pages_of_the_web() {
        assert!(is_of_the_web("https://example.com/a?b=c"));
        assert!(!is_of_the_web("file:///etc/passwd"));
        assert!(!is_of_the_web("steam://run/1"));
    }

    #[test]
    fn understands_the_menu() {
        let read = |text| serde_json::from_str::<Asked>(text).unwrap();
        assert_eq!(read(r#"{"type":"edit"}"#), Asked::Edit);
        assert_eq!(
            read(r#"{"type":"choose","scene":null}"#),
            Asked::Choose { scene: None }
        );
    }
}
