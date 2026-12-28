//! Shortcuts that work whichever window is in front: the one that makes the
//! in-game window clickable, and in the process of the app, those of plugins.
//!
//! They are written as in web pages: `Control+Shift+KeyO`.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

/// Whether the system can listen to this shortcut without taking a key that the
/// game or the user needs.
pub fn is_shortcut(text: &str) -> bool {
    parse(text).is_some()
}

/// Whether two shortcuts are the same keys, however they are written.
pub fn is_same_shortcut(one: &str, other: &str) -> bool {
    parse(one).is_some_and(|one| parse(other).is_some_and(|other| one.id() == other.id()))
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
            | Code::F13
            | Code::F14
            | Code::F15
            | Code::F16
            | Code::F17
            | Code::F18
            | Code::F19
            | Code::F20
            | Code::F21
            | Code::F22
            | Code::F23
            | Code::F24
    );
    // Shift alone still types a letter.
    let held = key
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META);
    (is_function || held).then_some(key)
}

/// The shortcuts of a process that listens to several. There can only be one
/// such set, and no [`Shortcut`], in a process.
pub struct Shortcuts {
    /// `None` if the system refused.
    manager: Option<GlobalHotKeyManager>,
    /// What to listen to, by the number of its keys.
    held: Arc<Mutex<HashMap<u32, (HotKey, String)>>>,
}

impl Shortcuts {
    /// Must be created, used and dropped in the main thread, except on Linux.
    /// `action` receives the shortcut that was pressed.
    pub fn new(action: impl Fn(String) + Send + Sync + 'static) -> Self {
        let held = Arc::<Mutex<HashMap<u32, (HotKey, String)>>>::default();
        let known = Arc::clone(&held);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed {
                return;
            }
            let pressed = lock(&known).get(&event.id).map(|(_, text)| text.clone());
            if let Some(text) = pressed {
                action(text);
            }
        }));
        let manager = GlobalHotKeyManager::new()
            .inspect_err(|error| eprintln!("shortcuts cannot be used: {error}"))
            .ok();
        Self { manager, held }
    }

    /// Listens to these shortcuts and to no others. Gives those that work:
    /// another program may already use the rest. On Linux, each change takes up to
    /// 50 ms.
    pub fn replace<'a>(&mut self, wanted: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let Some(manager) = &self.manager else {
            return Vec::new();
        };
        let wanted: HashMap<u32, (HotKey, String)> = wanted
            .into_iter()
            .filter_map(|text| parse(text).map(|key| (key.id(), (key, text.to_owned()))))
            .collect();
        let mut held = lock(&self.held);
        let mut left = None;
        held.retain(|id, (key, _)| {
            let stays = wanted.contains_key(id) || manager.unregister(*key).is_err();
            if !stays {
                left = Some(*key);
            }
            stays
        });
        // On X11, keys are only given back with the next question to the server,
        // and this asks one.
        if cfg!(target_os = "linux")
            && let Some(key) = left
        {
            let _ = manager.unregister(key);
        }
        for (id, (key, text)) in wanted {
            if held.contains_key(&id) || manager.register(key).is_ok() {
                held.insert(id, (key, text));
            }
        }
        held.values().map(|(_, text)| text.clone()).collect()
    }
}

/// The content stays coherent even if a thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
    fn knows_the_same_keys_written_differently() {
        assert!(is_same_shortcut("Control+Shift+KeyO", "Shift+Ctrl+O"));
        assert!(!is_same_shortcut("Control+KeyO", "Control+Shift+KeyO"));
        assert!(!is_same_shortcut("KeyO", "KeyO"));
    }

    /// The manifest of plugins has its own list of keys.
    #[test]
    fn listens_to_all_the_keys_of_plugins() {
        for keys in bakingcore_api::keys::Keys::all() {
            assert!(is_shortcut(keys.as_str()), "{keys}");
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
