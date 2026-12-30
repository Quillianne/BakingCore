//! Decides which plugins can run together.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::Arc,
};

use bakingcore_api::{
    manifest::Logic,
    names::{ContractId, ContractVersion, ItemId, Name},
    rpc::ExtensionEntry,
};

use crate::accounts;
use crate::package::{LoadedContract, Package, mismatch};

/// Why an enabled plugin cannot run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Nobody provides a contract it needs.
    Missing {
        contract: Name,
        wanted: ContractVersion,
    },
    /// Another plugin already provides the same contract.
    Conflict { contract: ContractId, with: Name },
    /// It has no program for this system.
    WrongSystem,
    /// The catalogue asked to stop this version, and says why.
    Revoked { reason: String },
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { contract, wanted } => {
                write!(f, "no active plugin provides {contract} {wanted}")
            }
            Self::Conflict { contract, with } => {
                write!(f, "{with} already provides {contract}")
            }
            Self::WrongSystem => write!(f, "it has no program for this system"),
            Self::Revoked { reason } => write!(f, "the catalogue withdrew it: {reason}"),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Resolution {
    pub(crate) blocked: BTreeMap<Name, Block>,
    pub(crate) providers: BTreeMap<ContractId, (Name, Arc<LoadedContract>)>,
    pub(crate) extensions: BTreeMap<ItemId, Vec<ExtensionEntry>>,
    /// Extensions left out because they do not fit the contract.
    pub(crate) problems: BTreeMap<Name, Vec<String>>,
}

/// `plugins` are the enabled ones, the first having priority on conflicts.
/// `revoked` gives the reason for those that must not run.
pub(crate) fn resolve(plugins: &[Arc<Package>], revoked: &BTreeMap<Name, String>) -> Resolution {
    // Fixed reasons first, then those that come from others being absent. Each
    // turn removes at least one plugin, so this ends.
    let mut missing: BTreeMap<Name, Block> = plugins
        .iter()
        .filter(|plugin| {
            matches!(&plugin.manifest.logic, Some(Logic::Executable(programs)) if programs.current().is_none())
        })
        .map(|plugin| (plugin.manifest.id.clone(), Block::WrongSystem))
        .collect();
    missing.extend(revoked.iter().map(|(plugin, reason)| {
        let reason = reason.clone();
        (plugin.clone(), Block::Revoked { reason })
    }));

    let (providers, conflicts) = loop {
        let candidates = plugins
            .iter()
            .filter(|plugin| !missing.contains_key(&plugin.manifest.id));
        let (providers, conflicts) = providers(candidates.clone());
        let newly_missing: Vec<_> = candidates
            .filter(|plugin| !conflicts.contains_key(&plugin.manifest.id))
            .filter_map(|plugin| Some((plugin.manifest.id.clone(), unmet(plugin, &providers)?)))
            .collect();
        if newly_missing.is_empty() {
            break (providers, conflicts);
        }
        missing.extend(newly_missing);
    };

    let mut resolution = Resolution {
        providers,
        blocked: missing,
        ..Resolution::default()
    };
    resolution.blocked.extend(conflicts);
    for plugin in plugins {
        if !resolution.blocked.contains_key(&plugin.manifest.id) {
            add_extensions(plugin, &mut resolution);
        }
    }
    resolution
}

type Providers = BTreeMap<ContractId, (Name, Arc<LoadedContract>)>;

fn providers<'a>(
    plugins: impl Iterator<Item = &'a Arc<Package>>,
) -> (Providers, BTreeMap<Name, Block>) {
    let own = &accounts::CONTRACT;
    let mut providers =
        Providers::from([(own.contract.id(), (accounts::CORE.clone(), Arc::clone(own)))]);
    let mut conflicts = BTreeMap::new();
    for plugin in plugins {
        let id = &plugin.manifest.id;
        let mut own = BTreeSet::new();
        let conflict = plugin.contracts.iter().find_map(|loaded| {
            let contract = loaded.contract.id();
            let with = match providers.get(&contract) {
                Some((other, _)) => other.clone(),
                None if own.insert(contract.clone()) => return None,
                None => id.clone(),
            };
            Some(Block::Conflict { contract, with })
        });
        if let Some(conflict) = conflict {
            conflicts.insert(id.clone(), conflict);
            continue;
        }
        for loaded in &plugin.contracts {
            providers.insert(loaded.contract.id(), (id.clone(), Arc::clone(loaded)));
        }
    }
    (providers, conflicts)
}

fn unmet(plugin: &Package, providers: &Providers) -> Option<Block> {
    plugin
        .manifest
        .uses
        .iter()
        .filter(|(_, used)| !used.optional)
        .find(|(name, used)| {
            let id = ContractId {
                name: (*name).clone(),
                major: used.version.major,
            };
            !providers
                .get(&id)
                .is_some_and(|(_, found)| found.contract.version.satisfies(used.version))
        })
        .map(|(name, used)| Block::Missing {
            contract: name.clone(),
            wanted: used.version,
        })
}

fn add_extensions(plugin: &Package, resolution: &mut Resolution) {
    let manifest = &plugin.manifest;
    for extension in &manifest.extends {
        // Nobody opened this place: the extension simply waits.
        let Some((_, provider)) = resolution.providers.get(&extension.point.contract) else {
            continue;
        };
        let problem = match provider.points.get(&extension.point.item) {
            None => Some("this contract has no such place".to_owned()),
            Some(schema) => mismatch(schema, &extension.entry),
        };
        if let Some(problem) = problem {
            resolution
                .problems
                .entry(manifest.id.clone())
                .or_default()
                .push(format!("extension of {}: {problem}", extension.point));
            continue;
        }
        resolution
            .extensions
            .entry(extension.point.clone())
            .or_default()
            .push(ExtensionEntry {
                plugin: manifest.id.clone(),
                plugin_name: manifest.name.clone(),
                plugin_version: manifest.version.to_string(),
                // The number makes browsers load the files again after a change.
                base_url: format!("/plugins/{}/~{}/", manifest.id, plugin.load),
                entry: extension.entry.clone(),
            });
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::*;

    fn plugin(id: &str, provides: &[&str], more: Value) -> Arc<Package> {
        let folder = tempfile::tempdir().unwrap();
        let mut manifest = json!({
            "id": id, "name": id, "version": "1.0.0", "api": 1, "author": "a", "license": "MIT",
            "provides": provides.iter().map(|c| format!("{}.json", c.replace(' ', "_"))).collect::<Vec<_>>()
        });
        if let (Some(manifest), Value::Object(more)) = (manifest.as_object_mut(), more) {
            manifest.extend(more);
        }
        fs::write(folder.path().join("baking.json"), manifest.to_string()).unwrap();
        for contract in provides {
            let (name, version) = contract.split_once(' ').unwrap();
            let content = json!({
                "name": name, "version": version,
                "points": { "elements": { "type": "object", "required": ["id"] } }
            });
            let file = format!("{}.json", contract.replace(' ', "_"));
            fs::write(folder.path().join(file), content.to_string()).unwrap();
        }
        Arc::new(Package::load(folder.path()).unwrap())
    }

    fn resolve_all(plugins: &[Arc<Package>]) -> Resolution {
        resolve(plugins, &BTreeMap::new())
    }

    fn name(text: &str) -> Name {
        text.parse().unwrap()
    }

    #[test]
    fn a_missing_contract_blocks_those_who_need_it_in_turn() {
        let plugins = [
            plugin("t.last", &[], json!({ "uses": { "c.middle": "1.0" } })),
            plugin(
                "t.middle",
                &["c.middle 1.0"],
                json!({ "uses": { "c.first": "1.2" } }),
            ),
            plugin("t.first", &["c.first 1.1"], json!({})),
            plugin(
                "t.relaxed",
                &[],
                json!({ "uses": { "c.none": { "version": "1.0", "optional": true } } }),
            ),
        ];
        let blocked = resolve_all(&plugins).blocked;
        assert_eq!(
            blocked.keys().map(Name::as_str).collect::<Vec<_>>(),
            ["t.last", "t.middle"]
        );
        let updated = plugin("t.first", &["c.first 1.2"], json!({}));
        let plugins = [plugins[0].clone(), plugins[1].clone(), updated];
        assert!(resolve_all(&plugins).blocked.is_empty());
    }

    #[test]
    fn the_first_provider_wins_and_majors_live_together() {
        let plugins = [
            plugin("t.a", &["c.x 1.0", "c.x 2.0"], json!({})),
            plugin("t.b", &["c.x 1.5"], json!({})),
        ];
        let resolution = resolve_all(&plugins);
        // With the one of BakingCore.
        assert_eq!(resolution.providers.len(), 3);
        assert!(matches!(
            &resolution.blocked[&name("t.b")],
            Block::Conflict { with, .. } if *with == name("t.a")
        ));
    }

    #[test]
    fn nobody_provides_a_contract_of_the_app() {
        let plugins = [
            plugin("t.a", &["baking.accounts 1.0"], json!({})),
            plugin("t.b", &[], json!({ "uses": { "baking.accounts": "1.0" } })),
        ];
        let blocked = resolve_all(&plugins).blocked;
        assert_eq!(blocked.keys().collect::<Vec<_>>(), [&name("t.a")]);
    }

    #[test]
    fn plugins_that_need_each_other_can_run() {
        let plugins = [
            plugin("t.a", &["c.a 1.0"], json!({ "uses": { "c.b": "1.0" } })),
            plugin("t.b", &["c.b 1.0"], json!({ "uses": { "c.a": "1.0" } })),
        ];
        assert!(resolve_all(&plugins).blocked.is_empty());
    }

    #[test]
    fn keeps_only_extensions_that_fit() {
        let extend = |entry: Value| json!({ "name": "A name", "extends": [{ "point": "c.over@1/elements", "entry": entry }] });
        let plugins = [
            plugin("t.good", &[], extend(json!({ "id": "score" }))),
            plugin("t.bad", &[], extend(json!({}))),
            plugin("t.over", &["c.over 1.0"], json!({})),
        ];
        let resolution = resolve_all(&plugins);
        let entries = &resolution.extensions[&"c.over@1/elements".parse().unwrap()];
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].plugin_name, "A name");
        assert_eq!(entries[0].base_url, "/plugins/t.good/~0/");
        assert_eq!(resolution.problems.len(), 1);
        assert!(resolve_all(&plugins[..1]).extensions.is_empty());
    }
}
