//! The keys of a shortcut, written as in web pages: `Control+Shift+KeyO`.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// In the order they are written.
const HELD: [&str; 4] = ["Control", "Alt", "Shift", "Meta"];
/// Other keys that have a name in web pages, apart from letters, digits and
/// function keys.
const OTHERS: [&str; 34] = [
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "Backquote",
    "Backslash",
    "Backspace",
    "BracketLeft",
    "BracketRight",
    "Comma",
    "Delete",
    "End",
    "Enter",
    "Equal",
    "Home",
    "Insert",
    "Minus",
    "NumpadAdd",
    "NumpadDecimal",
    "NumpadDivide",
    "NumpadEnter",
    "NumpadMultiply",
    "NumpadSubtract",
    "PageDown",
    "PageUp",
    "Pause",
    "Period",
    "PrintScreen",
    "Quote",
    "ScrollLock",
    "Semicolon",
    "Slash",
    "Space",
    "Tab",
];

/// Keys to press together. It never takes a key that the game or the user needs:
/// there must be Control, Alt or Meta, or a key from F1 to F24.
///
/// The same keys are always written the same way.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Keys(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a shortcut: use Control, Alt or Meta with another key, such as `Control+Shift+KeyO`, or a key from F1 to F24"
)]
pub struct InvalidKeys(String);

impl Keys {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Every key that a shortcut can use, each held with Control.
    pub fn all() -> impl Iterator<Item = Self> {
        let letters = ('A'..='Z').map(|letter| format!("Key{letter}"));
        let functions = (1..=24).map(|number| format!("F{number}"));
        let numbers = (0..=9).flat_map(|n| [format!("Digit{n}"), format!("Numpad{n}")]);
        let others = OTHERS.map(String::from);
        letters
            .chain(functions)
            .chain(numbers)
            .chain(others)
            .map(|key| Self(format!("Control+{key}")))
    }
}

impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<Keys> for String {
    fn from(keys: Keys) -> Self {
        keys.0
    }
}

impl TryFrom<String> for Keys {
    type Error = InvalidKeys;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        read(&text).ok_or(InvalidKeys(text))
    }
}

impl FromStr for Keys {
    type Err = InvalidKeys;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}

fn read(text: &str) -> Option<Keys> {
    let mut held: Vec<&str> = text.split('+').collect();
    let key = held.pop()?;
    let is_function = numbered(key, "F").is_some_and(|number| (1..=24).contains(&number));
    let letter = key.strip_prefix("Key").map(str::as_bytes);
    let is_known = is_function
        || matches!(letter, Some([b'A'..=b'Z']))
        || ["Digit", "Numpad"]
            .iter()
            .any(|kind| numbered(key, kind).is_some_and(|number| number <= 9))
        || OTHERS.contains(&key);

    let ordered: Vec<&str> = HELD.into_iter().filter(|one| held.contains(one)).collect();
    // Shift alone still types a letter.
    let is_free = is_function || ordered.iter().any(|held| *held != "Shift");
    (is_known && is_free && ordered.len() == held.len())
        .then(|| Keys([&ordered[..], &[key]].concat().join("+")))
}

/// Reads `F12` or `Digit3`, but not `F012`.
fn numbered(key: &str, kind: &str) -> Option<u8> {
    let number = key.strip_prefix(kind)?;
    let read = number.parse::<u8>().ok()?;
    (read.to_string() == number).then_some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_same_keys_the_same_way() {
        let keys: Keys = "Shift+Control+KeyO".parse().unwrap();
        assert_eq!(keys.as_str(), "Control+Shift+KeyO");
        for good in [
            "F8",
            "Shift+F24",
            "Alt+Digit1",
            "Meta+Space",
            "Control+Numpad0",
        ] {
            assert_eq!(good.parse::<Keys>().unwrap().as_str(), good);
        }
    }

    #[test]
    fn reads_all_it_can_write() {
        for keys in Keys::all() {
            assert_eq!(keys.as_str().parse(), Ok(keys.clone()));
        }
    }

    #[test]
    fn leaves_the_keys_of_the_game_alone() {
        for bad in [
            "",
            "KeyO",
            "Shift+KeyO",
            "Space",
            "Control",
            "Control+",
            "Control+What",
            "Control+KeyÉ",
            "Control+Digit10",
            "Control+Control+KeyO",
            "control+KeyO",
            "F0",
            "F25",
            "F08",
        ] {
            assert!(bad.parse::<Keys>().is_err(), "{bad}");
        }
    }
}
