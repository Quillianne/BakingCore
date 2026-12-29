//! The `echo` example, run by the real host.

use std::{env, fs, path::PathBuf, time::Duration};

use bakingcore::Core;
use bakingcore_host::{Host, HostOptions, Status};
use serde_json::json;
use tokio::time::timeout;

/// Cargo puts examples in a folder above the tests.
fn example(name: &str) -> PathBuf {
    let file = format!("examples/{name}{}", env::consts::EXE_SUFFIX);
    let test = env::current_exe().unwrap();
    test.ancestors()
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file())
        .expect("the example is built with the tests")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_executable_plugin_runs_and_stops() {
    let folder = tempfile::tempdir().unwrap();
    let plugin = folder.path().join("echo");
    fs::create_dir_all(&plugin).unwrap();
    let program = format!("echo{}", env::consts::EXE_SUFFIX);
    fs::copy(example("echo"), plugin.join(&program)).unwrap();
    let manifest = json!({
        "id": "example.echo", "name": "Echo", "version": "1.0.0", "api": 1,
        "author": "Quillianne", "license": "MIT",
        "logic": { "executable": { env::consts::OS: program } },
        "provides": ["echo.json"]
    });
    let contract = json!({
        "name": "example.echo", "version": "1.0",
        "data": { "launches": { "type": "integer" } },
        "functions": { "say": { "input": { "type": "string" }, "output": { "type": "string" } } }
    });
    fs::write(plugin.join("baking.json"), manifest.to_string()).unwrap();
    fs::write(plugin.join("echo.json"), contract.to_string()).unwrap();

    let options = HostOptions {
        port: 0,
        catalog: None,
        ..HostOptions::new(folder.path().join("data"))
    };
    let host = Host::start(Core::new(), options).await.unwrap();
    let mut changes = host.changes();
    let id = host.install(&plugin).await.unwrap();
    let running = async {
        while host.status(&id) != Some(Status::Running) {
            changes.changed().await.unwrap();
        }
    };
    timeout(Duration::from_secs(20), running).await.unwrap();

    // It ends by itself when asked, well before it would be killed.
    timeout(Duration::from_secs(2), host.stop()).await.unwrap();
}
