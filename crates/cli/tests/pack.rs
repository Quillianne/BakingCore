//! From the template to a package that starts. Needs Node.js and npm.

use std::{path::Path, process::Command};

use bakingcore_catalog::archive::Archive;

fn baking(folder: &Path, arguments: &[&str]) -> bool {
    let status = Command::new(env!("CARGO_BIN_EXE_baking"))
        .args(arguments)
        .current_dir(folder)
        .status();
    status.unwrap().success()
}

#[test]
fn a_new_plugin_can_be_packed() {
    let folder = tempfile::tempdir().unwrap();
    let create = ["create", "demo", "--author", "Test"];
    assert!(baking(folder.path(), &create));
    assert!(!baking(folder.path(), &create), "the folder is not empty");
    // `pack` starts the plugin, away from its source code.
    let pack = ["pack", "demo", "--output", "demo.baking"];
    assert!(baking(folder.path(), &pack));

    // The template and the SDK agree on types.
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let check = Command::new(npm)
        .args(["run", "check"])
        .current_dir(folder.path().join("demo"))
        .status();
    assert!(check.unwrap().success());

    let bytes = std::fs::read(folder.path().join("demo.baking")).unwrap();
    let archive = Archive::from_bytes(&bytes).unwrap();
    assert_eq!(archive.manifest.id.as_str(), "test.demo");
    assert!(archive.missing().is_empty());
    assert!(
        archive
            .files()
            .all(|(path, _)| !path.contains("node_modules"))
    );

    // The version is now published, so the next one must be another.
    let again = ["check", "demo", "--previous", "demo.baking"];
    assert!(!baking(folder.path(), &again));
}
