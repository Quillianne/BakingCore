//! Starts a new plugin from the template.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, ensure};
use bakingcore_api::names::Name;
use clap::Args;

/// The files of `template`, and the sources of the SDK that this version of the
/// tool was built with.
macro_rules! template {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../template/", $path)))),*]
    };
}
const FILES: &[(&str, &str)] = template![
    ".gitignore",
    "README.md",
    "baking.json",
    "build.mjs",
    "contracts/message.json",
    "package.json",
    "package-lock.json",
    "src/main.ts",
    "src/pages/score.html",
    "src/pages/score.ts",
    "src/pages/settings.html",
    "src/pages/settings.ts",
    "tsconfig.json",
];
const LICENSE: &str = include_str!("../../../template/LICENSE");
const SDK: [(&str, &str); 4] = [
    (
        "package.json",
        include_str!("../../../template/sdk-package.json"),
    ),
    ("LICENSE", include_str!("../../../sdk/typescript/LICENSE")),
    (
        "src/index.ts",
        include_str!("../../../sdk/typescript/src/index.ts"),
    ),
    (
        "src/rl.ts",
        include_str!("../../../sdk/typescript/src/rl.ts"),
    ),
];

#[derive(Args)]
pub struct Create {
    /// The folder to create
    folder: PathBuf,
    /// Shown to users, taken from the folder by default
    #[arg(long)]
    name: Option<String>,
    /// Your name or pseudonym, taken from git by default
    #[arg(long)]
    author: Option<String>,
    /// Unique and definitive, such as `author.plugin`
    #[arg(long)]
    id: Option<Name>,
    /// SPDX identifier of the licence that you choose
    #[arg(long, default_value = "MIT")]
    license: String,
}

pub fn run(arguments: Create) -> anyhow::Result<()> {
    let Create {
        folder,
        name,
        author,
        id,
        license,
    } = arguments;
    ensure!(is_free(&folder)?, "{} is not empty", folder.display());
    let last = std::path::absolute(&folder)?;
    let last = last.file_name().context("this folder has no name")?;
    let last = last.to_string_lossy().into_owned();
    let author = author
        .or_else(git_user)
        .context("say who you are with `--author`")?;
    let id = match id {
        Some(id) => id,
        None => format!("{}.{}", word(&author), word(&last))
            .parse()
            .context("choose an identifier with `--id`, such as `author.plugin`")?,
    };
    let name = name.unwrap_or(last);
    let short = id.as_str().rsplit('.').next().unwrap_or_default();
    let fill = |path: &str, text: &str| {
        let escape = |value: &str| {
            if path.ends_with(".json") {
                let quoted = serde_json::Value::from(value).to_string();
                quoted[1..quoted.len() - 1].to_owned()
            } else {
                value.to_owned()
            }
        };
        // The identifier first, since it contains the short name.
        text.replace("author.my-plugin", "\0")
            .replace("my-plugin", short)
            .replace('\0', id.as_str())
            .replace(
                "\"license\": \"MIT\"",
                &format!("\"license\": \"{}\"", escape(&license)),
            )
            .replace("MIT, see", &format!("{license}, see"))
            .replace("My plugin", &escape(&name))
            .replace("Author Name", &escape(&author))
    };

    for (path, text) in FILES {
        // The lock file only mentions the licences of the dependencies.
        let text = if *path == "package-lock.json" {
            text.replace("my-plugin", short)
        } else {
            fill(path, text)
        };
        write(&folder.join(path), &text)?;
    }
    for (path, text) in SDK {
        write(&folder.join("vendor/bakingcore-sdk").join(path), text)?;
    }
    if license == "MIT" {
        write(&folder.join("LICENSE"), &fill("LICENSE", LICENSE))?;
    } else {
        println!("Put the text of the licence {license} in a file named LICENSE.");
    }

    println!("{id} is in {}. Go there, then:", folder.display());
    println!("  npm install");
    println!("  npm run build");
    println!("  baking dev .");
    Ok(())
}

/// A repository that was just created is empty enough.
fn is_free(folder: &Path) -> anyhow::Result<bool> {
    match fs::read_dir(folder) {
        Ok(entries) => {
            for entry in entries {
                if entry?.file_name() != ".git" {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error).with_context(|| format!("cannot open {}", folder.display())),
    }
}

fn git_user() -> Option<String> {
    let output = Command::new("git").args(["config", "user.name"]).output();
    let name = String::from_utf8(output.ok()?.stdout).ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Turns `My plugin!` into `my-plugin`.
fn word(text: &str) -> String {
    let text = text.to_lowercase();
    let parts = text.split(|c: char| !c.is_ascii_alphanumeric());
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join("-")
}

fn write(path: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, text).with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::examine;

    fn create(folder: &Path, name: &str, license: &str) {
        run(Create {
            folder: folder.to_owned(),
            name: Some(name.into()),
            author: Some("Jo \"J\" Doe".into()),
            id: None,
            license: license.into(),
        })
        .unwrap();
    }

    #[test]
    fn makes_a_plugin_that_the_catalogue_accepts() {
        let folder = tempfile::tempdir().unwrap();
        let plugin = folder.path().join("Boost Bar");
        fs::create_dir_all(&plugin).unwrap();
        let git = Command::new("git")
            .arg("-C")
            .arg(&plugin)
            .arg("init")
            .status();
        assert!(git.unwrap().success());
        create(&plugin, "Boost \"Bar\"", "MIT");

        let report = examine(&plugin, None);
        assert_eq!(report.mistakes, [""; 0]);
        let read = |path: &str| fs::read_to_string(plugin.join(path)).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&read("baking.json")).unwrap();
        assert_eq!(manifest["id"], "jo-j-doe.boost-bar");
        assert_eq!(manifest["name"], "Boost \"Bar\"");
        for (path, _) in FILES {
            let text = read(path);
            for left in ["my-plugin", "My plugin", "Author Name"] {
                assert!(!text.contains(left), "{path} still holds {left}");
            }
        }

        let other = folder.path().join("other");
        create(&other, "Other", "GPL-3.0-or-later");
        assert!(!other.join("LICENSE").exists());
        assert!(!is_free(&other).unwrap());
    }

    #[test]
    fn makes_identifiers() {
        assert_eq!(word("  My plugin! 2"), "my-plugin-2");
        assert_eq!(word("---"), "");
    }
}
