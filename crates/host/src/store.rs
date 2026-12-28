//! What is kept between two launches, in SQLite files.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use bakingcore_api::names::Name;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("a stored value is damaged: {0}")]
    Json(#[from] serde_json::Error),
}

type Result<T> = std::result::Result<T, StoreError>;

fn open(path: &Path, schema: &str) -> Result<Connection> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let connection = Connection::open(path)?;
    // Survives a crash of the app without waiting for the disk at each write.
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    connection.execute_batch(schema)?;
    Ok(connection)
}

/// The content stays coherent even if a thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app's own choices: which plugins are on, and the addresses of scenes.
pub(crate) struct Registry {
    connection: Mutex<Connection>,
}

impl Registry {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let connection = open(
            path,
            "CREATE TABLE IF NOT EXISTS plugins (
                 id TEXT PRIMARY KEY,
                 position INTEGER NOT NULL,
                 enabled INTEGER NOT NULL
             ) STRICT;
             CREATE TABLE IF NOT EXISTS scenes (
                 plugin TEXT NOT NULL,
                 page TEXT NOT NULL,
                 token TEXT NOT NULL UNIQUE,
                 PRIMARY KEY (plugin, page)
             ) STRICT;",
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Plugins in the order they were added, with whether each is enabled.
    pub(crate) fn plugins(&self) -> Result<Vec<(String, bool)>> {
        let connection = lock(&self.connection);
        let mut query =
            connection.prepare("SELECT id, enabled FROM plugins ORDER BY position, id")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Adds a plugin at the end, or changes one that is there.
    pub(crate) fn set_enabled(&self, plugin: &Name, enabled: bool) -> Result<()> {
        lock(&self.connection).execute(
            "INSERT INTO plugins (id, position, enabled)
             VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM plugins), ?2)
             ON CONFLICT (id) DO UPDATE SET enabled = ?2",
            params![plugin.as_str(), enabled],
        )?;
        Ok(())
    }

    pub(crate) fn remove(&self, plugin: &Name) -> Result<()> {
        let mut connection = lock(&self.connection);
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM plugins WHERE id = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM scenes WHERE plugin = ?1", [plugin.as_str()])?;
        Ok(transaction.commit()?)
    }

    pub(crate) fn scene_token(&self, plugin: &Name, page: &str) -> Result<Option<String>> {
        Ok(lock(&self.connection)
            .query_row(
                "SELECT token FROM scenes WHERE plugin = ?1 AND page = ?2",
                [plugin.as_str(), page],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub(crate) fn set_scene_token(&self, plugin: &Name, page: &str, token: &str) -> Result<()> {
        lock(&self.connection).execute(
            "INSERT INTO scenes (plugin, page, token) VALUES (?1, ?2, ?3)
             ON CONFLICT (plugin, page) DO UPDATE SET token = ?3",
            [plugin.as_str(), page, token],
        )?;
        Ok(())
    }

    /// The plugin and the page a scene's token opens.
    pub(crate) fn scene(&self, token: &str) -> Result<Option<(String, String)>> {
        Ok(lock(&self.connection)
            .query_row(
                "SELECT plugin, page FROM scenes WHERE token = ?1",
                [token],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }
}

/// Values saved by plugins, one file for each plugin.
pub(crate) struct Storage {
    folder: PathBuf,
    files: Mutex<HashMap<Name, Arc<Mutex<Connection>>>>,
}

impl Storage {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            files: Mutex::default(),
        }
    }

    fn file(&self, plugin: &Name) -> Result<Arc<Mutex<Connection>>> {
        let mut files = lock(&self.files);
        if let Some(file) = files.get(plugin) {
            return Ok(Arc::clone(file));
        }
        let file = open(
            &self.path(plugin),
            "CREATE TABLE IF NOT EXISTS entries (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL
             ) STRICT, WITHOUT ROWID;",
        )?;
        let file = Arc::new(Mutex::new(file));
        files.insert(plugin.clone(), Arc::clone(&file));
        Ok(file)
    }

    fn path(&self, plugin: &Name) -> PathBuf {
        self.folder.join(format!("{plugin}.sqlite"))
    }

    pub(crate) fn get(&self, plugin: &Name, key: &str) -> Result<Option<Value>> {
        let file = self.file(plugin)?;
        let text: Option<String> = lock(&file)
            .query_row("SELECT value FROM entries WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(text.map(|text| serde_json::from_str(&text)).transpose()?)
    }

    pub(crate) fn set(&self, plugin: &Name, key: &str, value: &Value) -> Result<()> {
        let file = self.file(plugin)?;
        lock(&file).execute(
            "INSERT INTO entries (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = ?2",
            [key, &value.to_string()],
        )?;
        Ok(())
    }

    pub(crate) fn delete(&self, plugin: &Name, key: &str) -> Result<bool> {
        let file = self.file(plugin)?;
        let deleted = lock(&file).execute("DELETE FROM entries WHERE key = ?1", [key])?;
        Ok(deleted > 0)
    }

    pub(crate) fn keys(&self, plugin: &Name, prefix: &str) -> Result<Vec<String>> {
        let file = self.file(plugin)?;
        let connection = lock(&file);
        let mut query = connection.prepare(
            "SELECT key FROM entries WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
        )?;
        let rows = query.query_map([prefix], |row| row.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Deletes everything a plugin saved.
    pub(crate) fn erase(&self, plugin: &Name) -> Result<()> {
        // Closes the file first: Windows does not delete an open one.
        lock(&self.files).remove(plugin);
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.path(plugin).into_os_string();
            path.push(suffix);
            match fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn name(text: &str) -> Name {
        text.parse().unwrap()
    }

    #[test]
    fn keeps_the_storage_of_each_plugin_apart() {
        let folder = tempfile::tempdir().unwrap();
        let storage = Storage::new(folder.path().to_owned());
        let (a, b) = (name("t.a"), name("t.b"));
        storage.set(&a, "x_1", &json!({ "wins": 1 })).unwrap();
        storage.set(&a, "x_1", &json!({ "wins": 2 })).unwrap();
        storage.set(&a, "xy", &json!(null)).unwrap();
        assert_eq!(storage.get(&a, "x_1").unwrap(), Some(json!({ "wins": 2 })));
        assert_eq!(storage.get(&a, "xy").unwrap(), Some(json!(null)));
        assert_eq!(storage.get(&b, "x_1").unwrap(), None);
        assert_eq!(storage.keys(&a, "x_").unwrap(), ["x_1"]);
        assert!(storage.delete(&a, "xy").unwrap());
        assert!(!storage.delete(&a, "xy").unwrap());
        storage.erase(&a).unwrap();
        assert_eq!(storage.get(&a, "x_1").unwrap(), None);
    }

    #[test]
    fn remembers_plugins_in_order() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("core.sqlite");
        let registry = Registry::open(&path).unwrap();
        registry.set_enabled(&name("t.z"), true).unwrap();
        registry.set_enabled(&name("t.a"), true).unwrap();
        registry.set_enabled(&name("t.z"), false).unwrap();
        registry
            .set_scene_token(&name("t.a"), "main", "secret")
            .unwrap();
        drop(registry);

        let registry = Registry::open(&path).unwrap();
        assert_eq!(
            registry.plugins().unwrap(),
            [("t.z".to_owned(), false), ("t.a".to_owned(), true)]
        );
        assert_eq!(
            registry.scene("secret").unwrap(),
            Some(("t.a".to_owned(), "main".to_owned()))
        );
        registry.remove(&name("t.a")).unwrap();
        assert_eq!(registry.scene("secret").unwrap(), None);
    }
}
