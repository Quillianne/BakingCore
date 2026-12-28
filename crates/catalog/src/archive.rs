//! The package of a plugin: a ZIP file with what it needs to run, and nothing
//! else.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
};

use bakingcore_api::{
    manifest::{Contract, Logic, MANIFEST_FILE, Manifest},
    names::InnerPath,
};
use serde::de::DeserializeOwned;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter, write::SimpleFileOptions};

/// Extension of the files that hold a package.
pub const EXTENSION: &str = "baking";
/// The largest package accepted.
pub const MAX_SIZE: u64 = 256 * 1024 * 1024;
/// What a package can hold once unpacked, against files made to fill the disk.
const MAX_CONTENT: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 20_000;

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("this is not a plugin package: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("the package cannot be read: {0}")]
    Read(#[from] io::Error),
    #[error("the manifest or a contract is not valid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0} is a link, which a plugin cannot have")]
    Link(PathBuf),
    #[error("`{0}` cannot be the name of a file in a package")]
    Name(String),
    #[error("the package is too large")]
    TooLarge,
}

/// The files of a package, by path.
#[derive(Debug, Clone, PartialEq)]
pub struct Archive {
    pub manifest: Manifest,
    files: BTreeMap<String, Vec<u8>>,
}

impl Archive {
    /// Takes from a folder what the manifest mentions, with the licence and the
    /// presentation. [`missing`](Self::missing) tells what was not there.
    pub fn from_folder(folder: &Path) -> Result<Self, ArchiveError> {
        let read = |path: &Path| fs::read(path).map_err(at(path));
        let bytes = read(&folder.join(MANIFEST_FILE))?;
        let manifest: Manifest = parse(&bytes)?;

        let mut paths = BTreeSet::from([MANIFEST_FILE.to_owned()]);
        for entry in fs::read_dir(folder).map_err(at(folder))? {
            let entry = entry.map_err(at(folder))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let upper = name.to_uppercase();
            let useful = ["LICENSE", "LICENCE", "COPYING", "NOTICE", "README"]
                .iter()
                .any(|start| upper.starts_with(start));
            if useful && entry.path().is_file() {
                paths.insert(name);
            }
        }
        let mentioned = programs(&manifest)
            .into_iter()
            .chain([&manifest.web])
            .chain(&manifest.provides)
            .chain(&manifest.files);
        for path in mentioned {
            collect(folder, path.as_str(), &mut paths)?;
        }

        let mut files = BTreeMap::new();
        for path in paths {
            let content = read(&folder.join(&path))?;
            files.insert(path, content);
        }
        Ok(Self { manifest, files })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let mut zip = ZipArchive::new(Cursor::new(bytes))?;
        if zip.len() > MAX_FILES {
            return Err(ArchiveError::TooLarge);
        }
        let mut files = BTreeMap::new();
        let mut left = MAX_CONTENT;
        for index in 0..zip.len() {
            let entry = zip.by_index(index)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name()?.into_owned();
            // Nothing may be written outside the folder of the plugin.
            if entry.is_symlink() || name.parse::<InnerPath>().is_err() {
                return Err(ArchiveError::Name(name));
            }
            let mut content = Vec::new();
            // The size that the file announces could be a lie.
            let size = entry.take(left + 1).read_to_end(&mut content)? as u64;
            left = left.checked_sub(size).ok_or(ArchiveError::TooLarge)?;
            files.insert(name, content);
        }
        let manifest = files
            .get(MANIFEST_FILE)
            .ok_or_else(|| ArchiveError::Name(format!("{MANIFEST_FILE} (absent)")))?;
        Ok(Self {
            manifest: parse(manifest)?,
            files,
        })
    }

    /// The same files always give the same bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ArchiveError> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(DateTime::default())
            .unix_permissions(0o644);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (path, content) in &self.files {
            zip.start_file(path.as_str(), options)?;
            zip.write_all(content)?;
        }
        Ok(zip.finish()?.into_inner())
    }

    /// Writes the files in a folder that does not exist yet.
    pub fn unpack(&self, folder: &Path) -> Result<(), ArchiveError> {
        for (path, content) in &self.files {
            let target = folder.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(at(parent))?;
            }
            // Fails if two names differ only by their case on Windows.
            fs::File::create_new(&target)
                .and_then(|mut file| file.write_all(content))
                .map_err(at(&target))?;
        }
        for program in programs(&self.manifest) {
            allow_running(&folder.join(program.as_str()))?;
        }
        Ok(())
    }

    /// Paths and sizes.
    pub fn files(&self) -> impl Iterator<Item = (&str, usize)> {
        self.files.iter().map(|(path, c)| (path.as_str(), c.len()))
    }

    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    /// The contracts that the plugin provides.
    pub fn contracts(&self) -> Result<Vec<Contract>, ArchiveError> {
        let provides = self.manifest.provides.iter();
        let files = provides.filter_map(|path| self.file(path.as_str()));
        files.map(|bytes| Ok(parse(bytes)?)).collect()
    }

    /// What the manifest mentions and the package does not hold.
    pub fn missing(&self) -> Vec<String> {
        let manifest = &self.manifest;
        let pages = manifest.pages.values();
        let pages = pages.map(|page| format!("{}/{}", manifest.web, page.file));
        let others = programs(manifest)
            .into_iter()
            .chain(&manifest.provides)
            .chain(&manifest.files);
        others
            .map(ToString::to_string)
            .chain(pages)
            .filter(|path| !self.holds(path))
            .collect()
    }

    /// Adds what only exists in the same plugin built on another system.
    pub fn add_from(&mut self, other: Self) {
        for (path, content) in other.files {
            self.files.entry(path).or_insert(content);
        }
    }

    pub fn holds(&self, path: &str) -> bool {
        let folder = format!("{path}/");
        self.files.contains_key(path) || self.files.keys().any(|file| file.starts_with(&folder))
    }
}

/// The programs of the process, for every system.
fn programs(manifest: &Manifest) -> Vec<&InnerPath> {
    match &manifest.logic {
        Some(Logic::Node(file)) => vec![file],
        Some(Logic::Executable(programs)) => {
            let programs = [&programs.windows, &programs.linux, &programs.macos];
            programs.into_iter().flatten().collect()
        }
        None => Vec::new(),
    }
}

fn collect(folder: &Path, path: &str, paths: &mut BTreeSet<String>) -> Result<(), ArchiveError> {
    let full = folder.join(path);
    let kind = match fs::symlink_metadata(&full) {
        Ok(metadata) => metadata.file_type(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(ArchiveError::Io { path: full, source }),
    };
    if kind.is_symlink() {
        return Err(ArchiveError::Link(full));
    }
    if kind.is_file() {
        paths.insert(path.to_owned());
        return Ok(());
    }
    for entry in fs::read_dir(&full).map_err(at(&full))? {
        let name = entry.map_err(at(&full))?.file_name();
        let name = name.to_string_lossy();
        if name.parse::<InnerPath>().is_err() {
            return Err(ArchiveError::Name(name.into_owned()));
        }
        collect(folder, &format!("{path}/{name}"), paths)?;
    }
    Ok(())
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    // Editors on Windows may add this mark at the beginning.
    serde_json::from_slice(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes))
}

/// A package made on Windows does not say which files are programs.
#[cfg(unix)]
fn allow_running(path: &Path) -> Result<(), ArchiveError> {
    use std::os::unix::fs::PermissionsExt;

    match fs::set_permissions(path, fs::Permissions::from_mode(0o755)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(at(path)(error)),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
fn allow_running(_: &Path) -> Result<(), ArchiveError> {
    Ok(())
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> ArchiveError {
    let path = path.to_owned();
    |source| ArchiveError::Io { path, source }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "id": "test.pack", "name": "Pack", "version": "1.0.0", "api": 1,
        "author": "a", "license": "MIT",
        "logic": { "executable": { "windows": "bin/a.exe", "linux": "bin/a" } },
        "pages": { "main": { "kind": "panel", "title": "Main", "file": "index.html" } },
        "files": ["sounds"]
    }"#;

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (path, content) in files {
            let path = folder.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        folder
    }

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (path, content) in files {
            zip.start_file(*path, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn holds_only_what_is_useful() {
        let source = folder(&[
            ("baking.json", MANIFEST),
            ("LICENSE", "MIT"),
            ("bin/a", "linux"),
            ("web/index.html", "page"),
            ("web/js/main.js", "script"),
            ("sounds/horn.ogg", "horn"),
            ("src/main.rs", "source"),
            ("secret.env", "secret"),
        ]);
        let archive = Archive::from_folder(source.path()).unwrap();
        let names: Vec<_> = archive.files().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            [
                "LICENSE",
                "baking.json",
                "bin/a",
                "sounds/horn.ogg",
                "web/index.html",
                "web/js/main.js"
            ]
        );
        assert_eq!(archive.missing(), ["bin/a.exe"]);

        let bytes = archive.to_bytes().unwrap();
        assert_eq!(bytes, archive.to_bytes().unwrap());
        let read = Archive::from_bytes(&bytes).unwrap();
        assert_eq!(read, archive);

        let target = source.path().join("target");
        read.unpack(&target).unwrap();
        assert_eq!(fs::read_to_string(target.join("bin/a")).unwrap(), "linux");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path| target.join(path).metadata().unwrap().permissions().mode();
            assert_eq!(mode("bin/a") & 0o111, 0o111);
            assert_eq!(mode("web/index.html") & 0o111, 0);
        }
    }

    #[test]
    fn joins_the_programs_of_two_systems() {
        let page = ("web/index.html", "page");
        let sound = ("sounds/horn.ogg", "horn");
        let linux = folder(&[("baking.json", MANIFEST), ("bin/a", "linux"), page, sound]);
        let windows = folder(&[("baking.json", MANIFEST), ("bin/a.exe", "windows"), page]);
        let mut archive = Archive::from_folder(linux.path()).unwrap();
        archive.add_from(Archive::from_folder(windows.path()).unwrap());
        assert!(archive.missing().is_empty());
    }

    #[test]
    fn refuses_files_outside_the_plugin() {
        for name in ["../evil", "/etc/evil", "C:/evil", "a\\..\\evil", "a//b"] {
            let bytes = zip(&[("baking.json", MANIFEST), (name, "evil")]);
            assert!(Archive::from_bytes(&bytes).is_err(), "{name}");
        }
        assert!(Archive::from_bytes(&zip(&[("other", "")])).is_err());
        assert!(Archive::from_bytes(b"not a zip").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links() {
        let source = folder(&[("baking.json", MANIFEST), ("web/index.html", "")]);
        std::os::unix::fs::symlink("/etc", source.path().join("web/etc")).unwrap();
        assert!(matches!(
            Archive::from_folder(source.path()),
            Err(ArchiveError::Link(_))
        ));
    }
}
