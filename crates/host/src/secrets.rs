//! What plugins must keep without anyone reading it, such as the key of an account.
//!
//! The system keeps one key for the app, and the files only have what this key
//! locked. Copying the files to another PC, or from a backup, gives nothing.
//!
//! This does not protect from a program that the user runs: it can ask the system
//! for the same key.

use std::sync::{Mutex, PoisonError};

use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use bakingcore_api::names::Name;

const KEY_LENGTH: usize = 32;

/// Where the key of the app is.
#[derive(Clone, Default)]
pub enum KeyStore {
    /// Credential Manager on Windows, Keychain on macOS, Secret Service on Linux.
    #[default]
    System,
    /// Nothing is asked to the system. For tests.
    Given([u8; KEY_LENGTH]),
}

/// Without the key.
impl std::fmt::Debug for KeyStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::System => "System",
            Self::Given(_) => "Given",
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SecretError {
    #[error("the system does not keep secrets here: {0}")]
    System(#[from] keyring::Error),
    #[error("the value could not be locked")]
    Crypto(#[from] aws_lc_rs::error::Unspecified),
}

pub(crate) struct Secrets {
    store: KeyStore,
    /// Read once, and not before a plugin needs it.
    key: Mutex<Option<[u8; KEY_LENGTH]>>,
}

impl Secrets {
    pub(crate) fn new(store: KeyStore) -> Self {
        Self {
            store,
            key: Mutex::default(),
        }
    }

    pub(crate) fn lock(
        &self,
        plugin: &Name,
        name: &str,
        value: &str,
    ) -> Result<Vec<u8>, SecretError> {
        let mut content = value.as_bytes().to_vec();
        let nonce = self
            .key()?
            .seal_in_place_append_tag(Aad::from(place(plugin, name)), &mut content)?;
        Ok([nonce.as_ref().as_slice(), &content].concat())
    }

    /// Gives `None` for what another key locked, or for another plugin.
    pub(crate) fn unlock(
        &self,
        plugin: &Name,
        name: &str,
        locked: &[u8],
    ) -> Result<Option<String>, SecretError> {
        let key = self.key()?;
        let Some((nonce, content)) = locked.split_first_chunk::<NONCE_LEN>() else {
            return Ok(None);
        };
        let mut content = content.to_vec();
        let nonce = Nonce::assume_unique_for_key(*nonce);
        let value = key.open_in_place(nonce, Aad::from(place(plugin, name)), &mut content);
        Ok(value
            .ok()
            .and_then(|value| String::from_utf8(value.to_vec()).ok()))
    }

    fn key(&self) -> Result<RandomizedNonceKey, SecretError> {
        let mut known = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        let key = match (*known, &self.store) {
            (Some(key), _) => key,
            (None, KeyStore::Given(key)) => *key,
            (None, KeyStore::System) => system_key()?,
        };
        *known = Some(key);
        Ok(RandomizedNonceKey::new(&AES_256_GCM, &key)?)
    }
}

/// What is locked only opens in the same place.
fn place(plugin: &Name, name: &str) -> Vec<u8> {
    // Names of plugins have no such character.
    format!("{plugin}\0{name}").into_bytes()
}

fn system_key() -> Result<[u8; KEY_LENGTH], SecretError> {
    let entry = keyring::Entry::new("BakingCore", "plugin-secrets")?;
    match entry.get_secret() {
        Ok(key) => {
            if let Ok(key) = key.try_into() {
                return Ok(key);
            }
        }
        Err(keyring::Error::NoEntry) => {}
        // Locked, maybe: a new key would lose everything.
        Err(error) => return Err(error.into()),
    }
    let mut key = [0; KEY_LENGTH];
    aws_lc_rs::rand::fill(&mut key)?;
    entry.set_secret(&key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> Name {
        text.parse().unwrap()
    }

    #[test]
    fn a_value_only_opens_where_it_was_locked() {
        let secrets = Secrets::new(KeyStore::Given([1; 32]));
        let (a, b) = (name("t.a"), name("t.b"));
        let locked = secrets.lock(&a, "token", "very private").unwrap();
        assert!(!String::from_utf8_lossy(&locked).contains("private"));
        assert_ne!(locked, secrets.lock(&a, "token", "very private").unwrap());

        let opened = secrets.unlock(&a, "token", &locked).unwrap();
        assert_eq!(opened.as_deref(), Some("very private"));
        assert_eq!(secrets.unlock(&b, "token", &locked).unwrap(), None);
        assert_eq!(secrets.unlock(&a, "other", &locked).unwrap(), None);
        assert_eq!(secrets.unlock(&a, "token", &locked[..5]).unwrap(), None);
        let elsewhere = Secrets::new(KeyStore::Given([2; 32]));
        assert_eq!(elsewhere.unlock(&a, "token", &locked).unwrap(), None);
    }

    /// Needs a session where the system keeps secrets, which every Windows has.
    #[test]
    #[cfg_attr(not(windows), ignore = "asks the system of the user")]
    fn the_system_keeps_the_key() {
        let plugin = name("t.a");
        let locked = Secrets::new(KeyStore::System)
            .lock(&plugin, "token", "private")
            .unwrap();
        let later = Secrets::new(KeyStore::System);
        let opened = later.unlock(&plugin, "token", &locked).unwrap();
        assert_eq!(opened.as_deref(), Some("private"));
    }
}
