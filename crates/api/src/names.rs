//! Names that plugins and contracts go by.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidName {
    #[error(
        "a name is written like `author.thing`: lower case letters, digits and dashes, with at least one dot"
    )]
    Name,
    #[error("an item is written like `author.thing@1/item`")]
    Item,
    #[error("a contract version is written like `1.0`")]
    Version,
    #[error("a path must stay inside the plugin and use `/`")]
    Path,
}

macro_rules! text_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(into = "String", try_from = "String")]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> Self {
                name.0
            }
        }

        impl FromStr for $name {
            type Err = InvalidName;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::try_from(text.to_owned())
            }
        }
    };
}

text_type! {
    /// Name of a plugin or of a contract, such as `quillianne.session`.
    ///
    /// It is also the name of a folder, so it only holds characters that every
    /// system accepts.
    Name
}

impl TryFrom<String> for Name {
    type Error = InvalidName;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        // Windows keeps these for devices, whatever follows the dot.
        const RESERVED: [&str; 6] = ["con", "prn", "aux", "nul", "com", "lpt"];
        let word = |part: &str| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        let first = text.split('.').next().unwrap_or_default();
        let device = RESERVED.contains(&first.trim_end_matches(|c: char| c.is_ascii_digit()));
        let valid = text.len() <= 64 && text.contains('.') && text.split('.').all(word) && !device;
        valid.then_some(Self(text)).ok_or(InvalidName::Name)
    }
}

text_type! {
    /// Path of a file inside a plugin, relative to its folder.
    InnerPath
}

impl TryFrom<String> for InnerPath {
    type Error = InvalidName;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let safe =
            |part: &str| !matches!(part, "" | "." | "..") && !part.contains(['\\', ':', '\0']);
        text.split('/')
            .all(safe)
            .then_some(Self(text))
            .ok_or(InvalidName::Path)
    }
}

/// Version of a contract. A higher minor version only adds to the previous one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct ContractVersion {
    pub major: u32,
    pub minor: u32,
}

impl ContractVersion {
    /// Whether something made for `wanted` works with this version.
    pub fn satisfies(self, wanted: Self) -> bool {
        self.major == wanted.major && self.minor >= wanted.minor
    }
}

impl fmt::Display for ContractVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

impl From<ContractVersion> for String {
    fn from(version: ContractVersion) -> Self {
        version.to_string()
    }
}

impl TryFrom<String> for ContractVersion {
    type Error = InvalidName;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let parts = text.split_once('.');
        parts
            .and_then(|(major, minor)| {
                Some(Self {
                    major: major.parse().ok()?,
                    minor: minor.parse().ok()?,
                })
            })
            .ok_or(InvalidName::Version)
    }
}

/// A contract and its major version, such as `quillianne.session@1`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContractId {
    pub name: Name,
    pub major: u32,
}

impl fmt::Display for ContractId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.name, self.major)
    }
}

/// Something a contract describes, such as `quillianne.session@1/current`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct ItemId {
    pub contract: ContractId,
    pub item: String,
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.contract, self.item)
    }
}

impl From<ItemId> for String {
    fn from(id: ItemId) -> Self {
        id.to_string()
    }
}

impl TryFrom<String> for ItemId {
    type Error = InvalidName;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let parse = || {
            let (contract, item) = text.split_once('/')?;
            let (name, major) = contract.split_once('@')?;
            is_item(item).then_some(())?;
            Some(Self {
                contract: ContractId {
                    name: name.parse().ok()?,
                    major: major.parse().ok()?,
                },
                item: item.to_owned(),
            })
        };
        parse().ok_or(InvalidName::Item)
    }
}

impl FromStr for ItemId {
    type Err = InvalidName;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}

/// Items and pages are named like variables: `current`, `resetSession`.
pub fn is_item(text: &str) -> bool {
    text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_names() {
        for good in ["quillianne.session", "a.b.c-2"] {
            assert!(good.parse::<Name>().is_ok(), "{good}");
        }
        for bad in [
            "session",
            "Quillianne.session",
            "a..b",
            ".a",
            "a.",
            "a/b.c",
            "../a.b",
            "con.a",
            "com1.a",
            "a.-b",
            "",
        ] {
            assert!(bad.parse::<Name>().is_err(), "{bad}");
        }
    }

    #[test]
    fn keeps_paths_inside_the_plugin() {
        assert!("web/index.html".parse::<InnerPath>().is_ok());
        for bad in [
            "/etc/passwd",
            "../x",
            "a/../../x",
            "C:/x",
            "a\\b",
            "",
            "a//b",
        ] {
            assert!(bad.parse::<InnerPath>().is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_items_and_versions() {
        let item: ItemId = "quillianne.session@2/current".parse().unwrap();
        assert_eq!(item.contract.major, 2);
        assert_eq!(item.to_string(), "quillianne.session@2/current");
        assert!("quillianne.session/current".parse::<ItemId>().is_err());

        let version = |text: &str| ContractVersion::try_from(text.to_owned()).unwrap();
        assert!(version("1.3").satisfies(version("1.2")));
        assert!(!version("1.1").satisfies(version("1.2")));
        assert!(!version("2.0").satisfies(version("1.2")));
    }
}
