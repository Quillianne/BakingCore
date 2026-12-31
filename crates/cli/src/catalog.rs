//! What runs the catalogue: a folder that says which commit of each plugin was
//! reviewed, from which this builds the packages and the signed index.
//!
//! Building runs the code of plugins, and signing needs the secret key. These
//! are separate commands, to run on separate machines.

use std::{
    collections::BTreeMap,
    env,
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, ensure};
use bakingcore_api::{
    manifest::{API_VERSIONS, Logic, MANIFEST_FILE, Manifest},
    names::{InnerPath, Name},
};
use bakingcore_catalog::{
    archive::{Archive, EXTENSION},
    cover::Cover,
    index::{Entry, Index, Origin, PackageFile, Provided, Release, Revocation},
    presentation::{self, Presentation},
    signature::{SecretKey, sign, verify},
};
use bakingcore_host::{Catalog, CatalogSource};
use clap::{Args, Subcommand};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    check::open,
    pack::{execute, make, to_bytes},
};

/// Holds the secret keys, one per line.
const KEY_VARIABLE: &str = "BAKING_CATALOG_KEY";
/// The public keys, one per line.
const PUBLIC_KEYS: &str = "public-keys.txt";
const REVOKED: &str = "revoked.json";
/// The folder of the covers, here and next to the index.
const COVERS: &str = "covers";

#[derive(Subcommand)]
pub enum Task {
    /// Make a new secret key in a file, and show its public key
    Key {
        /// Must not exist, nor be in a repository
        file: PathBuf,
    },
    /// Check the files of the catalogue and show what is not published yet
    Check(Check),
    /// Get the reviewed code of a plugin, build it and pack it
    Build(Build),
    /// Write and sign the index, with the new packages
    Publish(Publish),
}

/// The catalogue and what it already published.
#[derive(Args)]
pub struct Source {
    /// Folder of the catalogue
    #[arg(default_value = ".")]
    catalog: PathBuf,
    /// Address or path of the index already published. Leave it out only if
    /// there is none
    #[arg(long, value_name = "INDEX")]
    index: Option<String>,
}

#[derive(Args)]
pub struct Check {
    #[command(flatten)]
    source: Source,
    /// Only write the names of the plugins to publish, as JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
pub struct Build {
    /// The plugin to build
    plugin: Name,
    #[command(flatten)]
    source: Source,
    /// Folder that receives the package
    #[arg(long, default_value = "packages")]
    output: PathBuf,
    /// File that receives what a reviewer should know, in Markdown
    #[arg(long)]
    summary: Option<PathBuf>,
    /// Do nothing if the plugin has no program made for this system
    #[arg(long)]
    only_programs: bool,
}

#[derive(Args)]
pub struct Publish {
    #[command(flatten)]
    source: Source,
    /// Folder of the packages. If there are several, the first one counts, and
    /// the others only bring their programs
    #[arg(long, required = true)]
    packages: Vec<PathBuf>,
    /// Folder that receives the index and the packages
    #[arg(long, default_value = "published")]
    output: PathBuf,
    /// Where each package will be, with `{name}` for its name without extension.
    /// Next to the index by default
    #[arg(long, value_name = "URL")]
    address: Option<String>,
}

pub async fn run(task: Task) -> anyhow::Result<()> {
    match task {
        Task::Key { file } => make_key(&file),
        Task::Check(arguments) => check(&arguments).await,
        Task::Build(arguments) => build(&arguments).await,
        Task::Publish(arguments) => publish(&arguments).await,
    }
}

fn make_key(file: &Path) -> anyhow::Result<()> {
    let key = SecretKey::generate();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut opened = options
        .open(file)
        .with_context(|| format!("cannot create {}", file.display()))?;
    writeln!(opened, "{}", key.write())?;
    println!("{}", key.public());
    eprintln!("This is the public key, for {PUBLIC_KEYS} and for the app.");
    eprintln!(
        "{} holds the secret one: whoever has it can send any program to every user.",
        file.display()
    );
    Ok(())
}

/// The version of a plugin to offer.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reviewed {
    repository: String,
    commit: String,
    folder: Option<InnerPath>,
}

/// The files that people change.
struct Folder {
    plugins: BTreeMap<Name, Reviewed>,
    /// The content of their pictures.
    covers: BTreeMap<Name, Vec<u8>>,
    revoked: Vec<Revocation>,
    keys: Vec<String>,
}

impl Folder {
    fn read(folder: &Path) -> anyhow::Result<Self> {
        let mut plugins = BTreeMap::new();
        let entries = folder.join("plugins");
        let entries =
            fs::read_dir(&entries).with_context(|| format!("cannot open {}", entries.display()))?;
        for entry in entries {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let id = name
                .strip_suffix(".json")
                .and_then(|id| id.parse::<Name>().ok())
                .with_context(|| format!("plugins/{name}: name it `author.plugin.json`"))?;
            let reviewed: Reviewed = read(&path)?;
            reviewed
                .validate()
                .with_context(|| format!("plugins/{name}"))?;
            plugins.insert(id, reviewed);
        }
        let revoked: Vec<Revocation> = read(&folder.join(REVOKED))?;
        for revocation in &revoked {
            ensure!(
                !revocation.reason.trim().is_empty(),
                "{REVOKED}: say why {} is there, users will read it",
                revocation.plugin
            );
        }
        let path = folder.join(PUBLIC_KEYS);
        let keys =
            fs::read_to_string(&path).with_context(|| format!("cannot open {}", path.display()))?;
        let keys = keys.lines().map(str::trim).filter(|line| !line.is_empty());
        let covers = read_covers(&folder.join(COVERS), &plugins)?;
        Ok(Self {
            plugins,
            covers,
            revoked,
            keys: keys.map(Into::into).collect(),
        })
    }

    /// What changed since the index was published.
    fn pending<'a>(&'a self, index: &Index) -> Vec<(&'a Name, &'a Reviewed)> {
        let plugins = self.plugins.iter();
        plugins
            .filter(|(id, reviewed)| {
                let last = index
                    .plugins
                    .get(id)
                    .and_then(|entry| entry.releases.last());
                last.is_none_or(|release| {
                    release.commit != reviewed.commit || release.presentation.is_none()
                })
            })
            .collect()
    }
}

impl Reviewed {
    fn validate(&self) -> anyhow::Result<()> {
        // It is given to git and shown as a link.
        let path = self.repository.strip_prefix("https://github.com/");
        let word = |text: &str| {
            let allowed = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
            !text.is_empty() && !text.starts_with(['-', '.']) && text.bytes().all(allowed)
        };
        let valid = path.and_then(|path| path.split_once('/'));
        ensure!(
            valid.is_some_and(|(owner, name)| word(owner) && word(name)),
            "`repository` is written `https://github.com/owner/name`"
        );
        let digit = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        ensure!(
            self.commit.len() == 40 && self.commit.bytes().all(digit),
            "`commit` is the complete identifier of a commit, with 40 characters"
        );
        Ok(())
    }
}

/// Finds `<identifier>.png`, `.jpg` or `.webp` for the plugins that have one.
fn read_covers(
    folder: &Path,
    plugins: &BTreeMap<Name, Reviewed>,
) -> anyhow::Result<BTreeMap<Name, Vec<u8>>> {
    let mut covers = BTreeMap::new();
    if !folder.exists() {
        return Ok(covers);
    }
    let entries =
        fs::read_dir(folder).with_context(|| format!("cannot open {}", folder.display()))?;
    for entry in entries {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let bytes = fs::read(&path).with_context(|| format!("cannot open {COVERS}/{name}"))?;
        let cover = Cover::read(&bytes)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("{COVERS}/{name}"))?;
        let extension = cover.extension();
        let id = name
            .strip_suffix(&format!(".{extension}"))
            .and_then(|id| id.parse::<Name>().ok())
            .with_context(|| format!("{COVERS}/{name}: name it `author.plugin.{extension}`"))?;
        ensure!(
            plugins.contains_key(&id),
            "{COVERS}/{name}: the catalogue has no plugin {id}"
        );
        covers.insert(id, bytes);
    }
    Ok(covers)
}

fn read<T: DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let bytes = fs::read(path).with_context(|| format!("cannot open {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| path.display().to_string())
}

/// The index already published, and how to get its packages.
struct Published {
    index: Arc<Index>,
    catalog: Option<Catalog>,
    /// Where the catalogue keeps what it downloads.
    _cache: tempfile::TempDir,
}

impl Published {
    async fn read(source: &Source, folder: &Folder) -> anyhow::Result<Self> {
        let cache = tempfile::tempdir()?;
        let Some(location) = source.index.clone() else {
            return Ok(Self {
                index: Arc::default(),
                catalog: None,
                _cache: cache,
            });
        };
        let source = CatalogSource {
            location,
            latest: None,
            keys: folder.keys.clone(),
            downloads: None,
        };
        let catalog = Catalog::open(Some(source), cache.path())?;
        catalog.refresh().await.context("the published index")?;
        Ok(Self {
            index: catalog.index().context("the published index is absent")?,
            catalog: Some(catalog),
            _cache: cache,
        })
    }

    fn last(&self, plugin: &Name) -> Option<&Release> {
        self.index.plugins.get(plugin)?.releases.last()
    }
}

async fn check(arguments: &Check) -> anyhow::Result<()> {
    let folder = Folder::read(&arguments.source.catalog)?;
    let published = Published::read(&arguments.source, &folder).await?;
    let pending = folder.pending(&published.index);
    if arguments.json {
        let names: Vec<_> = pending.iter().map(|(id, _)| id).collect();
        println!("{}", serde_json::to_string(&names)?);
        return Ok(());
    }
    for (id, reviewed) in &pending {
        println!(
            "To publish: {id}, {}/tree/{}",
            reviewed.repository, reviewed.commit
        );
    }
    println!(
        "{} plugin(s), {} to publish, {} revocation(s)",
        folder.plugins.len(),
        pending.len(),
        folder.revoked.len()
    );
    Ok(())
}

async fn build(arguments: &Build) -> anyhow::Result<()> {
    let id = &arguments.plugin;
    let folder = Folder::read(&arguments.source.catalog)?;
    let published = Published::read(&arguments.source, &folder).await?;
    let reviewed = folder
        .plugins
        .get(id)
        .with_context(|| format!("the catalogue has no plugin {id}"))?;

    let last = published.last(id);
    // The package is already there, and only what presents it is missing.
    let packed = last.is_some_and(|last| last.commit == reviewed.commit);
    if packed && arguments.only_programs {
        println!("{id} is already published");
        return Ok(());
    }

    let sources = tempfile::tempdir()?;
    get_code(reviewed, sources.path())?;
    let plugin = match &reviewed.folder {
        Some(folder) => sources.path().join(folder.as_str()),
        None => sources.path().to_owned(),
    };
    let manifest: Manifest = read(&plugin.join(MANIFEST_FILE))?;
    ensure!(
        manifest.id == *id,
        "this code is that of {}, not of {id}",
        manifest.id
    );
    ensure!(
        API_VERSIONS.contains(&manifest.api),
        "it was made for version {} of the plugin API",
        manifest.api
    );
    if arguments.only_programs && !has_program_here(&manifest) {
        println!("{id} has no program made for this system");
        return Ok(());
    }

    // Before the build, which could change it.
    let (presentation, notes) = Presentation::from_folder(&plugin);
    let presented = arguments
        .output
        .join(format!("{id}.{}", presentation::EXTENSION));
    fs::create_dir_all(&arguments.output)?;
    if packed {
        for note in notes {
            println!("Note: {note}");
        }
        fs::write(&presented, presentation.to_bytes()?)?;
        println!("{}", presented.display());
        return Ok(());
    }

    let previous = match (last, &published.catalog) {
        (Some(release), Some(catalog)) => Some(catalog.download(id, release).await?),
        _ => None,
    };
    if let Some(path) = &arguments.summary {
        // Written first: it also helps when the build fails.
        let old = last.zip(previous.as_ref().map(|package| package.manifest()));
        let text = summary(&manifest, reviewed, old, &published.index);
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(text.as_bytes())?;
    }
    let archive = make(&plugin, true, previous.as_ref().map(|p| p.archive())).await?;
    if !arguments.only_programs {
        fs::write(&presented, presentation.to_bytes()?)?;
    }
    let output = arguments.output.join(format!("{id}.{EXTENSION}"));
    fs::write(&output, to_bytes(&archive)?)?;
    println!("{}", output.display());
    Ok(())
}

/// Gets one exact commit, without the rest of the history.
fn get_code(reviewed: &Reviewed, folder: &Path) -> anyhow::Result<()> {
    let git = |arguments: &[&str]| execute(folder, "git", arguments);
    git(&["init", "--quiet"])?;
    git(&[
        "fetch",
        "--quiet",
        "--depth=1",
        &reviewed.repository,
        &reviewed.commit,
    ])?;
    git(&[
        "-c",
        "advice.detachedHead=false",
        "checkout",
        "--quiet",
        "FETCH_HEAD",
    ])?;
    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(folder)
        .output()?;
    ensure!(
        String::from_utf8_lossy(&head.stdout).trim() == reviewed.commit,
        "git did not give the commit that was asked for"
    );
    Ok(())
}

fn has_program_here(manifest: &Manifest) -> bool {
    matches!(&manifest.logic, Some(Logic::Executable(programs)) if programs.current().is_some())
}

/// Text written by the author, shown in Markdown without its effects.
fn plain(text: &str) -> String {
    let text = text.replace(['\n', '\r'], " ").replace('`', "'");
    format!("`{text}`")
}

fn summary(
    manifest: &Manifest,
    reviewed: &Reviewed,
    old: Option<(&Release, &Manifest)>,
    index: &Index,
) -> String {
    let Reviewed {
        repository, commit, ..
    } = reviewed;
    let mut text = format!("## {} {}\n\n", manifest.id, manifest.version);
    // Writing to a `String` cannot fail.
    let _ = writeln!(text, "- Code: {repository}/tree/{commit}");
    if let Some((release, _)) = old {
        let _ = writeln!(
            text,
            "- Changes since {}: {repository}/compare/{}...{commit}",
            release.version, release.commit
        );
    }
    let before = index
        .plugins
        .get(&manifest.id)
        .map(|entry| &entry.repository);
    if let Some(before) = before.filter(|before| *before != repository) {
        let _ = writeln!(text, "- **The repository changed.** It was {before}");
    }
    let _ = writeln!(text, "- Author: {}", plain(&manifest.author));
    let _ = writeln!(text, "- Licence: {}", plain(&manifest.license));
    let same = |old: bool| if old { "" } else { " **(new)**" };
    let access = old.map(|(_, old)| &old.access);
    for (what, why) in &manifest.access {
        let known = access.is_none_or(|old| old.get(what) == Some(why));
        let _ = writeln!(
            text,
            "- Uses {}: {}{}",
            plain(what),
            plain(why),
            same(known)
        );
    }
    if manifest.access.is_empty() {
        let _ = writeln!(text, "- Says that it uses nothing on the computer");
    }
    let compiled = old.map(|(_, old)| &old.compiled);
    for (file, why) in &manifest.compiled {
        let known = compiled.is_none_or(|old| old.get(file) == Some(why));
        let _ = writeln!(
            text,
            "- Holds a compiled file, {}: {}{}",
            plain(file.as_str()),
            plain(why),
            same(known)
        );
    }
    text.push('\n');
    text
}

async fn publish(arguments: &Publish) -> anyhow::Result<()> {
    let secrets = env::var(KEY_VARIABLE)
        .with_context(|| format!("put the secret key in the variable {KEY_VARIABLE}"))?;
    let lines = secrets.lines().filter(|line| !line.trim().is_empty());
    let keys = lines.map(SecretKey::read).collect::<Result<Vec<_>, _>>()?;
    let folder = Folder::read(&arguments.source.catalog)?;
    ensure!(
        !keys.is_empty() && keys.iter().all(|key| folder.keys.contains(&key.public())),
        "the public key that goes with {KEY_VARIABLE} is not in {PUBLIC_KEYS}"
    );
    let published = Published::read(&arguments.source, &folder).await?;

    let mut index = (*published.index).clone();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let output = &arguments.output;
    fs::create_dir_all(output.join("packages"))?;
    for (id, reviewed) in folder.pending(&published.index) {
        let releases = index.plugins.get_mut(id).map(|entry| &mut entry.releases);
        if let Some(last) = releases.and_then(|releases| releases.last_mut())
            && last.commit == reviewed.commit
        {
            let name = format!("{id}-{}", last.version);
            let (file, bytes) = present(id, &name, &last.package.url, &arguments.packages)?;
            fs::write(
                output.join(format!("packages/{name}.{}", presentation::EXTENSION)),
                bytes,
            )?;
            last.presentation = Some(file);
            println!("{id} {}, its presentation only", last.version);
            continue;
        }
        let archive = join(id, &arguments.packages)?;
        let last = published.last(id);
        let version = &archive.manifest.version;
        ensure!(
            last.is_none_or(|last| last.version < *version),
            "{id}: version {version} is not higher than the one already published"
        );
        let name = format!("{id}-{version}");
        let file = format!("packages/{name}.{EXTENSION}");
        let url = match &arguments.address {
            Some(address) => address.replace("{name}", &name),
            None => file.clone(),
        };
        let bytes = to_bytes(&archive)?;
        fs::write(output.join(file), &bytes)?;
        let contracts = archive.contracts()?.into_iter().map(|contract| Provided {
            name: contract.name,
            version: contract.version,
        });
        let origin = Origin {
            commit: reviewed.commit.clone(),
            published: now,
            url,
        };
        let (file, bytes_shown) = present(id, &name, &origin.url, &arguments.packages)?;
        fs::write(
            output.join(format!("packages/{name}.{}", presentation::EXTENSION)),
            bytes_shown,
        )?;
        let mut release = Release::new(&archive, &bytes, contracts.collect(), origin);
        release.presentation = Some(file);
        println!("{id} {version}");
        let entry = index.plugins.entry(id.clone()).or_insert_with(|| Entry {
            repository: String::new(),
            folder: None,
            cover: None,
            releases: Vec::new(),
        });
        entry.releases.push(release);
    }
    // A plugin that was taken out is no longer offered.
    index
        .plugins
        .retain(|id, _| folder.plugins.contains_key(id));
    for (id, entry) in &mut index.plugins {
        let reviewed = &folder.plugins[id];
        entry.repository.clone_from(&reviewed.repository);
        entry.folder = reviewed.folder.as_ref().map(ToString::to_string);
        entry.cover = match folder.covers.get(id) {
            Some(bytes) => Some(write_cover(id, bytes, output)?),
            None => None,
        };
    }
    index.revoked = folder.revoked;

    if arguments.source.index.is_some() && index == *published.index {
        println!("Nothing changed");
        return Ok(());
    }
    index.number += 1;
    let text = sign(&index, &keys)?;
    // Better to notice here than on every computer.
    verify(text.as_bytes(), &folder.keys)?;
    fs::write(output.join("index.json"), text)?;
    println!("Index number {}", index.number);
    Ok(())
}

/// Writes the picture of a plugin next to the index. Another picture gets another
/// name, so that an index never leads to one that it does not mean.
fn write_cover(id: &Name, bytes: &[u8], output: &Path) -> anyhow::Result<PackageFile> {
    let cover = Cover::read(bytes).map_err(anyhow::Error::msg)?;
    let mut file = PackageFile::new(String::new(), bytes);
    let digest = &file.sha256[..16];
    file.url = format!("{COVERS}/{id}-{digest}.{}", cover.extension());
    fs::create_dir_all(output.join(COVERS))?;
    fs::write(output.join(&file.url), bytes)?;
    Ok(file)
}

/// What presents a plugin, and its place in the index, next to its package.
fn present(
    id: &Name,
    name: &str,
    package: &str,
    folders: &[PathBuf],
) -> anyhow::Result<(PackageFile, Vec<u8>)> {
    let extension = presentation::EXTENSION;
    let path = folders
        .iter()
        .map(|folder| folder.join(format!("{id}.{extension}")))
        .find(|path| path.is_file())
        .with_context(|| format!("the presentation of {id} is missing"))?;
    // The machine that made it ran the code of plugins.
    let presentation =
        Presentation::from_bytes(&fs::read(&path)?).with_context(|| path.display().to_string())?;
    let bytes = presentation.to_bytes()?;
    let folder = package
        .strip_suffix(&format!("{name}.{EXTENSION}"))
        .with_context(|| format!("the address of a package ends with `{name}.{EXTENSION}`"))?;
    let url = format!("{folder}{name}.{extension}");
    Ok((PackageFile::new(url, &bytes), bytes))
}

/// The package of a plugin, with its programs for each system.
fn join(id: &Name, folders: &[PathBuf]) -> anyhow::Result<Archive> {
    let file = format!("{id}.{EXTENSION}");
    let mut archive: Option<Archive> = None;
    for folder in folders {
        let path = folder.join(&file);
        if !path.is_file() {
            continue;
        }
        let other = open(&path)?;
        ensure!(
            other.manifest.id == *id,
            "{} holds {}",
            path.display(),
            other.manifest.id
        );
        match &mut archive {
            None => archive = Some(other),
            Some(archive) => {
                ensure!(
                    archive.manifest == other.manifest,
                    "the packages of {id} are not of the same version"
                );
                archive.add_from(other);
            }
        }
    }
    let archive = archive.with_context(|| format!("the package of {id} is missing"))?;
    let missing = archive.missing();
    ensure!(
        missing.is_empty(),
        "the package of {id} has no {}",
        missing.join(", ")
    );
    Ok(archive)
}
