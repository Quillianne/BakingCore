//! The shortcut that makes the window clickable.
//!
//! It is written as in web pages: `Control+Shift+KeyO`.

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

/// Whether the system can listen to this shortcut without taking a key that the
/// game or the user needs.
pub fn is_shortcut(text: &str) -> bool {
    parse(text).is_some()
}

fn parse(text: &str) -> Option<HotKey> {
    let key: HotKey = text.parse().ok()?;
    let is_function = matches!(
        key.key,
        Code::F1
            | Code::F2
            | Code::F3
            | Code::F4
            | Code::F5
            | Code::F6
            | Code::F7
            | Code::F8
            | Code::F9
            | Code::F10
            | Code::F11
            | Code::F12
    );
    // Shift alone still types a letter.
    let held = key
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
    (is_function || held).then_some(key)
}

pub struct Shortcut {
    key: HotKey,
    /// Stops listening once dropped. `None` if the system refused.
    manager: Option<GlobalHotKeyManager>,
}

impl Shortcut {
    /// Must be called from the main thread.
    pub fn listen(text: &str, action: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let key = parse(text)?;
        let manager = GlobalHotKeyManager::new()
            .and_then(|manager| manager.register(key).map(|()| manager))
            .inspect_err(|error| eprintln!("the shortcut {text} cannot be used: {error}"))
            .ok();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.id == key.id() && event.state == HotKeyState::Pressed {
                action();
            }
        }));
        Some(Self { key, manager })
    }

    pub fn works(&self) -> bool {
        self.manager.is_some()
    }

    /// The same shortcut for the script of a page.
    pub fn for_page(&self) -> serde_json::Value {
        let holds = |modifiers| self.key.mods.intersects(modifiers);
        serde_json::json!({
            "code": self.key.key.to_string(),
            "ctrlKey": holds(Modifiers::CONTROL),
            "shiftKey": holds(Modifiers::SHIFT),
            "altKey": holds(Modifiers::ALT),
            "metaKey": holds(Modifiers::META),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_the_keys_of_the_game_alone() {
        for good in ["Control+Shift+KeyO", "Alt+Digit1", "F8", "Shift+F2"] {
            assert!(is_shortcut(good), "{good}");
        }
        for bad in [
            "",
            "KeyO",
            "Shift+KeyO",
            "Space",
            "Control+",
            "Control+What",
        ] {
            assert!(!is_shortcut(bad), "{bad}");
        }
    }

    #[test]
    fn says_to_pages_what_to_watch_for() {
        let shortcut = Shortcut {
            key: parse("Control+Shift+KeyO").unwrap(),
            manager: None,
        };
        let expected = serde_json::json!({
            "code": "KeyO", "ctrlKey": true, "shiftKey": true, "altKey": false, "metaKey": false,
        });
        assert_eq!(shortcut.for_page(), expected);
    }
}
