//! Finds Rocket League and turns its Stats API on.
//!
//! The API is off by default. It is controlled by a text file, read when the game
//! starts:
//!
//! ```ini
//! [TAGame.MatchStatsExporter_TA]
//! Port=49123
//! WebPort=49124
//! PacketSendRate=30
//! ```
//!
//! There are two of them. The one in the game's folder is a model. The game copies
//! it to the documents of the user, reads the copy, and makes it again from the
//! model after some updates. So the copy says what is on, and both are changed.
//!
//! Nothing here changes a file on its own: the app shows the user what
//! [`GameConfig::read`] found, and calls [`GameConfig::enable`] once they agree.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use bakingcore_protocol::{DEFAULT_TCP_PORT, DEFAULT_WEBSOCKET_PORT, MAX_PACKET_SEND_RATE};
use serde_json::Value;

use crate::connection::GameAddress;

const SECTION: &str = "TAGame.MatchStatsExporter_TA";
/// The game's reference names the first, or the second if it does not exist.
const FILES: [&str; 2] = ["TAStatsAPI.ini", "DefaultStatsAPI.ini"];
const BACKUP_SUFFIX: &str = ".bakingcore-backup";
/// Name of the game in the Epic Games launcher.
const EPIC_APP: &str = "Sugar";
/// Bytes of the game's log that are enough to hold its folder.
const LOG_START: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum GameConfigError {
    #[error("no Stats API file in {0}: the game may be out of date, or this is not its folder")]
    NoFile(PathBuf),
    #[error("the packet rate must be between 1 and {MAX_PACKET_SEND_RATE}")]
    Rate,
    #[error("there is no backup to restore")]
    NoBackup,
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

/// What the file currently says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatsApiSettings {
    /// States per second. Zero turns the API off.
    pub packet_rate: f64,
    /// Zero turns the TCP socket off.
    pub tcp_port: u16,
    /// Zero turns the WebSocket off.
    pub websocket_port: u16,
}

impl StatsApiSettings {
    pub fn is_enabled(&self) -> bool {
        self.packet_rate > 0.0 && (self.tcp_port != 0 || self.websocket_port != 0)
    }

    /// Where to connect once the game runs with these settings.
    pub fn address(&self) -> GameAddress {
        GameAddress {
            websocket_port: (self.websocket_port != 0).then_some(self.websocket_port),
            tcp_port: (self.tcp_port != 0).then_some(self.tcp_port),
            ..GameAddress::default()
        }
    }
}

/// The Stats API files of one installation of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameConfig {
    /// The file that the game reads.
    file: ConfigFile,
    /// The one it is made from, when it is not the same.
    model: Option<ConfigFile>,
}

impl GameConfig {
    /// `folder` contains `TAGame`. It is the one of the game, or the one that the
    /// game keeps in the documents.
    pub fn open(folder: &Path) -> Result<Self, GameConfigError> {
        // Only the game itself goes with the documents, not a copy of its files.
        let is_game = folder.join("Binaries/Win64/RocketLeague.exe").is_file();
        let documents = is_game.then(documents_folder).flatten();
        Self::open_with(folder, documents.as_deref())
    }

    fn open_with(folder: &Path, documents: Option<&Path>) -> Result<Self, GameConfigError> {
        let own = ConfigFile::find(folder);
        let (file, model) = match (documents.and_then(ConfigFile::find), own) {
            (Some(copy), model) => (copy, model),
            (None, Some(file)) => (file, None),
            (None, None) => return Err(GameConfigError::NoFile(folder.to_owned())),
        };
        Ok(Self { file, model })
    }

    /// The file that the game reads.
    pub fn path(&self) -> &Path {
        &self.file.path
    }

    pub fn read(&self) -> Result<StatsApiSettings, GameConfigError> {
        self.file.read()
    }

    /// Turns the API on, after saving the original files next to them. Ports that
    /// are already set are kept. Returns whether what the game reads had to
    /// change, in which case the game must be restarted.
    pub fn enable(&self, packet_rate: u32) -> Result<bool, GameConfigError> {
        let changed = self.file.enable(packet_rate)?;
        // Windows may protect the model. The game is on without it, until an
        // update makes the file again.
        if let Some(model) = &self.model
            && let Err(error) = model.enable(packet_rate)
        {
            tracing::warn!(%error, "the model of the game's settings file cannot be changed");
        }
        Ok(changed)
    }

    /// Puts back the files as they were before [`enable`](Self::enable).
    pub fn restore(&self) -> Result<(), GameConfigError> {
        let Some(model) = &self.model else {
            return self.file.restore();
        };
        match (self.file.restore(), model.restore()) {
            // The game made its file from a model that was already on.
            (Err(GameConfigError::NoBackup), Ok(())) => self.file.disable(),
            (Ok(()), Err(GameConfigError::NoBackup)) => Ok(()),
            (file, model) => file.and(model),
        }
    }

    pub fn has_backup(&self) -> bool {
        self.file.has_backup() || self.model.as_ref().is_some_and(ConfigFile::has_backup)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfigFile {
    path: PathBuf,
}

impl ConfigFile {
    fn find(folder: &Path) -> Option<Self> {
        let folder = folder.join("TAGame").join("Config");
        FILES
            .iter()
            .map(|name| folder.join(name))
            .find(|path| path.is_file())
            .map(|path| Self { path })
    }

    fn read(&self) -> Result<StatsApiSettings, GameConfigError> {
        Ok(settings(&self.load()?.text))
    }

    /// Returns whether the file had to change.
    fn enable(&self, packet_rate: u32) -> Result<bool, GameConfigError> {
        if !(1..=MAX_PACKET_SEND_RATE).contains(&packet_rate) {
            return Err(GameConfigError::Rate);
        }
        let file = self.load()?;
        let current = settings(&file.text);
        let mut text = file.text.clone();
        if current.packet_rate != f64::from(packet_rate) {
            text = set(&text, "PacketSendRate", &packet_rate.to_string());
        }
        if current.tcp_port == 0 && current.websocket_port == 0 {
            text = set(&text, "Port", &DEFAULT_TCP_PORT.to_string());
            text = set(&text, "WebPort", &DEFAULT_WEBSOCKET_PORT.to_string());
        }
        if text == file.text {
            return Ok(false);
        }

        // While the API is on, an existing backup holds the true original. If it
        // is off again, an update of the game has brought its own file back, which
        // may have more in it than the one saved before.
        let backup = self.backup_path();
        if !backup.exists() || !current.is_enabled() {
            fs::copy(&self.path, &backup).map_err(at(&backup))?;
        }
        self.store(&file.encoding.encode(&text))?;
        Ok(true)
    }

    fn disable(&self) -> Result<(), GameConfigError> {
        let file = self.load()?;
        let text = set(&file.text, "PacketSendRate", "0");
        self.store(&file.encoding.encode(&text))
    }

    /// Puts back the file as it was before [`enable`](Self::enable).
    fn restore(&self) -> Result<(), GameConfigError> {
        let backup = self.backup_path();
        let original = match fs::read(&backup) {
            Ok(original) => original,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(GameConfigError::NoBackup);
            }
            Err(error) => return Err(at(&backup)(error)),
        };
        self.store(&original)?;
        fs::remove_file(&backup).map_err(at(&backup))
    }

    fn has_backup(&self) -> bool {
        self.backup_path().exists()
    }

    fn backup_path(&self) -> PathBuf {
        let mut path = self.path.clone().into_os_string();
        path.push(BACKUP_SUFFIX);
        path.into()
    }

    fn load(&self) -> Result<TextFile, GameConfigError> {
        let bytes = fs::read(&self.path).map_err(at(&self.path))?;
        Ok(TextFile::decode(&bytes))
    }

    /// Writes to a second file first, so that a crash cannot leave the game with
    /// half a configuration.
    fn store(&self, bytes: &[u8]) -> Result<(), GameConfigError> {
        let mut temporary = self.path.clone().into_os_string();
        temporary.push(".bakingcore-tmp");
        let temporary = PathBuf::from(temporary);

        let write = || {
            let mut file = fs::File::create(&temporary)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            fs::rename(&temporary, &self.path)
        };
        write().map_err(|source| {
            let _ = fs::remove_file(&temporary);
            at(&self.path)(source)
        })
    }
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> GameConfigError {
    let path = path.to_owned();
    |source| GameConfigError::Io { path, source }
}

/// Unreal Engine files are found in plain text and in UTF-16.
#[derive(Clone, Copy)]
enum Encoding {
    Utf8 {
        mark: bool,
    },
    Utf16Le,
    /// Neither: each byte is kept as one character, so nothing is damaged.
    Bytes,
}

struct TextFile {
    encoding: Encoding,
    text: String,
}

impl TextFile {
    fn decode(bytes: &[u8]) -> Self {
        if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE])
            && rest.len() % 2 == 0
            && let Ok(text) = String::from_utf16(
                &rest
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes(*pair))
                    .collect::<Vec<_>>(),
            )
        {
            return Self {
                encoding: Encoding::Utf16Le,
                text,
            };
        }
        let unmarked = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]);
        match std::str::from_utf8(unmarked.unwrap_or(bytes)) {
            Ok(text) => Self {
                encoding: Encoding::Utf8 {
                    mark: unmarked.is_some(),
                },
                text: text.to_owned(),
            },
            Err(_) => Self {
                encoding: Encoding::Bytes,
                text: bytes.iter().map(|&byte| char::from(byte)).collect(),
            },
        }
    }
}

impl Encoding {
    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 { mark } => {
                let mut bytes = if mark { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
                bytes.extend_from_slice(text.as_bytes());
                bytes
            }
            Self::Utf16Le => [0xFF, 0xFE]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
            Self::Bytes => text.chars().map(|c| c as u8).collect(),
        }
    }
}

fn settings(text: &str) -> StatsApiSettings {
    let port = |key, default| match get(text, key) {
        Some(value) => value.parse().unwrap_or(0),
        None => default,
    };
    StatsApiSettings {
        packet_rate: get(text, "PacketSendRate")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.0),
        tcp_port: port("Port", DEFAULT_TCP_PORT),
        websocket_port: port("WebPort", DEFAULT_WEBSOCKET_PORT),
    }
}

/// Lines of the file, each with whether it belongs to the API's section.
fn lines(text: &str) -> impl Iterator<Item = (bool, &str)> {
    let mut inside = false;
    text.split_inclusive('\n').map(move |line| {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix('[') {
            inside = name
                .strip_suffix(']')
                .is_some_and(|name| name.trim().eq_ignore_ascii_case(SECTION));
            return (false, line);
        }
        (inside, line)
    })
}

/// The value given to `key` by a line such as `Port=49123 ; comment`.
fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (name, value) = line.split_once('=')?;
    if !name.trim().eq_ignore_ascii_case(key) {
        return None;
    }
    Some(value.split(';').next().unwrap_or_default().trim())
}

fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    lines(text)
        .filter(|(inside, _)| *inside)
        .filter_map(|(_, line)| value_of(line, key))
        .last()
}

/// Changes one value and leaves the rest of the file as it is.
fn set(text: &str, key: &str, value: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let entry = format!("{key}={value}{newline}");

    if get(text, key).is_some() {
        return lines(text)
            .map(|(inside, line)| match value_of(line, key) {
                Some(_) if inside => entry.as_str(),
                _ => line,
            })
            .collect();
    }

    let header = format!("[{SECTION}]");
    let mut result = String::with_capacity(text.len() + 64);
    let mut added = false;
    for line in text.split_inclusive('\n') {
        result.push_str(line);
        if !added && line.trim().eq_ignore_ascii_case(&header) {
            if !line.ends_with('\n') {
                result.push_str(newline);
            }
            result.push_str(&entry);
            added = true;
        }
    }
    if !added {
        if !result.is_empty() && !result.ends_with('\n') {
            result.push_str(newline);
        }
        result.push_str(&header);
        result.push_str(newline);
        result.push_str(&entry);
    }
    result
}

/// Looks for the game where Steam, Epic Games and Heroic install it, and where
/// it last ran on Windows. Without any, gives the folder that the game keeps in the
/// documents. The user can always point to another folder.
pub fn find_installations() -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    for steam in steam_folders() {
        let list = steam.join("steamapps").join("libraryfolders.vdf");
        let list = fs::read_to_string(list).unwrap_or_default();
        for library in library_folders(&list).chain([steam]) {
            found.insert(library.join("steamapps/common/rocketleague"));
        }
    }
    found.extend(epic_installations());
    found.extend(heroic_installations());
    found.extend(last_run());

    // The same folder can be reached by several paths, through links.
    let mut seen = BTreeSet::new();
    let found: Vec<_> = found
        .into_iter()
        .filter(|path| path.join("TAGame").is_dir())
        .filter(|path| seen.insert(fs::canonicalize(path).unwrap_or_else(|_| path.clone())))
        .collect();
    if found.is_empty() {
        return documents_folder().into_iter().collect();
    }
    found
}

/// The folder that the user meant: people also pick one inside it, or the one
/// that holds it.
pub fn folder_from(chosen: &Path) -> Option<PathBuf> {
    let inside = [
        "rocketleague",
        "Epic Games/rocketleague",
        "steamapps/common/rocketleague",
        "common/rocketleague",
        "Rocket League",
        "My Games/Rocket League",
    ]
    .map(|path| chosen.join(path));
    chosen
        .ancestors()
        .map(Path::to_owned)
        .chain(inside)
        .find(|folder| GameConfig::open(folder).is_ok())
}

/// Where the game can keep the settings of the user on Windows. The
/// documents can be elsewhere than usual, such as in OneDrive.
fn documents_folders() -> impl Iterator<Item = PathBuf> {
    registered(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
        "Personal",
    )
    .into_iter()
    .chain(folder("USERPROFILE").map(|home| home.join("Documents")))
    .map(|documents| documents.join("My Games").join("Rocket League"))
}

/// The one of these folders that has the Stats API file.
pub fn documents_folder() -> Option<PathBuf> {
    documents_folders().find(|folder| ConfigFile::find(folder).is_some())
}

fn folder(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// A folder written in the registry, under the machine or under the user.
#[cfg(windows)]
fn registered(key: &str, value: &str) -> Vec<PathBuf> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    [LOCAL_MACHINE, CURRENT_USER]
        .into_iter()
        .filter_map(|root| root.open(key).ok()?.get_string(value).ok())
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(windows))]
fn registered(_key: &str, _value: &str) -> Vec<PathBuf> {
    Vec::new()
}

fn steam_folders() -> Vec<PathBuf> {
    // Steam itself can be on another drive, which only the registry tells.
    let registered = registered(r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath")
        .into_iter()
        .chain(registered(r"Software\Valve\Steam", "SteamPath"));
    let windows = ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(folder)
        .map(|programs| programs.join("Steam"));
    let linux = folder("HOME").into_iter().flat_map(|home| {
        [
            ".local/share/Steam",
            ".steam/steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ]
        .map(|path| home.join(path))
    });
    registered.chain(windows).chain(linux).collect()
}

/// Reads lines such as `"path"  "D:\\SteamLibrary"`.
fn library_folders(list: &str) -> impl Iterator<Item = PathBuf> {
    list.lines().filter_map(|line| {
        let mut parts = line.trim().splitn(4, '"');
        let key = parts.nth(1)?;
        let value = parts.nth(1)?.strip_suffix('"')?;
        key.eq_ignore_ascii_case("path")
            .then(|| PathBuf::from(value.replace("\\\\", "\\")))
    })
}

fn epic_installations() -> Vec<PathBuf> {
    let data = folder("ProgramData").map(|data| data.join("Epic"));
    let launcher = registered(
        r"SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher",
        "AppDataPath",
    );
    let usual = data
        .iter()
        .map(|data| data.join("EpicGamesLauncher").join("Data"));
    let manifests = launcher
        .into_iter()
        .chain(usual)
        .filter_map(|data| fs::read_dir(data.join("Manifests")).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "item"))
        .filter_map(|path| read_json(&path));

    // The launcher also keeps one list of everything, when manifests are lost.
    let list = data
        .iter()
        .map(|data| data.join("UnrealEngineLauncher/LauncherInstalled.dat"))
        .filter_map(|path| read_json(&path))
        .filter_map(|mut list| match list["InstallationList"].take() {
            Value::Array(games) => Some(games),
            _ => None,
        })
        .flatten();

    // The launcher rewritten in 2026 keeps its records with the user's own files.
    let rewritten = registered(r"Software\Epic Games\EpicGamesLauncher", "AppDataPath")
        .into_iter()
        .chain(folder("LOCALAPPDATA").map(|data| data.join("com.epicgames.eglv2")))
        .filter_map(|data| fs::read(data.join("installations.jsonl")).ok())
        .flat_map(|records| epic_records(&TextFile::decode(&records).text));

    // Where the launchers propose to install, when they wrote nothing we can read.
    let proposed = ["ProgramFiles", "USERPROFILE"]
        .into_iter()
        .filter_map(folder)
        .map(|parent| parent.join("Epic Games").join("rocketleague"));

    manifests
        .chain(list)
        .filter_map(|game| epic_location(&game))
        .chain(rewritten)
        .chain(proposed)
        .collect()
}

/// Each line is an object, added when an installation changes: the last one that
/// has its `installationId` counts. The first line is a header.
fn epic_records(records: &str) -> Vec<PathBuf> {
    let mut found = BTreeMap::new();
    for line in records.lines() {
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(id) = record["installationId"].as_str() else {
            continue;
        };
        found.remove(id);
        if record["artifactId"] == EPIC_APP
            && let Some(folder) = record["dir"].as_str()
        {
            found.insert(id.to_owned(), PathBuf::from(folder));
        }
    }
    found.into_values().collect()
}

fn epic_location(game: &Value) -> Option<PathBuf> {
    if game["AppName"] != EPIC_APP {
        return None;
    }
    game["InstallLocation"].as_str().map(PathBuf::from)
}

fn heroic_installations() -> Vec<PathBuf> {
    let windows = folder("APPDATA").map(|data| data.join("heroic"));
    let home = folder("HOME").or_else(|| folder("USERPROFILE"));
    let linux = home.iter().flat_map(|home| {
        [
            ".config/heroic",
            ".var/app/com.heroicgameslauncher.hgl/config/heroic",
        ]
        .map(|path| home.join(path))
    });
    let legendary = home.iter().map(|home| home.join(".config/legendary"));
    windows
        .into_iter()
        .chain(linux)
        .map(|heroic| heroic.join("legendaryConfig/legendary"))
        .chain(legendary)
        .filter_map(|folder| read_json(&folder.join("installed.json")))
        .filter_map(|games| games[EPIC_APP]["install_path"].as_str().map(PathBuf::from))
        .collect()
}

/// The game writes its own folder at the top of its log, whatever launched it.
fn last_run() -> Vec<PathBuf> {
    documents_folders()
        .map(|folder| folder.join("TAGame").join("Logs").join("Launch.log"))
        .filter_map(|log| {
            let mut start = Vec::new();
            let log = fs::File::open(log).ok()?;
            log.take(LOG_START).read_to_end(&mut start).ok()?;
            logged_folder(&start)
        })
        .collect()
}

/// Reads `Init: Base directory: D:\rocketleague\Binaries\Win64\`.
fn logged_folder(log: &[u8]) -> Option<PathBuf> {
    log.split(|&byte| byte == b'\n').find_map(|line| {
        let line = TextFile::decode(line).text;
        let (_, folder) = line.split_once("Init: Base directory: ")?;
        let folder = folder.trim().trim_end_matches('\\');
        folder.rsplitn(3, '\\').nth(2).map(PathBuf::from)
    })
}

fn read_json(path: &Path) -> Option<Value> {
    let text = TextFile::decode(&fs::read(path).ok()?).text;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL: &str = "; Stats\r\n[TAGame.MatchStatsExporter_TA]\r\nPort=50000 ; mine\r\nPacketSendRate=0\r\n\r\n[Other]\r\nPacketSendRate=7\r\n";

    fn install(file: &str, content: &[u8]) -> (tempfile::TempDir, GameConfig) {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("TAGame/Config");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join(file), content).unwrap();
        let game = GameConfig::open(folder.path()).unwrap();
        (folder, game)
    }

    #[test]
    fn changes_one_line_and_restores_the_original() {
        let (_folder, game) = install("TAStatsAPI.ini", ORIGINAL.as_bytes());
        assert!(!game.read().unwrap().is_enabled());

        assert!(game.enable(60).unwrap());
        assert_eq!(
            fs::read_to_string(game.path()).unwrap(),
            ORIGINAL.replace("PacketSendRate=0", "PacketSendRate=60")
        );
        let settings = game.read().unwrap();
        assert!(settings.is_enabled());
        assert_eq!(settings.address().tcp_port, Some(50000));
        assert_eq!(settings.address().websocket_port, Some(49124));

        assert!(!game.enable(60).unwrap());
        assert!(game.enable(120).unwrap());
        game.restore().unwrap();
        assert_eq!(fs::read_to_string(game.path()).unwrap(), ORIGINAL);
        assert!(matches!(game.restore(), Err(GameConfigError::NoBackup)));
    }

    #[test]
    fn saves_the_file_brought_by_an_update_of_the_game() {
        let (_folder, game) = install("TAStatsAPI.ini", ORIGINAL.as_bytes());
        assert!(game.enable(60).unwrap());

        let updated = format!("{ORIGINAL}New=1\r\n");
        fs::write(game.path(), &updated).unwrap();
        assert!(game.enable(60).unwrap());
        assert!(game.enable(120).unwrap());
        game.restore().unwrap();
        assert_eq!(fs::read_to_string(game.path()).unwrap(), updated);
    }

    #[test]
    fn changes_the_file_that_the_game_reads_and_its_model() {
        let (game, model) = install("DefaultStatsAPI.ini", ORIGINAL.as_bytes());
        let (documents, copy) = install("TAStatsAPI.ini", ORIGINAL.as_bytes());
        let both = GameConfig::open_with(game.path(), Some(documents.path())).unwrap();
        assert_eq!(both.path(), copy.path());

        // Only the file that is read says whether the game shares its matches.
        model.enable(60).unwrap();
        assert!(!both.read().unwrap().is_enabled());
        assert!(both.enable(60).unwrap());
        assert!(copy.read().unwrap().is_enabled());
        both.restore().unwrap();
        for file in [&copy, &model] {
            assert_eq!(fs::read_to_string(file.path()).unwrap(), ORIGINAL);
        }
        assert!(!both.has_backup());

        // The game made its file from a model that was on.
        model.enable(60).unwrap();
        fs::copy(model.path(), copy.path()).unwrap();
        both.restore().unwrap();
        assert!(!both.read().unwrap().is_enabled());
        assert!(!model.read().unwrap().is_enabled());
        assert!(matches!(both.restore(), Err(GameConfigError::NoBackup)));
    }

    #[test]
    fn finds_the_folder_around_the_chosen_one() {
        let parent = tempfile::tempdir().unwrap();
        let game = parent.path().join("Epic Games").join("rocketleague");
        let config = game.join("TAGame").join("Config");
        fs::create_dir_all(&config).unwrap();
        assert_eq!(folder_from(&game), None);
        fs::write(config.join("DefaultStatsAPI.ini"), ORIGINAL).unwrap();
        for chosen in [parent.path(), game.parent().unwrap(), &game, &config] {
            assert_eq!(folder_from(chosen).as_deref(), Some(game.as_path()));
        }
    }

    #[test]
    fn keeps_the_encoding() {
        let text = "[TAGame.MatchStatsExporter_TA]\r\nPacketSendRate=0\r\n; é";
        for encoding in [
            Encoding::Utf8 { mark: true },
            Encoding::Utf16Le,
            Encoding::Bytes,
        ] {
            let (_folder, game) = install("TAStatsAPI.ini", &encoding.encode(text));
            assert!(game.enable(30).unwrap());
            assert_eq!(
                fs::read(game.path()).unwrap(),
                encoding.encode(&text.replace("=0", "=30"))
            );
        }
    }

    #[test]
    fn completes_a_file_with_missing_parts() {
        let (_folder, game) = install("DefaultStatsAPI.ini", b"[Other]\nA=1");
        assert!(game.enable(30).unwrap());
        assert_eq!(
            fs::read_to_string(game.path()).unwrap(),
            "[Other]\nA=1\n[TAGame.MatchStatsExporter_TA]\nPacketSendRate=30\n"
        );

        let off = "[TAGame.MatchStatsExporter_TA]\nPort=0\nWebPort=0\nPacketSendRate=30\n";
        let (_folder, game) = install("TAStatsAPI.ini", off.as_bytes());
        assert!(!game.read().unwrap().is_enabled());
        assert!(game.enable(30).unwrap());
        assert_eq!(game.read().unwrap().address(), GameAddress::default());
    }

    #[test]
    fn refuses_what_it_cannot_do() {
        let folder = tempfile::tempdir().unwrap();
        assert!(matches!(
            GameConfig::open(folder.path()),
            Err(GameConfigError::NoFile(_))
        ));
        let (_folder, game) = install("TAStatsAPI.ini", ORIGINAL.as_bytes());
        for rate in [0, 121] {
            assert!(matches!(game.enable(rate), Err(GameConfigError::Rate)));
        }
    }

    #[test]
    fn reads_what_the_epic_launcher_writes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.item");
        let text = r#"{"AppName":"Sugar","InstallLocation":"D:\\Jeux\\rocketleague"}"#;
        for encoding in [
            Encoding::Utf8 { mark: false },
            Encoding::Utf8 { mark: true },
            Encoding::Utf16Le,
        ] {
            fs::write(&path, encoding.encode(text)).unwrap();
            assert_eq!(
                epic_location(&read_json(&path).unwrap()),
                Some(PathBuf::from(r"D:\Jeux\rocketleague"))
            );
        }
        let other = serde_json::json!({"AppName": "Fortnite", "InstallLocation": "D:\\Fortnite"});
        assert_eq!(epic_location(&other), None);
    }

    #[test]
    fn reads_the_records_of_the_rewritten_epic_launcher() {
        let records = r#"{"version":1,"writtenAt":"2026-12-03T16:56:12Z","entries":0}
{"installationId":"A","complete":true,"dir":"C:\\Old","artifactId":"Sugar"}
{"installationId":"B","complete":true,"dir":"C:\\Fortnite","artifactId":"Fortnite"}
{"installationId":"C","complete":false,"dir":"D:\\Epic Games\\rocketleague","artifactId":"Sugar"}
{"installationId":"C","complete":true,"dir":"D:\\Epic Games\\rocketleague","artifactId":"Sugar"}
{"installationId":"A","writtenAt":"2026-12-04T10:00:00Z","deleted":true}
{"installationId":"D","comp"#;
        assert_eq!(
            epic_records(records),
            [PathBuf::from(r"D:\Epic Games\rocketleague")]
        );
    }

    #[test]
    fn reads_the_folder_in_the_log_of_the_game() {
        let log = "Log: Log file open, 10/05/2025 10:28:26\r\nInit: Base directory: D:\\Jeux vidéo\\rocketleague\\Binaries\\Win64\\\r\n[0000.98] Log: Purging\r\n";
        assert_eq!(
            logged_folder(log.as_bytes()),
            Some(PathBuf::from("D:\\Jeux vidéo\\rocketleague"))
        );
        assert_eq!(logged_folder(b"Log: Log file open\r\n"), None);
        assert_eq!(logged_folder(b"Init: Base directory: \r\n"), None);
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_registry() {
        let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders";
        assert!(registered(key, "Personal")[0].is_absolute());
        assert!(registered(key, "Nothing").is_empty());
    }

    #[test]
    fn reads_steam_libraries() {
        let list = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Steam Library\"\n\t\t\"label\"\t\t\"\"\n";
        let folders: Vec<_> = library_folders(list).collect();
        assert_eq!(folders, [PathBuf::from("D:\\Steam Library")]);
    }
}
