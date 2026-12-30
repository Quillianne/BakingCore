//! The checks of the catalogue, which authors can run too.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::Context;
use bakingcore_api::{
    manifest::{Contract, Manifest},
    names::InnerPath,
};
use bakingcore_catalog::{archive::Archive, compatibility::breaks, presentation::Presentation};
use bakingcore_host::Package;
use clap::Args;
use serde_json::Value;

#[derive(Args)]
pub struct Check {
    /// Folders of the plugins, each with its `baking.json`
    #[arg(required = true)]
    folders: Vec<PathBuf>,
    /// The package of the version already published, to compare with
    #[arg(long, value_name = "FILE")]
    previous: Option<PathBuf>,
}

pub fn run(arguments: &Check) -> anyhow::Result<()> {
    let previous = arguments.previous.as_deref().map(open).transpose()?;
    let mut wrong = 0;
    for folder in &arguments.folders {
        let report = examine(folder, previous.as_ref());
        report.print();
        if report.mistakes.is_empty() {
            println!("{}: no mistake found", folder.display());
        } else {
            wrong += 1;
        }
    }
    anyhow::ensure!(wrong == 0, "{wrong} plugin(s) to correct");
    Ok(())
}

pub fn open(path: &Path) -> anyhow::Result<Archive> {
    let bytes = fs::read(path).with_context(|| format!("cannot open {}", path.display()))?;
    Ok(Archive::from_bytes(&bytes)?)
}

#[derive(Default)]
pub struct Report {
    /// The catalogue refuses the plugin until they are corrected.
    pub mistakes: Vec<String>,
    pub notes: Vec<String>,
}

impl Report {
    pub fn print(&self) {
        for note in &self.notes {
            println!("Note: {note}");
        }
        for mistake in &self.mistakes {
            println!("To correct: {mistake}");
        }
    }

    fn mistake(&mut self, text: impl Into<String>) {
        self.mistakes.push(text.into());
    }
}

pub const NOT_BUILT: &str = "it is not built yet, `baking pack` does it";

/// Reads the source code of a plugin, which may not be built yet.
pub fn examine(folder: &Path, previous: Option<&Archive>) -> Report {
    let mut report = Report::default();
    let package = match Package::read(folder) {
        Ok(package) => package,
        Err(error) => {
            report.mistake(error.to_string());
            return report;
        }
    };
    let missing = package.missing_files();
    if is_built(folder) {
        if !missing.is_empty() {
            report.notes.push(NOT_BUILT.into());
        }
    } else {
        for file in missing {
            report.mistake(format!("{} is missing", file.display()));
        }
    }
    presentation(folder, &package.manifest, &mut report);
    report.notes.extend(Presentation::from_folder(folder).1);
    remote(&package, &mut report);
    match source_files(folder) {
        Some(files) => {
            compiled(folder, &files, &package.manifest, &mut report);
            locks(folder, &files, &mut report);
        }
        None => report
            .notes
            .push("the folder is not in a git repository, so its files were not looked at".into()),
    }
    if let Some(previous) = previous {
        compare(previous, &package, &mut report);
    }
    report
}

/// Whether some of its files come from a build.
fn is_built(folder: &Path) -> bool {
    folder.join("Cargo.toml").is_file() || npm_script(folder, "build")
}

pub fn npm_script(folder: &Path, name: &str) -> bool {
    json(&folder.join("package.json")).is_some_and(|package| package["scripts"][name].is_string())
}

fn json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn presentation(folder: &Path, manifest: &Manifest, report: &mut Report) {
    if let Err(error) = spdx::Expression::parse(&manifest.license) {
        report.mistake(format!(
            "`license` is not an SPDX identifier, such as `MIT`, or `LicenseRef-` and a name of your own: {}",
            error.reason
        ));
    }
    let names = ["LICENSE", "LICENCE", "COPYING"];
    let has_licence = fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name().to_string_lossy().to_uppercase();
            names.iter().any(|start| name.starts_with(start))
        })
    });
    if !has_licence {
        report.mistake("the text of the licence is missing, in a file named LICENSE");
    }
    if manifest.description.trim().is_empty() {
        report.mistake("`description` is missing: the catalogue shows it");
    }
    let version = &manifest.version;
    if !version.pre.is_empty() || !version.build.is_empty() {
        report.mistake(format!(
            "the catalogue only takes versions such as 1.2.0, not {version}"
        ));
    }
}

/// Apps that only know version 1 of the plugin API refuse these contracts.
fn remote(package: &Package, report: &mut Report) {
    let contracts = package.contracts.iter().map(|loaded| &loaded.contract);
    let is_remote = |contract: &Contract| contract.functions.values().any(|f| f.remote);
    if package.manifest.api < 2 && contracts.into_iter().any(is_remote) {
        report.mistake("`remote` functions need `\"api\": 2`");
    }
}

/// What the author wrote: neither the dependencies nor what git ignores.
fn source_files(folder: &Path) -> Option<BTreeSet<String>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let files = text.split('\0').filter(|name| !name.is_empty());
    let present = files.filter(|name| folder.join(name).is_file());
    output
        .status
        .success()
        .then(|| present.map(Into::into).collect())
}

/// A line this long was not written by hand.
const LONG_LINE: usize = 5000;

fn compiled(folder: &Path, files: &BTreeSet<String>, manifest: &Manifest, report: &mut Report) {
    let explained: BTreeSet<_> = manifest.compiled.keys().map(InnerPath::as_str).collect();
    for name in files {
        let Ok(content) = fs::read(folder.join(name)) else {
            report.mistake(format!("{name} cannot be read"));
            continue;
        };
        let extension = name.rsplit('.').next().unwrap_or_default().to_lowercase();
        let script = matches!(extension.as_str(), "js" | "mjs" | "cjs");
        let hidden = if is_program(&content) {
            "is a compiled file or an archive"
        } else if content.iter().take(8000).any(|byte| *byte == 0) && !is_media(&extension) {
            "is not text, nor a kind of picture, sound or font that is known"
        } else if script && content.split(|b| *b == b'\n').any(|l| l.len() > LONG_LINE) {
            "looks like the result of a build"
        } else {
            continue;
        };
        if !explained.contains(name.as_str()) {
            report.mistake(format!(
                "{name} {hidden}: remove it, or say why it is there in `compiled`"
            ));
        }
    }
    for name in explained {
        if !files.contains(name) {
            report.mistake(format!("`compiled` mentions {name}, which does not exist"));
        }
    }
}

/// Recognises programs, libraries and archives by their first bytes, whatever
/// their name says.
fn is_program(content: &[u8]) -> bool {
    const STARTS: [&[u8]; 13] = [
        b"\x7fELF",
        b"\xfe\xed\xfa\xce",
        b"\xfe\xed\xfa\xcf",
        b"\xce\xfa\xed\xfe",
        b"\xcf\xfa\xed\xfe",
        b"\xca\xfe\xba\xbe",
        b"\0asm",
        b"PK\x03\x04",
        b"\x1f\x8b",
        b"7z\xbc\xaf",
        b"Rar!",
        b"\xfd7zXZ",
        b"!<arch>",
    ];
    // Too short to be sure alone: a text could begin like this.
    let windows = content.starts_with(b"MZ") && content.contains(&0);
    windows || STARTS.iter().any(|start| content.starts_with(start))
}

fn is_media(extension: &str) -> bool {
    matches!(
        extension,
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "avif"
            | "ico"
            | "icns"
            | "bmp"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "ogg"
            | "opus"
            | "mp3"
            | "wav"
            | "flac"
            | "m4a"
            | "mp4"
            | "webm"
            | "mov"
            | "pdf"
    )
}

/// The reviewer reads the exact code that will be built, so the dependencies
/// cannot change afterwards.
fn locks(folder: &Path, files: &BTreeSet<String>, report: &mut Report) {
    if files.contains("Cargo.toml") && !files.contains("Cargo.lock") {
        report.mistake("Cargo.lock is missing: the versions of the dependencies must be fixed");
    }
    let Some(package) = json(&folder.join("package.json")) else {
        return;
    };
    let kinds = ["dependencies", "devDependencies", "optionalDependencies"];
    let any = |kind: &&str| {
        package[*kind]
            .as_object()
            .is_some_and(|all| !all.is_empty())
    };
    if !kinds.iter().any(any) {
        return;
    }
    let lock = files.contains("package-lock.json");
    let Some(lock) = lock
        .then(|| json(&folder.join("package-lock.json")))
        .flatten()
    else {
        report
            .mistake("package-lock.json is missing: run `npm install` and keep the file it writes");
        return;
    };
    let Some(packages) = lock["packages"].as_object() else {
        report.mistake("package-lock.json was written by an old version of npm");
        return;
    };
    for (name, package) in packages {
        let is_true = |key: &str| package[key] == Value::Bool(true);
        if !name.contains("node_modules/") || is_true("link") || is_true("inBundle") {
            continue;
        }
        let source = package["resolved"].as_str().unwrap_or_default();
        // Those of the repository itself are read with the rest.
        if source.starts_with("file:") {
            continue;
        }
        if !source.starts_with("https://registry.npmjs.org/") || !package["integrity"].is_string() {
            report.mistake(format!(
                "package-lock.json: {name} does not come from npm, or has no `integrity`"
            ));
        }
    }
}

fn compare(previous: &Archive, package: &Package, report: &mut Report) {
    let (old, new) = (&previous.manifest, &package.manifest);
    if old.id != new.id {
        report.mistake(format!(
            "the published plugin is {}, not {}",
            old.id, new.id
        ));
        return;
    }
    if new.version <= old.version {
        report.mistake(format!(
            "version {} is already published: the next one must be higher",
            old.version
        ));
    }
    let contracts = match previous.contracts() {
        Ok(contracts) => contracts,
        Err(error) => return report.mistake(format!("the published package: {error}")),
    };
    for old in contracts {
        let mut new = package.contracts.iter().map(|loaded| &loaded.contract);
        let Some(new) = new.find(|new| new.id() == old.id()) else {
            report.notes.push(format!(
                "it no longer provides {}, so plugins that need it will stop working",
                old.id()
            ));
            continue;
        };
        for problem in breaks(&old, new) {
            report.mistake(format!(
                "contract {}: {problem}. To break it on purpose, raise the major version",
                old.name
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct Source(tempfile::TempDir);

    impl Source {
        fn new() -> Self {
            let source = Self(tempfile::tempdir().unwrap());
            source.write("LICENSE", b"MIT");
            source.write("README.md", b"# A");
            source.manifest(json!({}));
            let folder = source.0.path().to_str().unwrap();
            let status = Command::new("git").args(["init", "-q", folder]).status();
            assert!(status.unwrap().success());
            source
        }

        fn write(&self, name: &str, content: &[u8]) {
            let path = self.0.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }

        fn manifest(&self, more: Value) {
            let mut manifest = json!({
                "id": "t.a", "name": "A", "version": "1.0.0", "api": 1,
                "description": "Does things", "author": "a", "license": "MIT"
            });
            let more = more.as_object().unwrap().clone();
            manifest.as_object_mut().unwrap().extend(more);
            self.write("baking.json", manifest.to_string().as_bytes());
        }

        fn mistakes(&self, previous: Option<&Archive>) -> Vec<String> {
            examine(self.0.path(), previous).mistakes
        }

        /// Checks that there is a single mistake, about this.
        #[track_caller]
        fn refused(&self, about: &str) {
            let mistakes = self.mistakes(None);
            assert!(
                mistakes.len() == 1 && mistakes[0].contains(about),
                "{mistakes:#?}"
            );
        }
    }

    #[test]
    fn wants_a_licence_and_a_presentation() {
        let source = Source::new();
        assert_eq!(source.mistakes(None), [""; 0]);
        for license in ["MIT OR Apache-2.0", "LicenseRef-Mine"] {
            source.manifest(json!({ "license": license }));
            assert_eq!(source.mistakes(None), [""; 0]);
        }
        source.manifest(json!({ "license": "Free" }));
        source.refused("SPDX");
        source.manifest(json!({ "description": "" }));
        source.refused("description");
        source.manifest(json!({ "version": "1.0.0-beta" }));
        source.refused("1.0.0-beta");
        source.manifest(json!({ "logic": { "node": "main.js" } }));
        source.refused("main.js is missing");
        source.manifest(json!({}));
        fs::remove_file(source.0.path().join("LICENSE")).unwrap();
        source.refused("licence");
    }

    #[test]
    fn remote_functions_need_an_app_that_knows_them() {
        let source = Source::new();
        let functions = json!({ "list": { "remote": true } });
        let contract = json!({ "name": "t.a", "version": "1.0", "functions": functions });
        source.write("a.json", contract.to_string().as_bytes());
        source.manifest(json!({ "provides": ["a.json"] }));
        source.refused("remote");
        source.manifest(json!({ "provides": ["a.json"], "api": 2 }));
        assert_eq!(source.mistakes(None), [""; 0]);
    }

    #[test]
    fn finds_compiled_files() {
        let source = Source::new();
        source.write("horn.ogg", b"OggS\0\0");
        source.write(".gitignore", b"dist\n");
        source.write("dist/main.js", &[b'a'; 6000]);
        assert_eq!(source.mistakes(None), [""; 0]);
        for (name, content) in [
            ("tool.png", &b"MZ\x90\0"[..]),
            ("data.bin", b"\x01\0"),
            ("lib/min.js", &[b'a'; 6000]),
        ] {
            source.write(name, content);
            source.refused(name);
            source.manifest(json!({ "compiled": { name: "Because" } }));
            assert_eq!(source.mistakes(None), [""; 0]);
            fs::remove_file(source.0.path().join(name)).unwrap();
            source.refused(name);
            source.manifest(json!({}));
        }
    }

    #[test]
    fn wants_fixed_dependencies() {
        let source = Source::new();
        let package = json!({ "devDependencies": { "x": "1" } });
        source.write("package.json", package.to_string().as_bytes());
        source.refused("package-lock.json is missing");
        let lock = |package: Value| {
            let lock = json!({ "packages": { "": {}, "node_modules/x": package } });
            source.write("package-lock.json", lock.to_string().as_bytes());
        };
        let npm = "https://registry.npmjs.org/x.tgz";
        lock(json!({ "resolved": npm, "integrity": "sha512-x" }));
        assert_eq!(source.mistakes(None), [""; 0]);
        lock(json!({ "resolved": "vendor/x", "link": true }));
        assert_eq!(source.mistakes(None), [""; 0]);
        for wrong in [
            json!({ "resolved": npm }),
            json!({ "resolved": "https://evil.example/x.tgz", "integrity": "sha512-x" }),
            json!({ "resolved": "git+ssh://git@github.com/a/b.git#c" }),
        ] {
            lock(wrong);
            source.refused("node_modules/x");
        }
        fs::remove_file(source.0.path().join("package.json")).unwrap();
        source.write("Cargo.toml", b"");
        source.refused("Cargo.lock");
    }

    #[test]
    fn compares_with_the_published_version() {
        let source = Source::new();
        let contract = |version: &str, data: Value| {
            let contract = json!({ "name": "t.a", "version": version, "data": data });
            source.write("a.json", contract.to_string().as_bytes());
        };
        let version = |version: &str| {
            source.manifest(json!({ "version": version, "provides": ["a.json"] }));
        };
        contract("1.0", json!({ "x": true }));
        version("1.0.0");
        let published = Archive::from_folder(source.0.path()).unwrap();
        let mistakes = || source.mistakes(Some(&published));
        assert!(mistakes()[0].contains("already published"));
        version("1.0.1");
        assert_eq!(mistakes(), [""; 0]);
        contract("1.1", json!({ "y": true }));
        assert!(mistakes()[0].contains("data/x was removed"));
        contract("2.0", json!({ "y": true }));
        let report = examine(source.0.path(), Some(&published));
        assert!(report.mistakes.is_empty() && report.notes.len() == 1);
    }
}
