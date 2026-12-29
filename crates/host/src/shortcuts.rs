//! Shortcuts that work whichever window is in front.
//!
//! Listening to the keyboard is up to the app. This remembers what the user
//! chose, says which keys to listen to, and tells plugins what was pressed.

use std::collections::{BTreeMap, BTreeSet};

use bakingcore_api::{keys::Keys, manifest::Manifest, names::Name, rpc::ShortcutInfo};

use crate::{
    host::HostError,
    shared::{Shared, Status},
    store::StoreError,
};

/// A shortcut of a plugin, by its name in the manifest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShortcutId {
    pub plugin: Name,
    pub shortcut: String,
}

impl Shared {
    pub(crate) fn shortcuts(&self, manifest: &Manifest) -> Result<Vec<ShortcutInfo>, StoreError> {
        // Most plugins have none, so this saves a look at the file.
        if manifest.shortcuts.is_empty() {
            return Ok(Vec::new());
        }
        let mut chosen = self.registry.shortcuts(&manifest.id)?;
        let state = self.lock();
        let shortcuts = manifest.shortcuts.iter().map(|(name, shortcut)| {
            let id = ShortcutId {
                plugin: manifest.id.clone(),
                shortcut: name.clone(),
            };
            ShortcutInfo {
                name: name.clone(),
                title: shortcut.title.in_english().into(),
                keys: chosen
                    .remove(name)
                    .unwrap_or_else(|| shortcut.default.clone()),
                works: state.working_shortcuts.contains(&id),
            }
        });
        Ok(shortcuts.collect())
    }

    /// The keys to listen to. When two plugins want the same ones, the plugin
    /// that was added first has them.
    pub(crate) fn wanted_shortcuts(&self) -> Result<BTreeMap<Keys, ShortcutId>, StoreError> {
        let active: Vec<_> = {
            let state = self.lock();
            let plugins = state.order.iter().filter_map(|id| state.plugins.get(id));
            plugins
                .filter(|plugin| !matches!(plugin.status, Status::Disabled | Status::Blocked(_)))
                .map(|plugin| plugin.package.clone())
                .collect()
        };
        let mut wanted = BTreeMap::new();
        for package in active {
            for shortcut in self.shortcuts(&package.manifest)? {
                if let Some(keys) = shortcut.keys {
                    wanted.entry(keys).or_insert_with(|| ShortcutId {
                        plugin: package.manifest.id.clone(),
                        shortcut: shortcut.name,
                    });
                }
            }
        }
        Ok(wanted)
    }

    pub(crate) fn choose_shortcut(
        &self,
        id: &ShortcutId,
        keys: Option<&Keys>,
    ) -> Result<(), HostError> {
        self.require_shortcut(id)?;
        self.registry.set_shortcut(&id.plugin, &id.shortcut, keys)?;
        self.changed();
        Ok(())
    }

    pub(crate) fn set_working_shortcuts(&self, working: BTreeSet<ShortcutId>) {
        let before = std::mem::replace(&mut self.lock().working_shortcuts, working.clone());
        if before != working {
            self.changed();
        }
    }

    pub(crate) fn press_shortcut(&self, id: ShortcutId) -> Result<(), HostError> {
        self.require_shortcut(&id)?;
        // It fails when no plugin listens at the moment.
        let _ = self.presses.send(id);
        Ok(())
    }

    fn require_shortcut(&self, id: &ShortcutId) -> Result<(), HostError> {
        let state = self.lock();
        let plugin = state
            .plugins
            .get(&id.plugin)
            .ok_or_else(|| HostError::UnknownPlugin(id.plugin.clone()))?;
        let shortcuts = &plugin.package.manifest.shortcuts;
        if !shortcuts.contains_key(&id.shortcut) {
            return Err(HostError::UnknownShortcut {
                plugin: id.plugin.clone(),
                shortcut: id.shortcut.clone(),
            });
        }
        Ok(())
    }
}
