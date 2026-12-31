//! Plugins installed, updated and stopped by a catalogue made for the test.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use axum::{Router, routing::get_service};
use bakingcore::Core;
use bakingcore_api::names::Name;
use bakingcore_catalog::{
    archive::Archive,
    index::{self, Entry, Index, Origin, Provided, Release, Revocation},
    signature::{SecretKey, sign},
};
use bakingcore_host::{
    Block, CatalogError, CatalogSource, Host, HostError, HostOptions, PackageFile, PlanError,
    Status,
};
use serde_json::{Value, json};
use tokio::time::timeout;
use tower_http::services::ServeDir;

struct Shop {
    folder: tempfile::TempDir,
    key: SecretKey,
    index: Index,
}

impl Shop {
    fn new() -> Self {
        let shop = Self {
            folder: tempfile::tempdir().unwrap(),
            key: SecretKey::generate(),
            index: Index::default(),
        };
        shop.publish_as_is();
        shop
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join("shop").join(name)
    }

    /// Adds a version of a plugin without a process, so that it runs at once.
    fn add(&mut self, id: &str, version: &str, provides: &[&str], uses: Value) {
        let folder = tempfile::tempdir().unwrap();
        let split: Vec<_> = provides
            .iter()
            .map(|contract| contract.split_once(' ').unwrap())
            .collect();
        let manifest = json!({
            "id": id, "name": id, "version": version, "api": 1, "author": "a", "license": "MIT",
            "provides": split.iter().map(|(name, _)| format!("{name}.json")).collect::<Vec<_>>(),
            "uses": uses
        });
        fs::write(folder.path().join("baking.json"), manifest.to_string()).unwrap();
        for (name, version) in &split {
            let contract = json!({ "name": name, "version": version });
            let file = folder.path().join(format!("{name}.json"));
            fs::write(file, contract.to_string()).unwrap();
        }
        let archive = Archive::from_folder(folder.path()).unwrap();
        let bytes = archive.to_bytes().unwrap();
        let url = format!("{id}-{version}.baking");
        fs::write(self.path(&url), &bytes).unwrap();
        let provides = split.iter().map(|(name, version)| Provided {
            name: name.parse().unwrap(),
            version: (*version).to_owned().try_into().unwrap(),
        });
        let origin = Origin {
            commit: "c".into(),
            published: 0,
            url,
        };
        let release = Release::new(&archive, &bytes, provides.collect(), origin);
        let entry = self.index.plugins.entry(name(id)).or_insert(Entry {
            repository: "https://github.com/a/b".into(),
            folder: None,
            cover: None,
            releases: Vec::new(),
        });
        entry.releases.push(release);
    }

    fn publish(&mut self) {
        self.index.number += 1;
        self.publish_as_is();
    }

    fn publish_as_is(&self) {
        let text = sign(&self.index, std::slice::from_ref(&self.key)).unwrap();
        fs::create_dir_all(self.path("")).unwrap();
        fs::write(self.path("index.json"), text).unwrap();
    }

    async fn host(&self) -> Host {
        self.host_at(self.path("index.json").to_str().unwrap())
            .await
    }

    async fn host_at(&self, location: &str) -> Host {
        self.host_with(location, None).await
    }

    async fn host_with(&self, location: &str, latest: Option<String>) -> Host {
        let options = HostOptions {
            port: 0,
            catalog: Some(CatalogSource {
                location: location.into(),
                latest,
                keys: vec![self.key.public()],
                downloads: None,
            }),
            ..HostOptions::new(self.folder.path().join("data"))
        };
        Host::start(Core::new(), options).await.unwrap()
    }
}

fn name(text: &str) -> Name {
    text.parse().unwrap()
}

async fn install(host: &Host, plugin: &str) -> Result<(), HostError> {
    let plan = host.plan(&name(plugin))?;
    host.install_plan(&plan).await
}

fn versions(host: &Host) -> Vec<String> {
    let plugins = host.plugins().into_iter();
    plugins
        .map(|p| format!("{} {}", p.manifest.id, p.manifest.version))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn installs_and_updates_with_what_is_needed() {
    let mut shop = Shop::new();
    shop.add("t.app", "1.0.0", &[], json!({ "c.x": "1.0" }));
    shop.add("c.x", "1.0.0", &["c.x 1.0"], json!({}));
    shop.publish();

    // Over the network, as users do.
    let files = Router::new().fallback_service(get_service(ServeDir::new(shop.path(""))));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/index.json", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, files).await });
    let host = shop.host_at(&address).await;
    host.refresh_catalog().await.unwrap();

    assert_eq!(host.offers().unwrap().len(), 2);
    install(&host, "t.app").await.unwrap();
    assert_eq!(versions(&host), ["t.app 1.0.0", "c.x 1.0.0"]);
    let all_run = |host: &Host| host.plugins().iter().all(|p| p.status == Status::Running);
    assert!(all_run(&host));
    assert!(
        host.plugins()
            .iter()
            .all(|p| p.reviewed && p.update.is_none())
    );

    // The new version of one needs that of the other.
    shop.add("t.app", "1.1.0", &[], json!({ "c.x": "1.1" }));
    shop.add("c.x", "1.1.0", &["c.x 1.1"], json!({}));
    let agreed = host.plan(&name("t.app"));
    assert!(matches!(
        agreed,
        Err(HostError::Plan(PlanError::UpToDate(_)))
    ));
    shop.publish();
    host.refresh_catalog().await.unwrap();
    assert!(host.plugins().iter().all(|p| p.update.is_some()));
    install(&host, "t.app").await.unwrap();
    assert_eq!(versions(&host), ["t.app 1.1.0", "c.x 1.1.0"]);
    assert!(all_run(&host));

    // Everything is remembered, even without the catalogue.
    host.stop().await;
    fs::remove_file(shop.path("index.json")).unwrap();
    let host = shop.host().await;
    assert!(host.refresh_catalog().await.is_err());
    assert_eq!(host.offers().unwrap().len(), 2);
    assert!(host.plugins().iter().all(|p| p.reviewed));
    assert!(all_run(&host));
}

#[tokio::test(flavor = "multi_thread")]
async fn stops_what_the_catalogue_withdrew() {
    let mut shop = Shop::new();
    shop.add("t.bad", "1.0.0", &["c.x 1.0"], json!({}));
    shop.add("t.user", "1.0.0", &[], json!({ "c.x": "1.0" }));
    shop.publish();
    let host = shop.host().await;
    host.refresh_catalog().await.unwrap();
    install(&host, "t.user").await.unwrap();

    shop.index.revoked.push(Revocation {
        plugin: name("t.bad"),
        versions: Some(BTreeSet::from(["1.0.0".parse().unwrap()])),
        reason: "It steals passwords".into(),
    });
    shop.publish();
    host.refresh_catalog().await.unwrap();
    let revoked = |host: &Host| {
        matches!(host.status(&name("t.bad")),
            Some(Status::Blocked(Block::Revoked { reason })) if reason == "It steals passwords")
    };
    assert!(revoked(&host));
    assert!(matches!(
        host.status(&name("t.user")),
        Some(Status::Blocked(Block::Missing { .. }))
    ));

    // Neither an older index nor the lack of one brings it back.
    let number = shop.index.number;
    let revocations = std::mem::take(&mut shop.index.revoked);
    shop.index.number = 1;
    shop.publish_as_is();
    host.refresh_catalog().await.unwrap();
    assert!(revoked(&host));
    host.stop().await;
    fs::remove_file(shop.path("index.json")).unwrap();
    let host = shop.host().await;
    assert!(revoked(&host));
    host.set_enabled(&name("t.bad"), false).await.unwrap();
    host.set_enabled(&name("t.bad"), true).await.unwrap();
    assert!(revoked(&host));

    // A corrected version does.
    shop.index.revoked = revocations;
    shop.index.number = number;
    shop.add("t.bad", "1.0.1", &["c.x 1.0"], json!({}));
    shop.publish();
    host.refresh_catalog().await.unwrap();
    install(&host, "t.bad").await.unwrap();
    assert_eq!(host.status(&name("t.user")), Some(Status::Running));
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_what_was_altered() {
    let mut shop = Shop::new();
    shop.add("t.first", "1.0.0", &[], json!({ "c.x": "1.0" }));
    shop.add("t.second", "1.0.0", &["c.x 1.0"], json!({}));
    shop.publish();
    let host = shop.host().await;
    host.refresh_catalog().await.unwrap();

    // One wrong package, and none is installed.
    let path = shop.path("t.second-1.0.0.baking");
    let original = fs::read(&path).unwrap();
    let mut altered = original.clone();
    altered[40] ^= 1;
    fs::write(&path, altered).unwrap();
    let error = install(&host, "t.first").await.unwrap_err();
    assert!(
        matches!(error, HostError::Catalog(CatalogError::Altered(_))),
        "{error}"
    );
    assert!(host.plugins().is_empty());

    // The user agreed to something that is no longer true.
    fs::write(&path, original).unwrap();
    let plan = host.plan(&name("t.first")).unwrap();
    shop.add("t.second", "1.0.1", &["c.x 1.0"], json!({}));
    shop.publish();
    host.refresh_catalog().await.unwrap();
    let error = host.install_plan(&plan).await.unwrap_err();
    assert!(matches!(error, HostError::PlanChanged), "{error}");

    // An index signed by someone else changes nothing.
    shop.key = SecretKey::generate();
    shop.publish();
    let error = host.refresh_catalog().await.unwrap_err();
    assert!(
        matches!(error, HostError::Catalog(CatalogError::Signature(_))),
        "{error}"
    );
    assert_eq!(host.offers().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn tells_a_reviewed_file_from_another() {
    let mut shop = Shop::new();
    shop.add("t.a", "1.0.0", &[], json!({}));
    shop.publish();
    let host = shop.host().await;
    host.refresh_catalog().await.unwrap();

    let reviewed = PackageFile::open(&shop.path("t.a-1.0.0.baking")).unwrap();
    assert!(host.is_reviewed(&reviewed));
    host.install_package(&reviewed).await.unwrap();
    assert!(host.plugins()[0].reviewed);

    let source = shop.folder.path().join("source");
    unpack(&shop.path("t.a-1.0.0.baking"), &source);
    fs::write(source.join("README.md"), "Changed").unwrap();
    let bytes = Archive::from_folder(&source).unwrap().to_bytes().unwrap();
    let other = PackageFile::from_bytes(&bytes).unwrap();
    assert!(!host.is_reviewed(&other));
    host.install_package(&other).await.unwrap();
    assert!(!host.plugins()[0].reviewed);

    // Withdrawing the reviewed version says nothing of this one, and the
    // catalogue does not update what it did not provide.
    shop.index.revoked.push(Revocation {
        plugin: name("t.a"),
        versions: Some(BTreeSet::from(["1.0.0".parse().unwrap()])),
        reason: "Broken".into(),
    });
    shop.add("t.a", "1.1.0", &[], json!({}));
    shop.publish();
    host.refresh_catalog().await.unwrap();
    let plugin = &host.plugins()[0];
    assert_eq!((&plugin.status, &plugin.update), (&Status::Running, &None));
    // Unless the user asks for it.
    install(&host, "t.a").await.unwrap();
    assert!(host.plugins()[0].reviewed);
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_the_catalogue_by_itself() {
    let mut shop = Shop::new();
    shop.add("t.a", "1.0.0", &[], json!({}));
    shop.publish();
    let host = shop.host().await;
    let mut changes = host.changes();
    let wait = async {
        while host.offers().is_none() {
            changes.changed().await.unwrap();
        }
    };
    timeout(Duration::from_secs(10), wait).await.unwrap();
}

/// The beginning of a PNG file of 960 × 540 pixels, which is enough to recognise it.
const COVER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x03\xc0\0\0\x02\x1c\x08\x06\0\0\0\0\0\0\0";

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_covers_for_when_there_is_no_network() {
    let mut shop = Shop::new();
    shop.add("t.a", "1.0.0", &[], json!({}));
    shop.add("t.b", "1.0.0", &[], json!({}));
    let (a, b) = (name("t.a"), name("t.b"));
    fs::write(shop.path("a.png"), COVER).unwrap();
    let cover = index::PackageFile::new("a.png".into(), COVER);
    shop.index.plugins.get_mut(&a).unwrap().cover = Some(cover);
    shop.publish();
    let host = shop.host().await;
    host.refresh_catalog().await.unwrap();

    // Another picture than the one in the index is not shown.
    fs::write(shop.path("a.png"), [COVER, b"x"].concat()).unwrap();
    assert!(host.cover(&a).await.is_err());
    fs::write(shop.path("a.png"), COVER).unwrap();
    let shown = host.cover(&a).await.unwrap().unwrap();
    assert!(shown.starts_with("data:image/png;base64,"), "{shown}");
    assert_eq!(host.cover(&b).await.unwrap(), None);

    fs::remove_file(shop.path("a.png")).unwrap();
    assert_eq!(host.cover(&a).await.unwrap(), Some(shown));
    host.stop().await;
    let host = shop.host().await;
    assert!(host.cover(&a).await.unwrap().is_some());

    // It leaves the computer with the index that had it.
    let covers = shop.folder.path().join("data/covers");
    assert_eq!(fs::read_dir(&covers).unwrap().count(), 1);
    shop.index.plugins.get_mut(&a).unwrap().cover = None;
    shop.publish();
    host.refresh_catalog().await.unwrap();
    assert_eq!(fs::read_dir(&covers).unwrap().count(), 0);
    assert_eq!(host.cover(&a).await.unwrap(), None);
}

fn unpack(package: &Path, folder: &Path) {
    let archive = Archive::from_bytes(&fs::read(package).unwrap()).unwrap();
    archive.unpack(folder).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_the_latest_when_the_user_asks() {
    let mut shop = Shop::new();
    shop.add("t.a", "1.0.0", &[], json!({}));
    shop.publish();
    let late = shop.path("late.json");
    fs::copy(shop.path("index.json"), &late).unwrap();
    let latest = shop.path("index.json").to_str().unwrap().to_owned();
    let host = shop.host_with(late.to_str().unwrap(), Some(latest)).await;
    host.refresh_catalog().await.unwrap();
    assert!(!host.refresh_catalog().await.unwrap());

    // The usual address still gives the old index.
    shop.add("t.b", "1.0.0", &[], json!({}));
    shop.publish();
    assert!(host.refresh_catalog().await.unwrap());
    assert_eq!(host.offers().unwrap().len(), 2);

    // GitHub may refuse the other one, and the usual one is enough then.
    shop.add("t.c", "1.0.0", &[], json!({}));
    shop.publish();
    fs::rename(shop.path("index.json"), &late).unwrap();
    assert!(host.refresh_catalog().await.unwrap());
    assert_eq!(host.offers().unwrap().len(), 3);
}
