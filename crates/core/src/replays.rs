//! The replays that the game saved on this PC.
//!
//! This only ever looks at the `.replay` files directly in the folders of the
//! game. A replay is found by its name among them: nothing that a caller gives
//! becomes part of a path.

use std::{
    collections::HashSet,
    env, fs,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use bakingcore_api::rpc::SavedReplay;
use tokio::sync::oneshot;

/// The list has to fit in one message to another PC.
const MOST_LISTED: usize = 1000;
/// The size of the header, then a checksum.
const PREFIX: usize = 8;
/// Real headers hold some tens of kilobytes.
const LONGEST_HEADER: usize = 256 * 1024;
/// Every replay has this name near its start.
const MARK: &[u8] = b"TAGame.Replay_";
const MARK_WITHIN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    #[error("this game is not followed")]
    UnknownSource,
    #[error("the PC of this game is not connected")]
    NotConnected,
    #[error("the PC of this game does not accept commands from here")]
    Refused,
    #[error("the PC of this game needs a newer BakingCore to show its replays")]
    Outdated,
    #[error("there is no such replay")]
    NotFound,
    #[error("this replay cannot be read")]
    Unreadable,
}

/// A question about the replays of a game that a [`Feed`](crate::Feed) describes.
#[derive(Debug)]
pub enum ReplayRequest {
    List(ReplayAnswer<Vec<SavedReplay>>),
    Header {
        name: String,
        answer: ReplayAnswer<Vec<u8>>,
    },
}

impl ReplayRequest {
    /// Without an answer, those who asked are told that the PC is not connected.
    pub fn fail(self, error: ReplayError) {
        match self {
            Self::List(answer) => answer.give(Err(error)),
            Self::Header { answer, .. } => answer.give(Err(error)),
        }
    }

    /// Nobody waits for the answer any more.
    pub fn is_abandoned(&self) -> bool {
        match self {
            Self::List(answer) => answer.0.is_closed(),
            Self::Header { answer, .. } => answer.0.is_closed(),
        }
    }
}

#[derive(Debug)]
pub struct ReplayAnswer<T>(pub(crate) oneshot::Sender<Result<T, ReplayError>>);

impl<T> ReplayAnswer<T> {
    pub fn give(self, outcome: Result<T, ReplayError>) {
        let _ = self.0.send(outcome);
    }
}

/// Where the game saves its replays. Its Steam and Epic versions each have their
/// own folder.
pub(crate) fn game_folders() -> Vec<PathBuf> {
    let home = env::home_dir();
    let one_drive = env::var_os("OneDrive").filter(|path| !path.is_empty());
    let proton = "steamapps/compatdata/252950/pfx/drive_c/users/steamuser/Documents";
    [
        home.as_ref().map(|home| home.join("Documents")),
        one_drive.map(|folder| PathBuf::from(folder).join("Documents")),
        home.as_ref()
            .map(|home| home.join(".steam/steam").join(proton)),
    ]
    .into_iter()
    .flatten()
    .flat_map(|documents| {
        let saved = documents.join("My Games/Rocket League/TAGame");
        ["Demos", "DemosEpic"].map(|name| saved.join(name))
    })
    .collect()
}

/// The most recent first.
pub(crate) fn list(folders: &[PathBuf]) -> Vec<SavedReplay> {
    let mut replays: Vec<_> = files(folders)
        .into_iter()
        .map(|(replay, _)| replay)
        .collect();
    replays.truncate(MOST_LISTED);
    replays
}

/// The beginning of a replay, up to the end of its header: the name, the score
/// and the goals, but not what happened in the match.
pub(crate) fn header(folders: &[PathBuf], name: &str) -> Result<Vec<u8>, ReplayError> {
    let wanted = name.to_lowercase();
    let (_, path) = files(folders)
        .into_iter()
        .find(|(replay, _)| replay.name.to_lowercase() == wanted)
        .ok_or(ReplayError::NotFound)?;
    read_header(&path).map_err(|error| {
        tracing::debug!(%error, path = %path.display(), "replay not read");
        ReplayError::Unreadable
    })
}

fn files(folders: &[PathBuf]) -> Vec<(SavedReplay, PathBuf)> {
    // A folder that does not exist has no replay.
    let entries = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten());
    let mut files: Vec<_> = entries
        .filter_map(|entry| {
            let path = entry.path();
            let extension = path.extension()?;
            if !extension.eq_ignore_ascii_case("replay") {
                return None;
            }
            let details = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
            let saved = details.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            let replay = SavedReplay {
                name: path.file_stem()?.to_str()?.to_owned(),
                saved_at: saved.as_millis() as u64,
            };
            Some((replay, path))
        })
        .collect();
    files.sort_by_key(|(replay, _)| std::cmp::Reverse(replay.saved_at));
    // The game could not tell them apart either.
    let mut seen = HashSet::new();
    files.retain(|(replay, _)| seen.insert(replay.name.to_lowercase()));
    files
}

fn read_header(path: &Path) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "this is not a replay");
    let mut file = File::open(path)?;
    let mut bytes = vec![0; PREFIX];
    file.read_exact(&mut bytes)?;
    let size = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let size = usize::try_from(size).map_err(|_| invalid())?;
    if size > LONGEST_HEADER {
        return Err(invalid());
    }
    bytes.resize(PREFIX + size, 0);
    file.read_exact(&mut bytes[PREFIX..])?;
    let start = &bytes[PREFIX..][..size.min(MARK_WITHIN)];
    let marked = start.windows(MARK.len()).any(|part| part == MARK);
    marked.then_some(bytes).ok_or_else(invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn save(folder: &Path, name: &str, bytes: &[u8], seconds: u64) {
        fs::create_dir_all(folder).unwrap();
        let path = folder.join(name);
        fs::write(&path, bytes).unwrap();
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    fn replay(header: &[u8]) -> Vec<u8> {
        let size = (header.len() as i32).to_le_bytes();
        [&size[..], &[0; 4], header, b"the match itself"].concat()
    }

    #[test]
    fn lists_replays_and_nothing_else() {
        let root = tempfile::tempdir().unwrap();
        let folders = ["steam", "epic", "missing"].map(|name| root.path().join(name));
        save(&folders[0], "old.replay", b"", 1);
        save(&folders[0], "notes.txt", b"", 9);
        save(&folders[0].join("folder.replay"), "inside.replay", b"", 9);
        save(&folders[1], "new.REPLAY", b"", 3);
        save(&folders[1], "Old.replay", b"", 2);
        let names: Vec<_> = list(&folders)
            .into_iter()
            .map(|replay| (replay.name, replay.saved_at))
            .collect();
        assert_eq!(names, [("new".into(), 3000), ("Old".into(), 2000)]);
    }

    #[test]
    fn reads_the_header_of_a_replay_only() {
        let root = tempfile::tempdir().unwrap();
        let folders = [root.path().join("game")];
        let content = b"\0\0\0\0TAGame.Replay_Soccar_TA\0goals";
        save(&folders[0], "Final.replay", &replay(content), 1);
        save(&folders[0], "secret.replay", &replay(b"something else"), 1);
        save(&folders[0], "short.replay", b"\xff\0\0\0", 1);
        save(&folders[0], "huge.replay", &[0x7f; 64], 1);
        save(root.path(), "outside.replay", &replay(content), 1);

        let whole = replay(content);
        let expected = whole[..PREFIX + content.len()].to_vec();
        assert_eq!(header(&folders, "final"), Ok(expected));
        for name in ["secret", "short", "huge"] {
            assert_eq!(header(&folders, name), Err(ReplayError::Unreadable));
        }
        let outside = root.path().join("outside");
        for name in ["../outside", outside.to_str().unwrap(), "", "final.replay"] {
            assert_eq!(header(&folders, name), Err(ReplayError::NotFound));
        }
    }
}
