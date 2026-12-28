//! A whole catalogue, from the reviewed commit to the app. Repositories on this
//! computer stand in for those of GitHub. Needs git and Node.js.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use bakingcore::Core;
use bakingcore_host::{Block, CatalogSource, Host, HostOptions, Status};
use serde_json::{Value, json};

struct Bench {
    folder: tempfile::TempDir,
    key: String,
    public: String,
}

impl Bench {
    fn new() -> Self {
        let mut bench = Self {
            folder: tempfile::tempdir().unwrap(),
            key: String::new(),
            public: String::new(),
        };
        bench.public = bench.succeed(&["catalog", "key", "secret"]);
        bench.key = fs::read_to_string(bench.path("secret")).unwrap();
        bench.write("catalog/public-keys.txt", &bench.public);
        bench.write("catalog/revoked.json", "[]");
        fs::create_dir_all(bench.path("catalog/plugins")).unwrap();
        bench
    }

    fn path(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn command(&self, arguments: &[&str]) -> Output {
        let github = self.path("github");
        Command::new(env!("CARGO_BIN_EXE_baking"))
            .args(arguments)
            .current_dir(self.folder.path())
            .env("BAKING_CATALOG_KEY", &self.key)
            // Git takes the repositories of GitHub from a folder.
            .env("GIT_CONFIG_COUNT", "1")
            .env(
                "GIT_CONFIG_KEY_0",
                format!(
                    "url.{}/.insteadOf",
                    github.display().to_string().replace('\\', "/")
                ),
            )
            .env("GIT_CONFIG_VALUE_0", "https://github.com/")
            .output()
            .unwrap()
    }

    #[track_caller]
    fn succeed(&self, arguments: &[&str]) -> String {
        let output = self.command(arguments);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    #[track_caller]
    fn fail(&self, arguments: &[&str]) -> String {
        let output = self.command(arguments);
        assert!(!output.status.success());
        let mut text = String::from_utf8(output.stdout).unwrap();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        text
    }

    /// The author writes a version, and the catalogue is asked to take it.
    fn propose(&self, version: &str, data: Value) {
        let id = "test.goals";
        let contract = json!({ "name": id, "version": "1.0", "data": data });
        self.write("github/a/goals/goals.json", &contract.to_string());
        let manifest = json!({
            "id": id, "name": "Goals", "version": version, "api": 1, "description": "Goals",
            "author": "A `clever` name", "license": "MIT", "provides": ["goals.json"],
            "access": { "network": "Sends goals" }
        });
        self.write("github/a/goals/baking.json", &manifest.to_string());
        self.write("github/a/goals/LICENSE", "MIT");
        let repository = self.path("github/a/goals");
        git(&repository, &["init", "--quiet"]);
        git(
            &repository,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        git(&repository, &["add", "."]);
        let author = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
        git(
            &repository,
            &[&author[..], &["commit", "--quiet", "-m", version]].concat(),
        );
        let entry = json!({
            "repository": "https://github.com/a/goals",
            "commit": git(&repository, &["rev-parse", "HEAD"])
        });
        self.write("catalog/plugins/test.goals.json", &entry.to_string());
    }

    async fn host(&self) -> Host {
        let options = HostOptions {
            port: 0,
            catalog: Some(CatalogSource {
                location: self.path("published/index.json").to_str().unwrap().into(),
                keys: vec![self.public.clone()],
            }),
            ..HostOptions::new(self.path("data"))
        };
        Host::start(Core::new(), options).await.unwrap()
    }
}

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

const CHECK: [&str; 4] = ["catalog", "check", "catalog", "--json"];
const BUILD: [&str; 6] = [
    "catalog",
    "build",
    "test.goals",
    "catalog",
    "--summary",
    "summary.md",
];
const PUBLISH: [&str; 5] = ["catalog", "publish", "catalog", "--packages", "packages"];
const INDEX: [&str; 2] = ["--index", "published/index.json"];

#[tokio::test(flavor = "multi_thread")]
async fn publishes_what_was_reviewed_until_it_is_withdrawn() {
    let bench = Bench::new();
    bench.propose("1.0.0", json!({ "blue": true }));
    assert_eq!(bench.succeed(&CHECK), r#"["test.goals"]"#);
    let missing = bench.fail(&PUBLISH);
    assert!(missing.contains("is missing"), "{missing}");
    bench.succeed(&BUILD);
    bench.succeed(&PUBLISH);

    let host = bench.host().await;
    let plugin = "test.goals".parse().unwrap();
    host.refresh_catalog().await.unwrap();
    host.install_plan(&host.plan(&plugin).unwrap())
        .await
        .unwrap();
    assert_eq!(host.status(&plugin), Some(Status::Running));

    // From here on, everything is compared with what is published.
    let with_index = |command: &[&str]| -> Vec<String> {
        command
            .iter()
            .chain(&INDEX)
            .map(ToString::to_string)
            .collect()
    };
    let run = |command: &[&str]| {
        let command = with_index(command);
        bench.succeed(&command.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let refused = |command: &[&str]| {
        let command = with_index(command);
        bench.fail(&command.iter().map(String::as_str).collect::<Vec<_>>())
    };
    assert_eq!(run(&CHECK), "[]");
    assert!(run(&PUBLISH).contains("Nothing changed"));

    // A version that breaks its contract without saying so is not built.
    bench.propose("1.1.0", json!({ "red": true }));
    assert!(refused(&BUILD).contains("data/blue was removed"));
    bench.propose("1.0.0", json!({ "blue": true }));
    assert!(refused(&BUILD).contains("already published"));
    assert!(refused(&PUBLISH).contains("not higher"));

    bench.propose("1.1.0", json!({ "blue": true }));
    run(&BUILD);
    let summary = fs::read_to_string(bench.path("summary.md")).unwrap();
    assert!(
        summary.contains("https://github.com/a/goals/compare/"),
        "{summary}"
    );
    assert!(summary.contains("`A 'clever' name`"), "{summary}");
    run(&PUBLISH);
    host.refresh_catalog().await.unwrap();
    assert!(host.plugins()[0].update.is_some());
    host.install_plan(&host.plan(&plugin).unwrap())
        .await
        .unwrap();

    let revoked = json!([{ "plugin": "test.goals", "reason": "It lies" }]);
    bench.write("catalog/revoked.json", &revoked.to_string());
    assert_eq!(run(&CHECK), "[]");
    run(&PUBLISH);
    host.refresh_catalog().await.unwrap();
    assert!(matches!(
        host.status(&plugin),
        Some(Status::Blocked(Block::Revoked { .. }))
    ));
}

#[test]
fn refuses_wrong_files_and_keys() {
    let bench = Bench::new();
    let entry = |repository: &str, commit: &str| {
        let entry = json!({ "repository": repository, "commit": commit });
        bench.write("catalog/plugins/test.a.json", &entry.to_string());
    };
    let (repository, commit) = ("https://github.com/a/b", "a".repeat(40));
    entry(repository, &commit);
    bench.succeed(&CHECK);
    for wrong in [
        "http://github.com/a/b",
        "https://evil.example/a/b",
        "https://github.com/a/b/c",
        "https://github.com/a/--upload-pack=x",
        "--upload-pack=x",
    ] {
        entry(wrong, &commit);
        assert!(bench.fail(&CHECK).contains("`repository`"), "{wrong}");
    }
    entry(repository, "main");
    assert!(bench.fail(&CHECK).contains("`commit`"));
    fs::remove_file(bench.path("catalog/plugins/test.a.json")).unwrap();

    // The key does not overwrite another, and must be the one that is announced.
    bench.fail(&["catalog", "key", "secret"]);
    bench.write("catalog/public-keys.txt", &"0".repeat(64));
    assert!(bench.fail(&PUBLISH).contains("public key"));
}
