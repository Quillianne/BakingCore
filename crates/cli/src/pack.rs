//! Builds a plugin and puts it in a single file.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use bakingcore::Core;
use bakingcore_api::manifest::{Executables, Logic, Manifest};
use bakingcore_catalog::archive::{Archive, EXTENSION, MAX_SIZE};
use bakingcore_host::{Block, Host, HostOptions, PackageFile, Status};
use clap::Args;
use tokio::time::timeout;

use crate::check::{NOT_BUILT, examine, npm_script, open};

#[derive(Args)]
pub struct Pack {
    /// Folder of the plugin
    #[arg(default_value = ".")]
    folder: PathBuf,
    /// The file to write, named after the plugin and its version by default
    #[arg(long, short, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Use the files as they are, without building them
    #[arg(long)]
    no_build: bool,
    /// The same plugin packed on another system, to take its program
    #[arg(long, value_name = "FILE")]
    add: Vec<PathBuf>,
    /// The package of the version already published, to compare with
    #[arg(long, value_name = "FILE")]
    previous: Option<PathBuf>,
}

pub async fn run(arguments: Pack) -> anyhow::Result<()> {
    let previous = arguments.previous.as_deref().map(open).transpose()?;
    let mut archive = make(&arguments.folder, !arguments.no_build, previous.as_ref()).await?;
    for path in &arguments.add {
        let other = open(path)?;
        ensure!(
            (&other.manifest.id, &other.manifest.version)
                == (&archive.manifest.id, &archive.manifest.version),
            "{} holds another plugin, or another version",
            path.display()
        );
        archive.add_from(other);
    }

    let Manifest { id, version, .. } = &archive.manifest;
    let output = arguments
        .output
        .unwrap_or_else(|| format!("{id}-{version}.{EXTENSION}").into());
    let bytes = to_bytes(&archive)?;
    fs::write(&output, &bytes).with_context(|| format!("cannot write {}", output.display()))?;
    for (path, size) in archive.files() {
        println!("{size:>10}  {path}");
    }
    println!("{} ({} bytes)", output.display(), bytes.len());
    for path in archive.missing() {
        println!("Without {path}: pack the plugin on that system too, then use `--add`");
    }
    Ok(())
}

pub fn to_bytes(archive: &Archive) -> anyhow::Result<Vec<u8>> {
    let bytes = archive.to_bytes()?;
    ensure!(
        bytes.len() as u64 <= MAX_SIZE,
        "the package is too large: {} MiB at most",
        MAX_SIZE / 1024 / 1024
    );
    Ok(bytes)
}

/// Checks a plugin, builds it, and makes sure that it starts.
pub async fn make(
    folder: &Path,
    build: bool,
    previous: Option<&Archive>,
) -> anyhow::Result<Archive> {
    let mut report = examine(folder, previous);
    if build {
        report.notes.retain(|note| note != NOT_BUILT);
    }
    report.print();
    ensure!(report.mistakes.is_empty(), "correct the plugin first");
    if build {
        self::build(folder)?;
    }
    let archive = Archive::from_folder(folder)?;
    let missing = missing_here(&archive);
    ensure!(
        missing.is_empty(),
        "missing after the build: {}",
        missing.join(", ")
    );
    try_out(&archive).await?;
    Ok(archive)
}

fn build(folder: &Path) -> anyhow::Result<()> {
    if folder.join("package-lock.json").is_file() {
        // Exactly the versions of the lock file.
        execute(folder, npm(), &["ci", "--no-audit", "--no-fund"])?;
    }
    if npm_script(folder, "build") {
        execute(folder, npm(), &["run", "build"])?;
    }
    if folder.join("Cargo.toml").is_file() {
        execute(folder, "cargo", &["build", "--release", "--locked"])?;
    }
    Ok(())
}

fn npm() -> &'static str {
    if cfg!(windows) { "npm.cmd" } else { "npm" }
}

pub fn execute(folder: &Path, program: &str, arguments: &[&str]) -> anyhow::Result<()> {
    let line = format!("{program} {}", arguments.join(" "));
    eprintln!("> {line}");
    let status = Command::new(program)
        .args(arguments)
        .current_dir(folder)
        .status()
        .with_context(|| format!("cannot run {program}"))?;
    ensure!(status.success(), "`{line}` failed");
    Ok(())
}

/// What should be there and is not. The programs of other systems are made on
/// them, along with the files that go with them.
fn missing_here(archive: &Archive) -> Vec<String> {
    let mut missing = archive.missing();
    let Manifest { logic, files, .. } = &archive.manifest;
    if let Some(Logic::Executable(programs)) = logic {
        let here = programs.current();
        let Executables {
            windows,
            linux,
            macos,
        } = programs;
        let others: Vec<_> = [windows, linux, macos]
            .into_iter()
            .flatten()
            .filter(|program| Some(*program) != here && !archive.holds(program.as_str()))
            .collect();
        if !others.is_empty() {
            let elsewhere: Vec<_> = others.into_iter().chain(files).collect();
            missing.retain(|path| !elsewhere.iter().any(|other| other.as_str() == path));
        }
    }
    missing
}

/// Starts the package as the app would, away from the source code. This finds
/// what was left out of it.
async fn try_out(archive: &Archive) -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let options = HostOptions {
        port: 0,
        catalog: None,
        ..HostOptions::new(data.path())
    };
    let host = Host::start(Core::new(), options).await?;
    let id = host
        .install_package(&PackageFile::from_bytes(&archive.to_bytes()?)?)
        .await?;
    let mut changes = host.changes();
    let settled = async {
        loop {
            match host.status(&id) {
                Some(Status::Starting) | None => {}
                Some(status) => return status,
            }
            // Ends with the host, which is still there.
            let _ = changes.changed().await;
        }
    };
    // The host itself gives up after 20 seconds.
    let status = timeout(Duration::from_secs(40), settled).await?;
    host.stop().await;
    match status {
        Status::Blocked(reason @ (Block::Missing { .. } | Block::WrongSystem)) => {
            println!("Note: it was not started, because {reason}");
        }
        Status::Blocked(reason) => bail!("the package does not start: {reason}"),
        Status::Restarting { reason } | Status::Failed { reason } => {
            bail!(
                "the package does not start: {reason}. If a file or a module is missing, \
                 put it in the bundle or mention it in `files`"
            )
        }
        _ => {}
    }
    Ok(())
}
