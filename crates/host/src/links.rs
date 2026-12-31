//! The links of scenes. Each scene has a main one, and the user can add others
//! that follow another game.

use bakingcore::model::SourceId;
use bakingcore_api::{manifest::PageKind, names::Name, rpc::Role};

use crate::{
    host::HostError,
    shared::{Identity, Opened, Shared, new_token},
};

const LONGEST_NAME: usize = 60;

/// A link that shows a scene.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneLink {
    pub page: String,
    pub variant: Option<String>,
    /// The main link of a scene has none.
    pub id: Option<i64>,
    /// Given by the user. Empty for the main link.
    pub name: String,
    /// The game that the scene shows. Without one, the active game.
    pub source: Option<SourceId>,
}

impl SceneLink {
    /// The one that every scene has.
    pub fn main(page: &str, variant: Option<&str>) -> Self {
        Self {
            page: page.into(),
            variant: variant.map(Into::into),
            id: None,
            name: String::new(),
            source: None,
        }
    }
}

impl Shared {
    /// Adds a link to a scene, or changes one, which is then loaded again where
    /// it is open.
    pub(crate) fn save_link(
        &self,
        plugin: &Name,
        mut link: SceneLink,
        add: bool,
    ) -> Result<(), HostError> {
        self.page_file(plugin, &link.page, PageKind::Scene)?;
        // Fails if there is no such scene.
        self.scene_url(plugin, &link.page, link.variant.as_deref())?;
        link.name = link.name.trim().chars().take(LONGEST_NAME).collect();
        if !self.registry.save_link(plugin, &link, add)? {
            return Err(HostError::UnknownLink);
        }
        if !add {
            self.close_links(plugin, |identity| {
                identity.link == Opened::Link(link.id) && identity.source != link.source && {
                    link.id.is_some()
                        || (identity.page.as_ref() == Some(&link.page)
                            && identity.variant == link.variant)
                }
            });
        }
        self.changed();
        Ok(())
    }

    pub(crate) fn remove_link(&self, plugin: &Name, id: i64) -> Result<(), HostError> {
        if !self.registry.remove_link(plugin, id)? {
            return Err(HostError::UnknownLink);
        }
        self.close_links(plugin, |identity| identity.link == Opened::Link(Some(id)));
        self.changed();
        Ok(())
    }

    /// The address of a link that the user added.
    pub(crate) fn link_url(&self, plugin: &Name, id: i64) -> Result<String, HostError> {
        let link = self.registry.link_token(plugin, id)?;
        let (page, token) = link.ok_or(HostError::UnknownLink)?;
        let file = self.page_file(plugin, &page, PageKind::Scene)?;
        Ok(self.page_url(plugin, &file, &token))
    }

    /// Changes the address of such a link, and closes it where it was open.
    pub(crate) fn renew_link_url(&self, plugin: &Name, id: i64) -> Result<String, HostError> {
        self.registry.set_link_token(plugin, id, &new_token())?;
        self.close_links(plugin, |identity| identity.link == Opened::Link(Some(id)));
        self.link_url(plugin, id)
    }

    /// An address for the window above the game, until the app closes. The
    /// scenes that a panel opens from there show the same game.
    pub(crate) fn in_game_url(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
        kind: PageKind,
        source: Option<&SourceId>,
    ) -> Result<String, HostError> {
        let file = self.page_file(plugin, page, kind)?;
        if kind == PageKind::Scene {
            // Fails if there is no such scene.
            self.scene_url(plugin, page, variant)?;
        }
        let identity = Identity {
            plugin: plugin.clone(),
            role: match kind {
                PageKind::Scene => Role::Scene,
                PageKind::Panel | PageKind::Settings => Role::Panel,
            },
            page: Some(page.into()),
            variant: variant.map(Into::into),
            link: Opened::InGame,
            source: source.cloned(),
        };
        let known = self.lock().token_of(&identity);
        let token = known.unwrap_or_else(|| self.issue_token(identity));
        Ok(self.page_url(plugin, &file, &token))
    }

    fn close_links(&self, plugin: &Name, which: impl Fn(&Identity) -> bool) {
        self.close_sessions(|identity| {
            identity.role == Role::Scene && identity.plugin == *plugin && which(identity)
        });
    }
}
