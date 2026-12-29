//! What is kept between two launches: the identity of this PC and the others.

use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
};

use bakingcore_api::names::Name;
use serde::{Deserialize, Serialize};

use crate::{
    identity::{Credentials, IdentityError, PeerId},
    link::Permissions,
    network::Listening,
};

const FILE: &str = "link.json";
const LOCK: &str = "link.lock";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path} is damaged: {source}")]
    Damaged {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("another BakingCore already uses {0}")]
    InUse(PathBuf),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Saved {
    pub(crate) credentials: Credentials,
    /// How this PC introduces itself.
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) listening: Option<Listening>,
    /// The port was only opened to pair, and closes once nobody needs it.
    #[serde(default)]
    pub(crate) on_demand: bool,
    /// The user stopped every connection, without undoing any pairing.
    #[serde(default)]
    pub(crate) paused: bool,
    #[serde(default)]
    pub(crate) peers: Vec<SavedPeer>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedPeer {
    pub(crate) id: PeerId,
    pub(crate) name: String,
    /// The user chose the name, so the one that the PC gives is ignored.
    #[serde(default)]
    pub(crate) renamed: bool,
    /// Where to reach it. Without one, it is up to that PC to connect.
    #[serde(default)]
    pub(crate) address: Option<String>,
    pub(crate) permissions: Permissions,
    /// The plugins of this PC that it can use.
    #[serde(default)]
    pub(crate) plugins: BTreeSet<Name>,
}

impl Saved {
    /// Whether a paired PC can only come by itself.
    pub(crate) fn is_awaiting_peers(&self) -> bool {
        self.peers.iter().any(|peer| peer.address.is_none())
    }

    pub(crate) fn peer(&self, id: &PeerId) -> Option<&SavedPeer> {
        self.peers.iter().find(|peer| peer.id == *id)
    }

    pub(crate) fn peer_mut(&mut self, id: &PeerId) -> Option<&mut SavedPeer> {
        self.peers.iter_mut().find(|peer| peer.id == *id)
    }
}

pub(crate) struct Store {
    path: PathBuf,
    /// Two programs would undo each other's changes.
    _lock: File,
}

impl Store {
    /// Gives nothing on the first launch.
    pub(crate) fn open(folder: &Path) -> Result<(Self, Option<Saved>), StoreError> {
        fs::create_dir_all(folder).map_err(at(folder))?;
        let lock_path = folder.join(LOCK);
        let lock = File::create(&lock_path).map_err(at(&lock_path))?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => StoreError::InUse(folder.to_owned()),
            TryLockError::Error(source) => at(&lock_path)(source),
        })?;

        let path = folder.join(FILE);
        let saved = match fs::read(&path) {
            Ok(bytes) => {
                let saved =
                    serde_json::from_slice(&bytes).map_err(|source| StoreError::Damaged {
                        path: path.clone(),
                        source,
                    })?;
                Some(saved)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(at(&path)(error)),
        };
        Ok((Self { path, _lock: lock }, saved))
    }

    /// Replaces the file in one go, so that a crash leaves the old one or the
    /// new one.
    pub(crate) fn save(&self, saved: &Saved) -> Result<(), StoreError> {
        let temporary = self.path.with_extension("tmp");
        let write = || {
            let mut options = OpenOptions::new();
            options.write(true).create(true).truncate(true);
            // It holds a key. On Windows, the user's folder is already private.
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&temporary)?;
            serde_json::to_writer_pretty(&mut file, saved)?;
            file.flush()?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, &self.path)
        };
        write().map_err(at(&self.path))
    }
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> StoreError {
    let path = path.to_owned();
    |source| StoreError::Io { path, source }
}

/// The name this PC has on its network.
pub(crate) fn computer_name() -> String {
    let name = gethostname::gethostname();
    let name = name.to_string_lossy();
    // macOS adds a domain.
    let name = clean(name.strip_suffix(".local").unwrap_or(&name));
    if name.is_empty() { "PC".into() } else { name }
}

/// Makes a text from another PC, or typed by the user, fit for one short line.
pub(crate) fn clean(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).take(64).collect();
    text.trim().into()
}

pub(crate) fn first_launch() -> Result<Saved, IdentityError> {
    Ok(Saved {
        credentials: Credentials::generate()?,
        name: computer_name(),
        listening: None,
        on_demand: false,
        paused: false,
        peers: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_identity_and_refuses_to_share_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let (store, saved) = Store::open(folder.path()).unwrap();
        assert!(saved.is_none());
        let first = first_launch().unwrap();
        store.save(&first).unwrap();
        assert!(matches!(
            Store::open(folder.path()),
            Err(StoreError::InUse(_))
        ));
        drop(store);

        let (store, saved) = Store::open(folder.path()).unwrap();
        let json = |saved: &Saved| serde_json::to_value(saved).unwrap();
        assert_eq!(json(&saved.unwrap()), json(&first));
        drop(store);

        // A key must never be replaced without a word.
        fs::write(folder.path().join(FILE), "{").unwrap();
        assert!(matches!(
            Store::open(folder.path()),
            Err(StoreError::Damaged { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_key() {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir().unwrap();
        let (store, _) = Store::open(folder.path()).unwrap();
        store.save(&first_launch().unwrap()).unwrap();
        let mode = fs::metadata(folder.path().join(FILE))
            .unwrap()
            .permissions();
        assert_eq!(mode.mode() & 0o077, 0);
    }

    #[test]
    fn cleans_names() {
        assert_eq!(clean(" a\n\u{1b}[31mb "), "a[31mb");
        assert_eq!(clean(&"x".repeat(100)).len(), 64);
        assert!(!computer_name().is_empty());
    }
}
