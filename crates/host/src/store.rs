//! What is kept between two launches, in SQLite files.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use bakingcore::model::SourceId;
use bakingcore_api::{keys::Keys, names::Name, rpc::Variant};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::{accounts::Account, links::SceneLink, shared::new_token};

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
             CREATE TABLE IF NOT EXISTS reviewed (
                 plugin TEXT PRIMARY KEY
             ) STRICT;
             CREATE TABLE IF NOT EXISTS scenes (
                 plugin TEXT NOT NULL,
                 page TEXT NOT NULL,
                 token TEXT NOT NULL UNIQUE,
                 PRIMARY KEY (plugin, page)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS shortcuts (
                 plugin TEXT NOT NULL,
                 name TEXT NOT NULL,
                 keys TEXT,
                 PRIMARY KEY (plugin, name)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS variants (
                 plugin TEXT NOT NULL,
                 page TEXT NOT NULL,
                 id TEXT NOT NULL,
                 title TEXT NOT NULL,
                 position INTEGER NOT NULL,
                 token TEXT NOT NULL UNIQUE,
                 PRIMARY KEY (plugin, page, id)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS links (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 plugin TEXT NOT NULL,
                 page TEXT NOT NULL,
                 variant TEXT,
                 name TEXT NOT NULL,
                 source TEXT,
                 token TEXT NOT NULL UNIQUE
             ) STRICT;
             CREATE TABLE IF NOT EXISTS followed (
                 plugin TEXT NOT NULL,
                 page TEXT NOT NULL,
                 variant TEXT NOT NULL,
                 source TEXT NOT NULL,
                 PRIMARY KEY (plugin, page, variant)
             ) STRICT;
             CREATE TABLE IF NOT EXISTS accounts (
                 position INTEGER PRIMARY KEY,
                 id TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 name TEXT,
                 mine INTEGER NOT NULL
             ) STRICT;",
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Plugins in the order they were added, with whether each is enabled, and
    /// whether it comes from the catalogue.
    pub(crate) fn plugins(&self) -> Result<Vec<(String, bool, bool)>> {
        let connection = lock(&self.connection);
        let mut query = connection.prepare(
            "SELECT id, enabled, id IN (SELECT plugin FROM reviewed)
             FROM plugins ORDER BY position, id",
        )?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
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

    /// Remembers whether the installed version comes from the catalogue.
    pub(crate) fn set_reviewed(&self, plugin: &Name, reviewed: bool) -> Result<()> {
        let query = if reviewed {
            "INSERT OR IGNORE INTO reviewed (plugin) VALUES (?1)"
        } else {
            "DELETE FROM reviewed WHERE plugin = ?1"
        };
        lock(&self.connection).execute(query, [plugin.as_str()])?;
        Ok(())
    }

    pub(crate) fn remove(&self, plugin: &Name) -> Result<()> {
        let mut connection = lock(&self.connection);
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM plugins WHERE id = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM reviewed WHERE plugin = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM scenes WHERE plugin = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM variants WHERE plugin = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM links WHERE plugin = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM followed WHERE plugin = ?1", [plugin.as_str()])?;
        transaction.execute("DELETE FROM shortcuts WHERE plugin = ?1", [plugin.as_str()])?;
        Ok(transaction.commit()?)
    }

    /// The keys that the user chose for the shortcuts of a plugin, or `None` for
    /// those turned off. The others keep the keys of the manifest.
    pub(crate) fn shortcuts(&self, plugin: &Name) -> Result<HashMap<String, Option<Keys>>> {
        let connection = lock(&self.connection);
        let mut query = connection.prepare("SELECT name, keys FROM shortcuts WHERE plugin = ?1")?;
        let rows = query.query_map([plugin.as_str()], |row| {
            let keys: Option<String> = row.get(1)?;
            Ok((row.get(0)?, keys.and_then(|keys| keys.parse().ok())))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub(crate) fn set_shortcut(
        &self,
        plugin: &Name,
        name: &str,
        keys: Option<&Keys>,
    ) -> Result<()> {
        lock(&self.connection).execute(
            "INSERT INTO shortcuts (plugin, name, keys) VALUES (?1, ?2, ?3)
             ON CONFLICT (plugin, name) DO UPDATE SET keys = ?3",
            params![plugin.as_str(), name, keys.map(Keys::as_str)],
        )?;
        Ok(())
    }

    pub(crate) fn scene_token(
        &self,
        plugin: &Name,
        page: &str,
        variant: Option<&str>,
    ) -> Result<Option<String>> {
        let connection = lock(&self.connection);
        let token = match variant {
            None => connection.query_row(
                "SELECT token FROM scenes WHERE plugin = ?1 AND page = ?2",
                [plugin.as_str(), page],
                |row| row.get(0),
            ),
            Some(variant) => connection.query_row(
                "SELECT token FROM variants WHERE plugin = ?1 AND page = ?2 AND id = ?3",
                [plugin.as_str(), page, variant],
                |row| row.get(0),
            ),
        };
        Ok(token.optional()?)
    }

    pub(crate) fn set_scene_token(&self, plugin: &Name, page: &str, token: &str) -> Result<()> {
        lock(&self.connection).execute(
            "INSERT INTO scenes (plugin, page, token) VALUES (?1, ?2, ?3)
             ON CONFLICT (plugin, page) DO UPDATE SET token = ?3",
            [plugin.as_str(), page, token],
        )?;
        Ok(())
    }

    /// Returns `false` if there is no such variant.
    pub(crate) fn set_variant_token(
        &self,
        plugin: &Name,
        page: &str,
        variant: &str,
        token: &str,
    ) -> Result<bool> {
        let changed = lock(&self.connection).execute(
            "UPDATE variants SET token = ?4 WHERE plugin = ?1 AND page = ?2 AND id = ?3",
            [plugin.as_str(), page, variant, token],
        )?;
        Ok(changed > 0)
    }

    /// Replaces the variants of a scene. Those that stay keep their token.
    pub(crate) fn set_variants(
        &self,
        plugin: &Name,
        page: &str,
        variants: &[Variant],
    ) -> Result<()> {
        let mut connection = lock(&self.connection);
        let transaction = connection.transaction()?;
        // Those that are still at this position at the end were removed.
        transaction.execute(
            "UPDATE variants SET position = -1 WHERE plugin = ?1 AND page = ?2",
            [plugin.as_str(), page],
        )?;
        for (position, variant) in (0_i64..).zip(variants) {
            transaction.execute(
                "INSERT INTO variants (plugin, page, id, title, position, token)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (plugin, page, id) DO UPDATE SET title = ?4, position = ?5",
                params![
                    plugin.as_str(),
                    page,
                    variant.id,
                    variant.title,
                    position,
                    new_token()
                ],
            )?;
        }
        transaction.execute(
            "DELETE FROM variants WHERE plugin = ?1 AND page = ?2 AND position = -1",
            [plugin.as_str(), page],
        )?;
        for query in [
            "DELETE FROM links WHERE plugin = ?1 AND page = ?2 AND variant IS NOT NULL
             AND variant NOT IN (SELECT id FROM variants WHERE plugin = ?1 AND page = ?2)",
            "DELETE FROM followed WHERE plugin = ?1 AND page = ?2 AND variant <> ''
             AND variant NOT IN (SELECT id FROM variants WHERE plugin = ?1 AND page = ?2)",
        ] {
            transaction.execute(query, [plugin.as_str(), page])?;
        }
        Ok(transaction.commit()?)
    }

    /// The variants of each scene of each plugin.
    pub(crate) fn variants(&self) -> Result<HashMap<String, BTreeMap<String, Vec<Variant>>>> {
        let connection = lock(&self.connection);
        let mut query =
            connection.prepare("SELECT plugin, page, id, title FROM variants ORDER BY position")?;
        let mut rows = query.query([])?;
        let mut all = HashMap::<String, BTreeMap<String, Vec<Variant>>>::new();
        while let Some(row) = rows.next()? {
            let pages = all.entry(row.get(0)?).or_default();
            pages.entry(row.get(1)?).or_default().push(Variant {
                id: row.get(2)?,
                title: row.get(3)?,
            });
        }
        Ok(all)
    }

    /// The plugin and the link that a scene's token opens.
    pub(crate) fn scene(&self, token: &str) -> Result<Option<(String, SceneLink)>> {
        Ok(lock(&self.connection)
            .query_row(
                "SELECT s.plugin, s.page, NULL, NULL, '', f.source FROM scenes s
                 LEFT JOIN followed f ON f.plugin = s.plugin AND f.page = s.page AND f.variant = ''
                 WHERE token = ?1
                 UNION ALL
                 SELECT v.plugin, v.page, v.id, NULL, '', f.source FROM variants v
                 LEFT JOIN followed f ON f.plugin = v.plugin AND f.page = v.page AND f.variant = v.id
                 WHERE token = ?1
                 UNION ALL
                 SELECT plugin, page, variant, id, name, source FROM links WHERE token = ?1",
                [token],
                read_link,
            )
            .optional()?)
    }

    /// Every link that the user added to the scenes of each plugin, and the main
    /// ones that follow a game of their own.
    pub(crate) fn links(&self) -> Result<HashMap<String, Vec<SceneLink>>> {
        let connection = lock(&self.connection);
        let mut query = connection.prepare(
            "SELECT plugin, page, NULLIF(variant, ''), NULL AS id, '', source FROM followed
             UNION ALL
             SELECT plugin, page, variant, id, name, source FROM links
             ORDER BY id",
        )?;
        let mut all = HashMap::<String, Vec<SceneLink>>::new();
        for row in query.query_map([], read_link)? {
            let (plugin, link) = row?;
            all.entry(plugin).or_default().push(link);
        }
        Ok(all)
    }

    /// Adds a link, or changes the one that has this `id`. The main link of a
    /// scene has none, nor any name. Returns `false` if there is no such link.
    pub(crate) fn save_link(&self, plugin: &Name, link: &SceneLink, add: bool) -> Result<bool> {
        let connection = lock(&self.connection);
        let source = link.source.as_ref().map(|source| source.0.as_str());
        let variant = link.variant.as_deref();
        let changed = match (link.id, source) {
            _ if add => connection.execute(
                "INSERT INTO links (plugin, page, variant, name, source, token)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    plugin.as_str(),
                    link.page,
                    variant,
                    link.name,
                    source,
                    new_token()
                ],
            )?,
            (Some(id), source) => connection.execute(
                "UPDATE links SET name = ?3, source = ?4 WHERE plugin = ?1 AND id = ?2",
                params![plugin.as_str(), id, link.name, source],
            )?,
            (None, Some(source)) => connection.execute(
                "INSERT INTO followed (plugin, page, variant, source) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (plugin, page, variant) DO UPDATE SET source = ?4",
                params![
                    plugin.as_str(),
                    link.page,
                    variant.unwrap_or_default(),
                    source
                ],
            )?,
            (None, None) => {
                connection.execute(
                    "DELETE FROM followed WHERE plugin = ?1 AND page = ?2 AND variant = ?3",
                    params![plugin.as_str(), link.page, variant.unwrap_or_default()],
                )?;
                1
            }
        };
        Ok(changed > 0)
    }

    pub(crate) fn remove_link(&self, plugin: &Name, id: i64) -> Result<bool> {
        let removed = lock(&self.connection).execute(
            "DELETE FROM links WHERE plugin = ?1 AND id = ?2",
            params![plugin.as_str(), id],
        )?;
        Ok(removed > 0)
    }

    /// The page of a link that the user added, and its token.
    pub(crate) fn link_token(&self, plugin: &Name, id: i64) -> Result<Option<(String, String)>> {
        Ok(lock(&self.connection)
            .query_row(
                "SELECT page, token FROM links WHERE plugin = ?1 AND id = ?2",
                params![plugin.as_str(), id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub(crate) fn set_link_token(&self, plugin: &Name, id: i64, token: &str) -> Result<()> {
        lock(&self.connection).execute(
            "UPDATE links SET token = ?3 WHERE plugin = ?1 AND id = ?2",
            params![plugin.as_str(), id, token],
        )?;
        Ok(())
    }

    /// The accounts of the user, then those that they removed.
    pub(crate) fn accounts(&self) -> Result<(Vec<Account>, Vec<Account>)> {
        let connection = lock(&self.connection);
        let mut query =
            connection.prepare("SELECT id, name, mine FROM accounts ORDER BY position")?;
        let (mut mine, mut removed) = (Vec::new(), Vec::new());
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let list = if row.get(2)? { &mut mine } else { &mut removed };
            list.push(Account {
                id: row.get(0)?,
                name: row.get(1)?,
            });
        }
        Ok((mine, removed))
    }

    /// Adds an account, or gives a new name to one that is there. Returns whether
    /// anything changed.
    pub(crate) fn add_account(&self, account: &Account) -> Result<bool> {
        let changed = lock(&self.connection).execute(
            "INSERT INTO accounts (id, name, mine) VALUES (?1, ?2, 1)
             ON CONFLICT (id) DO UPDATE SET name = ?2 WHERE ?2 IS NOT NULL AND name IS NOT ?2",
            params![account.id, account.name],
        )?;
        Ok(changed > 0)
    }

    pub(crate) fn decide_account(&self, account: &Account, mine: bool) -> Result<()> {
        lock(&self.connection).execute(
            "INSERT INTO accounts (id, name, mine) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET name = COALESCE(?2, name), mine = ?3",
            params![account.id, account.name, mine],
        )?;
        Ok(())
    }
}

/// The plugin, then the page, the variant, the `id`, the name and the game.
fn read_link(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String, SceneLink)> {
    let link = SceneLink {
        page: row.get(1)?,
        variant: row.get(2)?,
        id: row.get(3)?,
        name: row.get(4)?,
        source: row.get::<_, Option<String>>(5)?.map(SourceId),
    };
    Ok((row.get(0)?, link))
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
             ) STRICT, WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS secrets (
                 key TEXT PRIMARY KEY,
                 locked BLOB NOT NULL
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

    /// As it is in the file: see `Secrets` to open it.
    pub(crate) fn secret(&self, plugin: &Name, key: &str) -> Result<Option<Vec<u8>>> {
        let file = self.file(plugin)?;
        let query = "SELECT locked FROM secrets WHERE key = ?1";
        let locked = lock(&file).query_row(query, [key], |row| row.get(0));
        Ok(locked.optional()?)
    }

    pub(crate) fn set_secret(&self, plugin: &Name, key: &str, locked: &[u8]) -> Result<()> {
        let file = self.file(plugin)?;
        lock(&file).execute(
            "INSERT INTO secrets (key, locked) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET locked = ?2",
            params![key, locked],
        )?;
        Ok(())
    }

    pub(crate) fn delete_secret(&self, plugin: &Name, key: &str) -> Result<bool> {
        let file = self.file(plugin)?;
        let deleted = lock(&file).execute("DELETE FROM secrets WHERE key = ?1", [key])?;
        Ok(deleted > 0)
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
        registry.set_reviewed(&name("t.z"), true).unwrap();
        registry.set_reviewed(&name("t.a"), true).unwrap();
        registry.set_reviewed(&name("t.a"), false).unwrap();
        registry
            .set_scene_token(&name("t.a"), "main", "secret")
            .unwrap();
        drop(registry);

        let registry = Registry::open(&path).unwrap();
        assert_eq!(
            registry.plugins().unwrap(),
            [
                ("t.z".to_owned(), false, true),
                ("t.a".to_owned(), true, false)
            ]
        );
        assert_eq!(
            registry.scene("secret").unwrap(),
            Some(("t.a".to_owned(), SceneLink::main("main", None)))
        );
        registry.remove(&name("t.a")).unwrap();
        assert_eq!(registry.scene("secret").unwrap(), None);
    }
}
