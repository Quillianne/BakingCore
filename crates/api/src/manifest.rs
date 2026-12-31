//! `baking.json`, which describes a plugin, and the contracts it provides.

use std::{collections::BTreeMap, ops::RangeInclusive};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::keys::Keys;
use crate::names::{ContractId, ContractVersion, InnerPath, ItemId, Name, is_item};
use crate::text::Text;

/// File at the root of every plugin.
pub const MANIFEST_FILE: &str = "baking.json";
/// The name that BakingCore goes by among the plugins, as the provider of its own
/// contracts. No plugin can take it.
pub const CORE_NAME: &str = "baking.core";
/// The newest version of the plugin API that this version of BakingCore offers.
///
/// Raised when plugins can use something that older apps refuse or do not have:
/// those apps then keep the releases made for them.
///
/// 2. Functions for the plugins of other PCs. The replays leave the core.
/// 3. Pages of settings.
pub const API_VERSION: u32 = 3;
/// The first one with [`PageKind::Settings`].
const SETTINGS_SINCE: u32 = 3;
/// Every version of the plugin API that it can run.
pub const API_VERSIONS: RangeInclusive<u32> = 1..=API_VERSION;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub id: Name,
    /// Shown to users.
    pub name: String,
    pub version: semver::Version,
    /// The plugin API it was made for, one of [`API_VERSIONS`].
    pub api: u32,
    #[serde(default)]
    pub description: String,
    pub author: String,
    /// SPDX identifier, such as `MIT`.
    pub license: String,
    /// What the plugin uses on the computer, and why. This informs the user and
    /// blocks nothing: `{ "network": "Reads the MMR from example.com" }`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub access: BTreeMap<String, String>,
    /// A plugin with only pages or extensions needs no process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logic: Option<Logic>,
    /// The only folder that pages can load files from.
    #[serde(default = "default_web")]
    pub web: InnerPath,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pages: BTreeMap<String, Page>,
    /// Shortcuts that work whichever window is in front. The user can change
    /// their keys in the app.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<String, Shortcut>,
    /// Contract files this plugin fulfils.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<InnerPath>,
    /// Contracts this plugin relies on.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub uses: BTreeMap<Name, Use>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extends: Vec<Extension>,
    /// Other files and folders to put in the package, such as sounds that the
    /// process plays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<InnerPath>,
    /// Compiled files kept with the source code, and why. A reviewer cannot read
    /// them, so the catalogue refuses those that are not explained here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub compiled: BTreeMap<InnerPath, String>,
}

fn default_web() -> InnerPath {
    // A constant that is known to be valid.
    "web".parse().unwrap_or_else(|_| unreachable!())
}

/// The process that runs the plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Logic {
    /// A JavaScript file, run by the Node.js that comes with the app.
    Node(InnerPath),
    /// One program per system.
    Executable(Executables),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Executables {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<InnerPath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linux: Option<InnerPath>,
    /// Only useful to develop.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub macos: Option<InnerPath>,
}

impl Executables {
    /// The program for the system this code runs on.
    pub fn current(&self) -> Option<&InnerPath> {
        match std::env::consts::OS {
            "windows" => self.windows.as_ref(),
            "macos" => self.macos.as_ref(),
            _ => self.linux.as_ref(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Page {
    pub kind: PageKind,
    pub title: Text,
    /// Relative to the `web` folder.
    pub file: InnerPath,
    /// For a scene: the panel that edits it, in the app and above the game. The
    /// address of that panel gets `edit=<page>&variant=<id>` in the app, or
    /// `create=<page>` for a new scene, and `inGame=<page>&variant=<id>` above
    /// the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// For a scene that shows nothing until the user makes variants of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_variants: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageKind {
    /// Shown inside the app.
    Panel,
    /// A panel that the app shows among its own settings, rather than in its menu.
    Settings,
    /// Shown in OBS or above the game. Its address may leak on stream, so it
    /// can read data but do very little else.
    Scene,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Shortcut {
    /// Shown to users.
    pub title: Text,
    /// Keys to begin with. The user has to choose some if there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Keys>,
}

/// Written `"1.0"`, or `{ "version": "1.0", "optional": true }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "UseShape", into = "UseShape")]
pub struct Use {
    /// The lowest version that is enough.
    pub version: ContractVersion,
    /// The plugin also works when nobody provides the contract.
    pub optional: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum UseShape {
    Short(ContractVersion),
    Long {
        version: ContractVersion,
        #[serde(default)]
        optional: bool,
    },
}

impl From<UseShape> for Use {
    fn from(shape: UseShape) -> Self {
        match shape {
            UseShape::Short(version) => Self {
                version,
                optional: false,
            },
            UseShape::Long { version, optional } => Self { version, optional },
        }
    }
}

impl From<Use> for UseShape {
    fn from(used: Use) -> Self {
        if used.optional {
            Self::Long {
                version: used.version,
                optional: true,
            }
        } else {
            Self::Short(used.version)
        }
    }
}

/// An entry added to a place that another plugin opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Extension {
    /// Such as `baking.overlay-editor@1/elements`.
    pub point: ItemId,
    /// Its shape is set by the contract.
    pub entry: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidManifest {
    #[error("`{0}` is not a valid name for a page, a shortcut or an item")]
    Item(String),
    #[error("`{0}` cannot be empty")]
    Empty(&'static str),
    #[error("`{CORE_NAME}` is the name of BakingCore itself")]
    Reserved,
    #[error("the editor of the page `{0}` must be a panel, and only a scene can have one")]
    Editor(String),
    #[error("the page `{0}` is not a scene, so it cannot have variants")]
    Variants(String),
    #[error(
        "a plugin has one page of settings at most, and needs `\"api\": {SETTINGS_SINCE}` for it"
    )]
    Settings,
    #[error(
        "it was made for version {0} of the plugin API, and this app goes up to version {API_VERSION}"
    )]
    Api(u32),
}

impl PageKind {
    /// Whether a page of this kind can be opened as `other`. The settings are a
    /// panel, with the same rights.
    pub fn is(self, other: Self) -> bool {
        self == other || (self == Self::Settings && other == Self::Panel)
    }
}

impl Manifest {
    /// Checks what the types alone do not.
    pub fn validate(&self) -> Result<(), InvalidManifest> {
        if !API_VERSIONS.contains(&self.api) {
            return Err(InvalidManifest::Api(self.api));
        }
        if self.id.as_str() == CORE_NAME {
            return Err(InvalidManifest::Reserved);
        }
        for (field, value) in [
            ("name", &self.name),
            ("author", &self.author),
            ("license", &self.license),
        ] {
            if value.trim().is_empty() {
                return Err(InvalidManifest::Empty(field));
            }
        }
        for (name, page) in &self.pages {
            if page.only_variants && page.kind != PageKind::Scene {
                return Err(InvalidManifest::Variants(name.clone()));
            }
            let Some(editor) = &page.editor else { continue };
            let is_panel = |page: &Page| page.kind == PageKind::Panel;
            if page.kind != PageKind::Scene || !self.pages.get(editor).is_some_and(is_panel) {
                return Err(InvalidManifest::Editor(name.clone()));
            }
        }
        let settings = self.pages.values();
        let settings = settings.filter(|page| page.kind == PageKind::Settings);
        let most = usize::from(self.api >= SETTINGS_SINCE);
        if settings.count() > most {
            return Err(InvalidManifest::Settings);
        }
        check_items(self.shortcuts.keys())?;
        check_items(self.pages.keys())
    }
}

/// What a plugin offers to others, whoever provides it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Contract {
    pub name: Name,
    pub version: ContractVersion,
    #[serde(default)]
    pub description: String,
    /// Values that are published, each with its JSON Schema.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub functions: BTreeMap<String, Function>,
    /// Places where other plugins add entries, each with the JSON Schema of an
    /// entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub points: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Function {
    #[serde(default)]
    pub description: String,
    /// JSON Schema of what it receives. Anything is accepted if absent.
    #[serde(default = "anything")]
    pub input: Value,
    /// JSON Schema of what it returns.
    #[serde(default = "anything")]
    pub output: Value,
    /// Scenes can call it too. Their address may leak on stream, so this must
    /// only be set on functions that are harmless in the hands of a stranger.
    #[serde(default)]
    pub scene: bool,
    /// The plugins of linked PCs can call it too, if the user of this one lets
    /// them.
    #[serde(default)]
    pub remote: bool,
}

fn anything() -> Value {
    Value::Bool(true)
}

impl Contract {
    pub fn id(&self) -> ContractId {
        ContractId {
            name: self.name.clone(),
            major: self.version.major,
        }
    }

    pub fn validate(&self) -> Result<(), InvalidManifest> {
        check_items(self.data.keys())?;
        check_items(self.functions.keys())?;
        check_items(self.points.keys())
    }
}

fn check_items<'a>(mut names: impl Iterator<Item = &'a String>) -> Result<(), InvalidManifest> {
    match names.find(|name| !is_item(name)) {
        Some(name) => Err(InvalidManifest::Item(name.clone())),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(changes: Value) -> Result<Manifest, serde_json::Error> {
        let mut base = json!({
            "id": "quillianne.session", "name": "Session", "version": "1.0.0",
            "api": 1, "author": "Quillianne", "license": "MIT"
        });
        if let (Value::Object(base), Value::Object(changes)) = (&mut base, changes) {
            base.extend(changes);
        }
        serde_json::from_value(base)
    }

    #[test]
    fn reads_a_full_manifest() {
        let manifest = manifest(json!({
            "logic": { "node": "dist/main.js" },
            "pages": { "main": { "kind": "scene", "title": "Main", "file": "main.html" } },
            "provides": ["contracts/session.json"],
            "uses": { "a.b": "1.2", "c.d": { "version": "2.0", "optional": true } },
            "extends": [{ "point": "baking.overlay-editor@1/elements", "entry": { "id": "x" } }],
            "files": ["sounds"],
            "compiled": { "vendor/sdk.tgz": "Not on npm yet" }
        }))
        .unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.web.as_str(), "web");
        assert!(manifest.uses[&"c.d".parse().unwrap()].optional);
        let written = serde_json::to_value(&manifest).unwrap();
        assert_eq!(written["uses"]["a.b"], "1.2");
        assert_eq!(
            serde_json::from_value::<Manifest>(written).unwrap(),
            manifest
        );
    }

    #[test]
    fn refuses_mistakes() {
        assert!(manifest(json!({ "pagse": {} })).is_err());
        assert!(manifest(json!({ "logic": { "node": "../main.js" } })).is_err());
        for api in API_VERSIONS {
            assert_eq!(manifest(json!({ "api": api })).unwrap().validate(), Ok(()));
        }
        for api in [0, API_VERSION + 1] {
            assert_eq!(
                manifest(json!({ "api": api })).unwrap().validate(),
                Err(InvalidManifest::Api(api))
            );
        }
        let page = json!({ "kind": "panel", "title": "", "file": "a.html" });
        assert!(
            manifest(json!({ "pages": { "a b": page } }))
                .unwrap()
                .validate()
                .is_err()
        );
    }

    #[test]
    fn nobody_takes_the_name_of_the_app() {
        let check = |id: &str| manifest(json!({ "id": id })).unwrap().validate();
        assert_eq!(check("baking.core"), Err(InvalidManifest::Reserved));
        assert_eq!(check("baking.cores"), Ok(()));
    }

    #[test]
    fn a_shortcut_starts_with_keys_that_are_free() {
        let read = |keys: &str| {
            manifest(json!({ "shortcuts": { "pause": { "title": "Pause", "default": keys } } }))
        };
        assert_eq!(read("F8").unwrap().validate(), Ok(()));
        assert!(read("KeyP").is_err());
        let unnamed = json!({ "shortcuts": { "a b": { "title": "A" } } });
        assert!(manifest(unnamed).unwrap().validate().is_err());
    }

    #[test]
    fn only_a_scene_has_an_editor_and_it_is_a_panel() {
        let check = |kind: &str, editor: &str| {
            let pages = json!({
                "main": { "kind": kind, "title": "Main", "file": "a.html", "editor": editor },
                "edit": { "kind": "panel", "title": "Edit", "file": "b.html" },
                "other": { "kind": "scene", "title": "Other", "file": "c.html" },
            });
            manifest(json!({ "pages": pages })).unwrap().validate()
        };
        assert_eq!(check("scene", "edit"), Ok(()));
        let refused = Err(InvalidManifest::Editor("main".into()));
        assert_eq!(check("scene", "other"), refused);
        assert_eq!(check("scene", "absent"), refused);
        assert_eq!(check("panel", "edit"), refused);
    }

    #[test]
    fn has_one_page_of_settings_since_version_3() {
        let check = |api: u32, count: usize| {
            let page = json!({ "kind": "settings", "title": "Settings", "file": "a.html" });
            let pages: BTreeMap<_, _> = (0..count).map(|n| (format!("page{n}"), &page)).collect();
            manifest(json!({ "api": api, "pages": pages }))
                .unwrap()
                .validate()
        };
        assert_eq!(check(3, 1), Ok(()));
        assert_eq!(check(3, 2), Err(InvalidManifest::Settings));
        assert_eq!(check(2, 1), Err(InvalidManifest::Settings));
    }

    #[test]
    fn only_a_scene_has_variants() {
        let check = |kind: &str| {
            let page =
                json!({ "kind": kind, "title": "Main", "file": "a.html", "onlyVariants": true });
            manifest(json!({ "pages": { "main": page } }))
                .unwrap()
                .validate()
        };
        assert_eq!(check("scene"), Ok(()));
        assert_eq!(
            check("panel"),
            Err(InvalidManifest::Variants("main".into()))
        );
    }
}
