//! What the catalogue offers: the releases that were reviewed, and those that
//! must no longer run.
//!
//! The index is read by every version of the app, so its fields never change
//! meaning. Unknown ones are ignored.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};

use bakingcore_api::{
    manifest::{Logic, Manifest, Use},
    names::{ContractId, ContractVersion, Name},
};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{archive::Archive, hex};

/// Raised when apps can no longer understand the index.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub format: u32,
    /// Grows each time the index is published, so that an app never goes back to
    /// an older one, which could miss a revocation.
    pub number: u64,
    pub plugins: BTreeMap<Name, Entry>,
    #[serde(default)]
    pub revoked: Vec<Revocation>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            format: FORMAT,
            number: 0,
            plugins: BTreeMap::new(),
            revoked: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Where the source code is.
    pub repository: String,
    /// The folder of the plugin in the repository, if it is not the root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Its picture in the list, as a [`Cover`](crate::cover::Cover).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<PackageFile>,
    pub releases: Vec<Release>,
}

/// A version that was reviewed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: Version,
    /// The exact source code that was reviewed.
    pub commit: String,
    /// Seconds since 1970.
    pub published: u64,
    pub package: PackageFile,
    /// Its README and pictures, as a [`Presentation`](crate::presentation::Presentation).
    /// Absent from what was published before they were shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<PackageFile>,
    /// Version of the plugin API it needs.
    pub api: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub author: String,
    pub license: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub access: BTreeMap<String, String>,
    /// It has a program of its own, and not only pages.
    #[serde(default)]
    pub process: bool,
    /// Where it runs, among `windows`, `linux` and `macos`. Everywhere if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub systems: Option<BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub uses: BTreeMap<Name, Use>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<Provided>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageFile {
    /// Relative to the address of the index, or complete.
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provided {
    pub name: Name,
    pub version: ContractVersion,
}

impl PackageFile {
    pub fn new(url: String, bytes: &[u8]) -> Self {
        Self {
            url,
            size: bytes.len() as u64,
            sha256: digest(bytes),
        }
    }
}

impl Provided {
    pub fn id(&self) -> ContractId {
        ContractId {
            name: self.name.clone(),
            major: self.version.major,
        }
    }

    pub fn satisfies(&self, name: &Name, wanted: ContractVersion) -> bool {
        self.name == *name && self.version.satisfies(wanted)
    }
}

/// Versions that apps stop at once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Revocation {
    pub plugin: Name,
    /// Every version if absent, including those to come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versions: Option<BTreeSet<Version>>,
    /// Shown to users.
    pub reason: String,
}

impl Index {
    /// Why a version must not run, if that is the case.
    pub fn revocation(&self, plugin: &Name, version: &Version) -> Option<&Revocation> {
        self.revoked.iter().find(|revoked| {
            let versions = &revoked.versions;
            revoked.plugin == *plugin && versions.as_ref().is_none_or(|v| v.contains(version))
        })
    }

    /// The newest release for an app that offers these versions of the plugin API.
    pub fn best(&self, plugin: &Name, api: RangeInclusive<u32>, system: &str) -> Option<&Release> {
        let releases = &self.plugins.get(plugin)?.releases;
        releases
            .iter()
            .filter(|release| api.contains(&release.api) && release.runs_on(system))
            .filter(|release| self.revocation(plugin, &release.version).is_none())
            .max_by(|a, b| a.version.cmp(&b.version))
    }

    /// The release whose package has this [`digest`].
    pub fn release_of(&self, digest: &str) -> Option<(&Name, &Release)> {
        self.plugins.iter().find_map(|(id, entry)| {
            let mut releases = entry.releases.iter();
            Some((id, releases.find(|r| r.package.sha256 == digest)?))
        })
    }
}

/// What the catalogue knows of a release, beyond what its package says.
pub struct Origin {
    pub commit: String,
    pub published: u64,
    pub url: String,
}

impl Release {
    /// `bytes` are those of `archive`.
    pub fn new(archive: &Archive, bytes: &[u8], provides: Vec<Provided>, origin: Origin) -> Self {
        let Manifest {
            version,
            api,
            name,
            description,
            author,
            license,
            access,
            logic,
            uses,
            ..
        } = archive.manifest.clone();
        let systems = match &logic {
            Some(Logic::Executable(programs)) => {
                let programs = [
                    ("windows", &programs.windows),
                    ("linux", &programs.linux),
                    ("macos", &programs.macos),
                ];
                let present = programs.into_iter().filter(|(_, program)| {
                    let program = program.as_ref();
                    program.is_some_and(|program| archive.holds(program.as_str()))
                });
                Some(present.map(|(system, _)| system.to_owned()).collect())
            }
            _ => None,
        };
        Self {
            version,
            commit: origin.commit,
            published: origin.published,
            package: PackageFile::new(origin.url, bytes),
            presentation: None,
            api,
            name,
            description,
            author,
            license,
            access,
            process: logic.is_some(),
            systems,
            uses,
            provides,
        }
    }

    pub fn runs_on(&self, system: &str) -> bool {
        self.systems.as_ref().is_none_or(|s| s.contains(system))
    }
}

/// SHA-256, in hexadecimal.
pub fn digest(bytes: &[u8]) -> String {
    hex::write(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn index() -> Index {
        let release = |version: &str, api: u32, systems: serde_json::Value| {
            json!({
                "version": version, "commit": "c", "published": 1, "api": api,
                "package": { "url": "x", "size": 1, "sha256": digest(version.as_bytes()) },
                "name": "A", "author": "a", "license": "MIT", "systems": systems,
                "added later": true
            })
        };
        let every = json!(null);
        serde_json::from_value(json!({
            "format": 1, "number": 3,
            "plugins": { "t.a": { "repository": "r", "releases": [
                release("1.9.0", 1, every.clone()),
                release("1.10.0", 1, every.clone()),
                release("1.11.0", 1, json!(["windows"])),
                release("1.12.0", 1, every.clone()),
                release("2.0.0", 2, every),
            ] } },
            "revoked": [
                { "plugin": "t.a", "versions": ["1.12.0"], "reason": "broken" },
                { "plugin": "t.b", "reason": "steals" }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn offers_the_newest_release_that_works() {
        let index = index();
        let id = "t.a".parse().unwrap();
        let best = |api, system| index.best(&id, api, system).unwrap().version.to_string();
        assert_eq!(best(1..=1, "linux"), "1.10.0");
        assert_eq!(best(1..=1, "windows"), "1.11.0");
        assert_eq!(best(1..=2, "linux"), "2.0.0");
        assert!(index.best(&id, 3..=3, "linux").is_none());
    }

    #[test]
    fn knows_what_is_revoked_and_what_it_published() {
        let index = index();
        let (a, b) = ("t.a".parse().unwrap(), "t.b".parse().unwrap());
        assert!(index.revocation(&a, &Version::new(1, 10, 0)).is_none());
        assert!(index.revocation(&a, &Version::new(1, 12, 0)).is_some());
        assert!(index.revocation(&b, &Version::new(7, 0, 0)).is_some());
        assert_eq!(index.release_of(&digest(b"1.9.0")).unwrap().0, &a);
        assert!(index.release_of(&digest(b"changed")).is_none());
    }
}
