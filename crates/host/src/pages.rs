//! The addresses of panels and scenes.

use bakingcore_api::{
    manifest::PageKind,
    names::{ItemId, Name},
    rpc::{Role, RpcError, Variant, code},
};

use crate::{
    host::HostError,
    shared::{Identity, Opened, Shared, new_token},
};

const LONGEST_ID: usize = 64;

impl Shared {
    pub(crate) fn panel_url(&self, plugin: &Name, page: &str) -> Result<String, HostError> {
        let file = self.page_file(plugin, page, PageKind::Panel)?;
        let identity = Identity {
            plugin: plugin.clone(),
            role: Role::Panel,
            page: Some(page.into()),
            variant: None,
            link: Opened::Link(None),
            source: None,
        };
        let known = self.lock().token_of(&identity);
        let token = known.unwrap_or_else(|| self.issue_token(identity));
        Ok(self.page_url(plugin, &file, &token))
    }

    pub(crate) fn scene_url(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
    ) -> Result<String, HostError> {
        let file = self.page_file(plugin, page, PageKind::Scene)?;
        let token = match (self.registry.scene_token(plugin, page, variant)?, variant) {
            (Some(token), _) => token,
            (None, None) => {
                let token = new_token();
                self.registry.set_scene_token(plugin, page, &token)?;
                token
            }
            (None, Some(variant)) => return Err(unknown_variant(plugin, page, variant)),
        };
        Ok(self.page_url(plugin, &file, &token))
    }

    /// Changes the address of a scene, and closes it where it was open.
    pub(crate) fn renew_scene_url(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
    ) -> Result<String, HostError> {
        self.page_file(plugin, page, PageKind::Scene)?;
        let token = new_token();
        match variant {
            None => self.registry.set_scene_token(plugin, page, &token)?,
            Some(variant) => {
                if !self
                    .registry
                    .set_variant_token(plugin, page, variant, &token)?
                {
                    return Err(unknown_variant(plugin, page, variant));
                }
            }
        }
        self.close_scenes(plugin, page, |open| {
            open.link == Opened::Link(None) && open.variant.as_deref() == variant
        });
        self.changed();
        self.scene_url(plugin, page, variant)
    }

    /// Replaces the variants of a scene. Those that stay keep their address.
    pub(crate) fn set_variants(
        &self,
        plugin: &Name,
        page: &str,
        variants: &[Variant],
        remove: Option<ItemId>,
    ) -> Result<(), RpcError> {
        self.page_file(plugin, page, PageKind::Scene)?;
        if let Some(function) = &remove {
            self.provided_by(plugin, function)?;
        }
        let invalid = |message| Err(RpcError::new(code::INVALID_PARAMS, message));
        for (index, variant) in variants.iter().enumerate() {
            let id = &variant.id;
            let valid = !id.is_empty()
                && id.len() <= LONGEST_ID
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if !valid {
                return invalid(format!(
                    "`{id}` is not a valid variant: use up to {LONGEST_ID} letters, digits, `-` or `_`"
                ));
            }
            if variant.title.trim().is_empty() {
                return invalid(format!("the variant `{id}` needs a title"));
            }
            if variants[..index].iter().any(|other| other.id == *id) {
                return invalid(format!("there are two variants `{id}`"));
            }
        }
        self.registry
            .set_variants(plugin, page, variants)
            .map_err(HostError::from)?;
        {
            let removers = &mut self.lock().removers;
            let key = (plugin.clone(), page.to_owned());
            match remove {
                Some(function) => removers.insert(key, function),
                None => removers.remove(&key),
            };
        }
        self.close_scenes(plugin, page, |open| {
            let open = open.variant.as_ref();
            open.is_some_and(|open| variants.iter().all(|variant| variant.id != *open))
        });
        self.changed();
        Ok(())
    }

    fn close_scenes(&self, plugin: &Name, page: &str, which: impl Fn(&Identity) -> bool) {
        self.close_sessions(|identity| {
            identity.role == Role::Scene
                && identity.plugin == *plugin
                && identity.page.as_deref() == Some(page)
                && which(identity)
        });
    }

    pub(crate) fn page_file(
        &self,
        plugin: &Name,
        page: &str,
        kind: PageKind,
    ) -> Result<String, HostError> {
        let state = self.lock();
        state
            .plugins
            .get(plugin)
            .ok_or_else(|| HostError::UnknownPlugin(plugin.clone()))?
            .package
            .manifest
            .pages
            .get(page)
            .filter(|page| page.kind.is(kind))
            .map(|page| page.file.to_string())
            .ok_or_else(|| HostError::UnknownPage {
                plugin: plugin.clone(),
                page: page.into(),
                kind,
            })
    }

    /// The token comes after `#`, so the browser never sends it to a server.
    pub(crate) fn page_url(&self, plugin: &Name, file: &str, token: &str) -> String {
        let port = self.port;
        format!("http://127.0.0.1:{port}/plugins/{plugin}/{file}#token={token}")
    }
}

fn unknown_variant(plugin: &Name, page: &str, variant: &str) -> HostError {
    HostError::UnknownVariant {
        plugin: plugin.clone(),
        page: page.into(),
        variant: variant.into(),
    }
}

impl From<HostError> for RpcError {
    fn from(error: HostError) -> Self {
        let code = match error {
            HostError::UnknownPage { .. } | HostError::UnknownVariant { .. } => code::UNKNOWN_ITEM,
            _ => code::INTERNAL,
        };
        Self::new(code, error.to_string())
    }
}
