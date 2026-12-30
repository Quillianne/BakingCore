//! Works out what to install along with a plugin of the catalogue.
//!
//! Either everything can run at the end, or nothing is installed.

use std::collections::{BTreeMap, BTreeSet};

use bakingcore_api::{
    manifest::{API_VERSIONS, Use},
    names::{ContractId, ContractVersion, Name},
};
use bakingcore_catalog::index::{Index, Provided, Release};
use semver::Version;

use crate::accounts;

/// What installing or updating a plugin will do, to show to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The one that was asked for.
    pub plugin: Name,
    /// The plugin itself first, then those it needs.
    pub install: Vec<Step>,
    /// Installed plugins to turn on.
    pub enable: Vec<Name>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub plugin: Name,
    pub release: Release,
    /// The version it takes the place of.
    pub replaces: Option<Version>,
    /// A plugin that is off stays off when it is updated.
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("the catalogue has no version of {0} for this computer")]
    NotOffered(Name),
    #[error("{0} is already up to date")]
    UpToDate(Name),
    #[error("{plugin} needs {contract} {wanted}, which nothing in the catalogue provides")]
    Missing {
        plugin: Name,
        contract: Name,
        wanted: ContractVersion,
    },
    #[error("{plugin} needs {contract} {wanted}, but {provider} provides an older version")]
    Outdated {
        plugin: Name,
        contract: Name,
        wanted: ContractVersion,
        provider: Name,
    },
    #[error("{plugin} cannot run with {with}: both provide {contract}")]
    Conflict {
        plugin: Name,
        contract: ContractId,
        with: Name,
    },
}

/// A plugin already there.
#[derive(Debug, Clone)]
pub(crate) struct Installed {
    pub(crate) version: Version,
    pub(crate) enabled: bool,
    /// It comes from the catalogue, which can then update it.
    pub(crate) reviewed: bool,
    /// Something other than a missing contract prevents it from running.
    pub(crate) blocked: bool,
    pub(crate) links: Links,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Links {
    pub(crate) uses: BTreeMap<Name, Use>,
    pub(crate) provides: Vec<Provided>,
}

impl From<&Release> for Links {
    fn from(release: &Release) -> Self {
        Self {
            uses: release.uses.clone(),
            provides: release.provides.clone(),
        }
    }
}

impl Links {
    fn offers(&self, contract: &Name, wanted: ContractVersion) -> bool {
        self.provides.iter().any(|p| p.satisfies(contract, wanted))
    }

    fn shared_with(&self, other: &Self) -> Option<ContractId> {
        let mut own = self.provides.iter().map(Provided::id);
        own.find(|id| other.provides.iter().any(|provided| provided.id() == *id))
    }
}

/// The newest release of a plugin, if it is newer than the one installed.
pub(crate) fn update<'a>(
    index: &'a Index,
    plugin: &Name,
    installed: &Version,
) -> Option<&'a Release> {
    best(index, plugin).filter(|release| release.version > *installed)
}

pub(crate) fn best<'a>(index: &'a Index, plugin: &Name) -> Option<&'a Release> {
    index.best(plugin, API_VERSIONS, std::env::consts::OS)
}

pub(crate) fn plan(
    index: &Index,
    installed: &BTreeMap<Name, Installed>,
    plugin: &Name,
) -> Result<Plan, PlanError> {
    let release = best(index, plugin).ok_or_else(|| PlanError::NotOffered(plugin.clone()))?;
    let present = installed.get(plugin);
    if let Some(present) = present
        && present.reviewed
        && present.version >= release.version
    {
        return Err(PlanError::UpToDate(plugin.clone()));
    }
    let active = installed
        .iter()
        .filter(|(_, plugin)| plugin.enabled && !plugin.blocked)
        .map(|(id, plugin)| (id.clone(), plugin.links.clone()))
        .collect();
    let mut planner = Planner {
        index,
        installed,
        unmet: BTreeSet::new(),
        active,
        plan: Plan {
            plugin: plugin.clone(),
            install: Vec::new(),
            enable: Vec::new(),
        },
    };
    if present.is_some_and(|present| !present.enabled) {
        planner.plan.install.push(planner.step(plugin, release));
        return Ok(planner.plan);
    }

    planner.unmet = planner.needs().map(|(id, name, _)| (id, name)).collect();
    planner.add(plugin, release)?;
    // Each turn adds or turns on a plugin that was not yet, so this ends.
    loop {
        let need = planner.needs().find(|(id, contract, _)| {
            planner.is_planned(id) || !planner.unmet.contains(&(id.clone(), contract.clone()))
        });
        let Some((id, contract, wanted)) = need else {
            return Ok(planner.plan);
        };
        planner.fulfil(&id, &contract, wanted)?;
    }
}

struct Planner<'a> {
    index: &'a Index,
    installed: &'a BTreeMap<Name, Installed>,
    /// What was already missing before, and is not the matter here.
    unmet: BTreeSet<(Name, Name)>,
    /// What will run at the end.
    active: BTreeMap<Name, Links>,
    plan: Plan,
}

impl Planner<'_> {
    fn is_planned(&self, plugin: &Name) -> bool {
        self.plan.install.iter().any(|step| step.plugin == *plugin)
    }

    /// Contracts that active plugins need and do not have.
    fn needs(&self) -> impl Iterator<Item = (Name, Name, ContractVersion)> {
        self.active.iter().flat_map(|(id, links)| {
            let uses = links.uses.iter().filter(|(_, used)| !used.optional);
            uses.filter(|(contract, used)| {
                let own = &accounts::CONTRACT.contract;
                if **contract == own.name && own.version.satisfies(used.version) {
                    return false;
                }
                let mut active = self.active.values();
                !active.any(|other| other.offers(contract, used.version))
            })
            .map(|(contract, used)| (id.clone(), contract.clone(), used.version))
        })
    }

    fn step(&self, plugin: &Name, release: &Release) -> Step {
        let present = self.installed.get(plugin);
        Step {
            plugin: plugin.clone(),
            release: release.clone(),
            replaces: present.map(|present| present.version.clone()),
            enabled: present.is_none_or(|present| present.enabled),
        }
    }

    fn add(&mut self, plugin: &Name, release: &Release) -> Result<(), PlanError> {
        let links = Links::from(release);
        if let Some((contract, with)) = self.conflict(plugin, &links) {
            return Err(PlanError::Conflict {
                plugin: plugin.clone(),
                contract,
                with,
            });
        }
        let mut step = self.step(plugin, release);
        step.enabled = true;
        self.plan.install.push(step);
        self.active.insert(plugin.clone(), links);
        Ok(())
    }

    fn conflict(&self, plugin: &Name, links: &Links) -> Option<(ContractId, Name)> {
        let mut others = self.active.iter().filter(|(id, _)| *id != plugin);
        others.find_map(|(id, other)| Some((links.shared_with(other)?, id.clone())))
    }

    /// A newer release of an active plugin that comes from the catalogue.
    fn newer(&self, plugin: &Name) -> Option<Release> {
        let present = self.installed.get(plugin)?;
        if !present.reviewed || self.is_planned(plugin) {
            return None;
        }
        update(self.index, plugin, &present.version).cloned()
    }

    fn fulfil(
        &mut self,
        plugin: &Name,
        contract: &Name,
        wanted: ContractVersion,
    ) -> Result<(), PlanError> {
        // An installed plugin that the update of another would break may have
        // an update too.
        if let Some(release) = self.newer(plugin) {
            return self.add(plugin, &release);
        }

        let same = |p: &Provided| p.name == *contract && p.version.major == wanted.major;
        let mut active = self.active.iter();
        if let Some((provider, _)) = active.find(|(_, links)| links.provides.iter().any(same)) {
            let provider = provider.clone();
            let newer = self.newer(&provider);
            return match newer.filter(|r| Links::from(r).offers(contract, wanted)) {
                Some(release) => self.add(&provider, &release),
                None => Err(PlanError::Outdated {
                    plugin: plugin.clone(),
                    contract: contract.clone(),
                    wanted,
                    provider,
                }),
            };
        }

        let off = self.installed.iter().find(|(id, other)| {
            !other.enabled
                && !other.blocked
                && !self.is_planned(id)
                && other.links.offers(contract, wanted)
                && self.conflict(id, &other.links).is_none()
        });
        if let Some((id, other)) = off {
            self.plan.enable.push(id.clone());
            self.active.insert(id.clone(), other.links.clone());
            return Ok(());
        }

        let (id, release) = self.choose(plugin, contract, wanted)?;
        self.add(&id, &release)
    }

    /// Finds a plugin of the catalogue that provides a contract.
    fn choose(
        &self,
        plugin: &Name,
        contract: &Name,
        wanted: ContractVersion,
    ) -> Result<(Name, Release), PlanError> {
        let author = |name: &Name| name.as_str().split('.').next().map(str::to_owned);
        let mut candidates: Vec<_> = self
            .index
            .plugins
            .keys()
            // One installed from elsewhere is the user's choice.
            .filter(|id| {
                let present = self.installed.get(id);
                !self.is_planned(id) && present.is_none_or(|p| p.reviewed || p.blocked)
            })
            .filter_map(|id| Some((id, best(self.index, id)?)))
            .filter(|(_, release)| Links::from(*release).offers(contract, wanted))
            .collect();
        // The plugin that the contract is named after, then the same author.
        candidates.sort_by_key(|(id, _)| (*id != contract, author(id) != author(contract)));

        let mut conflict = None;
        for (id, release) in candidates {
            match self.conflict(id, &release.into()) {
                None => return Ok((id.clone(), release.clone())),
                Some((contract, with)) => {
                    conflict.get_or_insert(PlanError::Conflict {
                        plugin: id.clone(),
                        contract,
                        with,
                    });
                }
            }
        }
        Err(conflict.unwrap_or_else(|| PlanError::Missing {
            plugin: plugin.clone(),
            contract: contract.clone(),
            wanted,
        }))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn name(text: &str) -> Name {
        text.parse().unwrap()
    }

    /// Written `id version`, then what it uses and provides.
    type Described<'a> = (&'a str, &'a [&'a str], &'a [&'a str]);

    fn uses(all: &[&str]) -> Value {
        let split = all.iter().map(|text| text.split_once(' ').unwrap());
        Value::Object(split.map(|(n, v)| (n.into(), v.into())).collect())
    }

    fn provides(all: &[&str]) -> Value {
        let split = all.iter().map(|text| text.split_once(' ').unwrap());
        split
            .map(|(n, v)| json!({ "name": n, "version": v }))
            .collect()
    }

    fn index(releases: &[Described<'_>]) -> Index {
        let mut plugins = serde_json::Map::new();
        for (id, used, provided) in releases {
            let (id, version) = id.split_once(' ').unwrap();
            let entry = plugins
                .entry(id)
                .or_insert(json!({ "repository": "", "releases": [] }));
            entry["releases"].as_array_mut().unwrap().push(json!({
                "version": version, "commit": "", "published": 0, "api": 1,
                "package": { "url": "", "size": 0, "sha256": "" },
                "name": id, "author": "a", "license": "MIT",
                "uses": uses(used), "provides": provides(provided)
            }));
        }
        serde_json::from_value(json!({ "format": 1, "number": 1, "plugins": plugins })).unwrap()
    }

    fn installed(plugins: &[Described<'_>]) -> BTreeMap<Name, Installed> {
        plugins
            .iter()
            .map(|(id, used, provided)| {
                let (id, version) = id.split_once(' ').unwrap();
                let plugin = Installed {
                    version: version.parse().unwrap(),
                    enabled: true,
                    reviewed: true,
                    blocked: false,
                    links: Links {
                        uses: serde_json::from_value(uses(used)).unwrap(),
                        provides: serde_json::from_value(provides(provided)).unwrap(),
                    },
                };
                (name(id), plugin)
            })
            .collect()
    }

    fn steps(plan: &Plan) -> Vec<String> {
        let steps = plan.install.iter();
        steps
            .map(|step| format!("{} {}", step.plugin, step.release.version))
            .collect()
    }

    #[test]
    fn brings_what_the_plugin_needs() {
        let index = index(&[
            ("t.app 1.0.0", &["c.middle 1.0"], &[]),
            ("a.other 1.0.0", &[], &["c.middle 1.0"]),
            ("c.middle 1.0.0", &["c.last 1.1"], &["c.middle 1.0"]),
            ("t.last 1.0.0", &[], &["c.last 1.0"]),
            ("t.last 1.1.0", &[], &["c.last 1.1"]),
        ]);
        let plan = |installed: &BTreeMap<_, _>| plan(&index, installed, &name("t.app"));
        assert_eq!(
            steps(&plan(&BTreeMap::new()).unwrap()),
            ["t.app 1.0.0", "c.middle 1.0.0", "t.last 1.1.0"]
        );
        // What is there is used first, updated or turned on if necessary.
        let old = installed(&[("t.last 1.0.0", &[], &["c.last 1.0"])]);
        let with_old = plan(&old).unwrap();
        assert_eq!(with_old.install[2].replaces, Some(Version::new(1, 0, 0)));
        let mut off = installed(&[("x.mine 3.0.0", &[], &["c.middle 1.4"])]);
        off.get_mut(&name("x.mine")).unwrap().enabled = false;
        let with_off = plan(&off).unwrap();
        assert_eq!(steps(&with_off), ["t.app 1.0.0"]);
        assert_eq!(with_off.enable, [name("x.mine")]);
        // One from elsewhere is never replaced without being asked.
        let mut foreign = old;
        foreign.get_mut(&name("t.last")).unwrap().reviewed = false;
        assert!(matches!(
            plan(&foreign),
            Err(PlanError::Outdated { provider, .. }) if provider == name("t.last")
        ));
    }

    #[test]
    fn explains_why_it_installs_nothing() {
        let index = index(&[
            ("t.app 1.0.0", &["c.none 1.0"], &[]),
            ("t.b 1.0.0", &[], &["c.x 1.0"]),
            ("t.c 1.0.0", &["c.y 1.0"], &[]),
            ("t.d 1.0.0", &[], &["c.x 1.0", "c.y 1.0"]),
        ]);
        let present = installed(&[("t.a 1.0.0", &[], &["c.x 1.2"])]);
        let error = |plugin| plan(&index, &present, &name(plugin)).unwrap_err();
        assert!(matches!(error("t.app"), PlanError::Missing { .. }));
        assert!(matches!(error("t.b"), PlanError::Conflict { with, .. } if with == name("t.a")));
        assert!(
            matches!(error("t.c"), PlanError::Conflict { plugin, .. } if plugin == name("t.d"))
        );
        assert_eq!(error("t.z"), PlanError::NotOffered(name("t.z")));
    }

    #[test]
    fn an_update_does_not_break_the_others() {
        let present = installed(&[
            ("t.base 1.0.0", &[], &["c.x 1.0"]),
            ("t.user 1.0.0", &["c.x 1.0"], &[]),
            ("t.broken 1.0.0", &["c.absent 1.0"], &[]),
        ]);
        let mut releases: Vec<Described<'_>> = vec![("t.base 2.0.0", &[], &["c.x 2.0"])];
        let refused = plan(&index(&releases), &present, &name("t.base"));
        assert!(
            matches!(refused, Err(PlanError::Missing { plugin, .. }) if plugin == name("t.user"))
        );

        releases.push(("t.user 1.1.0", &["c.x 2.0"], &[]));
        let index = index(&releases);
        let together = plan(&index, &present, &name("t.base")).unwrap();
        assert_eq!(steps(&together), ["t.base 2.0.0", "t.user 1.1.0"]);

        // A plugin that is off is updated alone, and stays off.
        let mut off = present;
        off.get_mut(&name("t.base")).unwrap().enabled = false;
        let alone = plan(&index, &off, &name("t.base")).unwrap();
        assert_eq!(steps(&alone), ["t.base 2.0.0"]);
        assert!(!alone.install[0].enabled);
    }

    #[test]
    fn knows_when_there_is_nothing_to_do() {
        let index = index(&[("t.a 1.0.0", &[], &[])]);
        let mut present = installed(&[("t.a 1.0.0", &[], &[])]);
        assert_eq!(
            plan(&index, &present, &name("t.a")),
            Err(PlanError::UpToDate(name("t.a")))
        );
        // The reviewed version can take the place of another.
        present.get_mut(&name("t.a")).unwrap().reviewed = false;
        assert_eq!(
            plan(&index, &present, &name("t.a")).unwrap().install.len(),
            1
        );
    }
}
