//! Reads the catalogue: the signed index, then the packages it mentions.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use bakingcore_api::names::Name;
use bakingcore_catalog::{
    archive::MAX_SIZE,
    cover::{self, Cover},
    index::{self, Index, Release, digest},
    presentation::{self, Presentation, PresentationError},
    signature::{SignatureError, verify},
};
use reqwest::{Client, header::ACCEPT};

use crate::package::PackageFile;

/// Where the catalogue of BakingCore publishes its index.
const OFFICIAL: &str =
    "https://raw.githubusercontent.com/Quillianne/baking-catalog/index/index.json";
/// The same file without the cache of the address above, which gives the old index
/// for five minutes after a publication, whatever the request says. GitHub limits
/// how often each address on the network reads this one.
const OFFICIAL_LATEST: &str =
    "https://api.github.com/repos/Quillianne/baking-catalog/contents/index.json?ref=index";
/// Counted by GitHub, and gathered once a day.
const OFFICIAL_DOWNLOADS: &str =
    "https://raw.githubusercontent.com/Quillianne/baking-catalog/downloads/downloads.json";
/// The public keys that sign it. There are several while one replaces another.
const OFFICIAL_KEYS: [&str; 1] =
    ["2e2a4848bc0f643d89f88e63875fad0acf21ff1e1a3a06b31a269cbec605fec8"];

/// Asks the API of GitHub for the content of a file. Other servers ignore it.
const RAW: &str = "application/vnd.github.raw+json, */*;q=0.5";

const MAX_INDEX: u64 = 32 * 1024 * 1024;
const MAX_DOWNLOADS: u64 = 1024 * 1024;

/// A catalogue to install plugins from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSource {
    /// Address of the index, or its path on this computer.
    pub location: String,
    /// Address or path of the same index, read first when the user asks for what
    /// is new. For when `location` may be late.
    pub latest: Option<String>,
    /// Public keys. An index signed by none of them is refused.
    pub keys: Vec<String>,
    /// Address or path of the number of downloads of each plugin. Nothing signs
    /// it, so it only serves to be shown.
    pub downloads: Option<String>,
}

impl CatalogSource {
    /// The catalogue of BakingCore.
    pub fn official() -> Self {
        Self {
            location: OFFICIAL.into(),
            latest: Some(OFFICIAL_LATEST.into()),
            keys: OFFICIAL_KEYS.map(String::from).into(),
            downloads: Some(OFFICIAL_DOWNLOADS.into()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("there is no catalogue yet")]
    None,
    #[error("the catalogue cannot be reached: {0}")]
    Network(#[from] reqwest::Error),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Signature(#[from] SignatureError),
    #[error("the package of {0} is not the one that was reviewed")]
    Altered(Name),
    #[error(transparent)]
    Presentation(#[from] PresentationError),
    #[error("the cover of {0}: {1}")]
    Cover(Name, &'static str),
    #[error("the numbers of downloads are damaged: {0}")]
    Downloads(serde_json::Error),
    #[error("what {0} sent is too large")]
    TooLarge(String),
}

/// Reads a catalogue and keeps its index. The app uses it through the host.
pub struct Catalog {
    source: Option<CatalogSource>,
    client: Client,
    /// The last index received, as it was signed, for when there is no network.
    cache: PathBuf,
    /// The covers received, by digest, for the same reason.
    covers: PathBuf,
    index: Mutex<Option<Arc<Index>>>,
    downloads: Mutex<BTreeMap<String, u64>>,
    refreshing: tokio::sync::Mutex<()>,
}

impl Catalog {
    /// Starts from what an earlier launch kept in `data_folder`.
    pub fn open(source: Option<CatalogSource>, data_folder: &Path) -> Result<Self, CatalogError> {
        let client = Client::builder()
            .user_agent(concat!("BakingCore/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .build()?;
        let cache = data_folder.join("catalog.json");
        let index = source.as_ref().and_then(|source| {
            let bytes = fs::read(&cache).ok()?;
            let index = verify(&bytes, &source.keys);
            index
                .inspect_err(|error| tracing::warn!(%error, "the saved catalogue is not used"))
                .ok()
        });
        Ok(Self {
            source,
            client,
            cache,
            covers: data_folder.join("covers"),
            index: Mutex::new(index.map(Arc::new)),
            downloads: Mutex::default(),
            refreshing: tokio::sync::Mutex::default(),
        })
    }

    pub(crate) fn is_open(&self) -> bool {
        self.source.is_some()
    }

    /// The last one received.
    pub fn index(&self) -> Option<Arc<Index>> {
        let index = self.index.lock().unwrap_or_else(PoisonError::into_inner);
        index.clone()
    }

    /// Returns whether there is something new.
    pub async fn refresh(&self) -> Result<bool, CatalogError> {
        let source = self.source.as_ref().ok_or(CatalogError::None)?;
        let _refreshing = self.refreshing.lock().await;
        self.receive(source, &source.location).await
    }

    /// Like [`Self::refresh`], but without the delay that `location` may have.
    pub async fn refresh_latest(&self) -> Result<bool, CatalogError> {
        let source = self.source.as_ref().ok_or(CatalogError::None)?;
        let _refreshing = self.refreshing.lock().await;
        if let Some(latest) = &source.latest {
            match self.receive(source, latest).await {
                Ok(is_new) => return Ok(is_new),
                Err(error) => tracing::warn!(%error, "the latest catalogue was not read"),
            }
        }
        self.receive(source, &source.location).await
    }

    /// Keeps the index found there if it is newer.
    async fn receive(&self, source: &CatalogSource, location: &str) -> Result<bool, CatalogError> {
        let bytes = self.read(location, MAX_INDEX).await?;
        let index = verify(&bytes, &source.keys)?;
        // The servers of the catalogue do not all have the new index at once. An
        // older one could also be sent on purpose, to hide a revocation.
        if self
            .index()
            .is_some_and(|current| current.number >= index.number)
        {
            return Ok(false);
        }
        let temporary = self.cache.with_extension("json.new");
        fs::write(&temporary, &bytes)
            .and_then(|()| fs::rename(&temporary, &self.cache))
            .map_err(at(&self.cache))?;
        self.forget_covers(&index);
        *self.index.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(index));
        Ok(true)
    }

    /// Gets the package of a release, provided it is the one that was reviewed.
    pub async fn download(
        &self,
        plugin: &Name,
        release: &Release,
    ) -> Result<PackageFile, CatalogError> {
        let source = self.source.as_ref().ok_or(CatalogError::None)?;
        let altered = || CatalogError::Altered(plugin.clone());
        let bytes = self.fetch(source, plugin, &release.package, MAX_SIZE);
        let bytes = bytes.await?;
        let package = PackageFile::from_bytes(&bytes).map_err(|_| altered())?;
        let manifest = package.manifest();
        if manifest.id != *plugin || manifest.version != release.version {
            return Err(altered());
        }
        Ok(package)
    }

    /// Gets the README of a release and its pictures. `None` if it has none.
    pub async fn presentation(
        &self,
        plugin: &Name,
        release: &Release,
    ) -> Result<Option<Presentation>, CatalogError> {
        let source = self.source.as_ref().ok_or(CatalogError::None)?;
        let Some(file) = &release.presentation else {
            return Ok(None);
        };
        let bytes = self.fetch(source, plugin, file, presentation::MAX_SIZE);
        let presentation = Presentation::from_bytes(&bytes.await?)?;
        Ok((!presentation.is_empty()).then_some(presentation))
    }

    /// Gets the cover of a plugin as a `data:` address. It is only downloaded once.
    pub async fn cover(
        &self,
        plugin: &Name,
        file: &index::PackageFile,
    ) -> Result<String, CatalogError> {
        let source = self.source.as_ref().ok_or(CatalogError::None)?;
        let kept = self.covers.join(&file.sha256);
        let address = |bytes: &[u8]| {
            let cover = Cover::read(bytes);
            let cover = cover.map_err(|why| CatalogError::Cover(plugin.clone(), why))?;
            Ok(cover.address())
        };
        if let Ok(bytes) = fs::read(&kept)
            && digest(&bytes) == file.sha256
        {
            return address(&bytes);
        }
        let bytes = self.fetch(source, plugin, file, cover::MAX_SIZE as u64);
        let bytes = bytes.await?;
        let address = address(&bytes)?;
        // It can be shown even if it cannot be kept.
        let written = fs::create_dir_all(&self.covers).and_then(|()| fs::write(&kept, &bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "the cover of {plugin} was not kept");
        }
        Ok(address)
    }

    /// Removes the covers that this index no longer has.
    fn forget_covers(&self, index: &Index) {
        let Ok(files) = fs::read_dir(&self.covers) else {
            return;
        };
        let covers = index.plugins.values().filter_map(|e| e.cover.as_ref());
        let known: BTreeSet<_> = covers.map(|cover| cover.sha256.as_str()).collect();
        for file in files.flatten() {
            if !known.contains(&*file.file_name().to_string_lossy()) {
                let _ = fs::remove_file(file.path());
            }
        }
    }

    /// How many times the packages of a plugin were downloaded, updates included.
    pub fn downloads(&self, plugin: &Name) -> Option<u64> {
        let downloads = self.downloads.lock();
        let downloads = downloads.unwrap_or_else(PoisonError::into_inner);
        downloads.get(plugin.as_str()).copied()
    }

    /// Returns whether there is something new.
    pub async fn refresh_downloads(&self) -> Result<bool, CatalogError> {
        let source = self.source.as_ref().ok_or(CatalogError::None)?;
        let Some(location) = &source.downloads else {
            return Ok(false);
        };
        let bytes = self.read(location, MAX_DOWNLOADS).await?;
        let read = serde_json::from_slice(&bytes).map_err(CatalogError::Downloads)?;
        let downloads = self.downloads.lock();
        let mut downloads = downloads.unwrap_or_else(PoisonError::into_inner);
        let is_new = *downloads != read;
        *downloads = read;
        Ok(is_new)
    }

    /// Gets a file that the index mentions, provided it is the same.
    async fn fetch(
        &self,
        source: &CatalogSource,
        plugin: &Name,
        file: &index::PackageFile,
        limit: u64,
    ) -> Result<Vec<u8>, CatalogError> {
        let location = resolve(&source.location, &file.url);
        let bytes = self.read(&location, file.size.min(limit)).await?;
        // Checked before anything reads the file.
        if digest(&bytes) != file.sha256 {
            return Err(CatalogError::Altered(plugin.clone()));
        }
        Ok(bytes)
    }

    async fn read(&self, location: &str, limit: u64) -> Result<Vec<u8>, CatalogError> {
        let too_large = || CatalogError::TooLarge(location.to_owned());
        if !is_url(location) {
            let path = Path::new(location);
            if fs::metadata(path).map_err(at(path))?.len() > limit {
                return Err(too_large());
            }
            return fs::read(path).map_err(at(path));
        }
        // Without this, the API of GitHub describes the file instead of giving it.
        let request = self.client.get(location).header(ACCEPT, RAW);
        let response = request.send().await?;
        let mut response = response.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() as u64 > limit {
                return Err(too_large());
            }
        }
        Ok(bytes)
    }
}

fn is_url(location: &str) -> bool {
    location.starts_with("https://") || location.starts_with("http://")
}

/// The place of a package, which the index gives in full or from its own place.
fn resolve(index: &str, package: &str) -> String {
    if is_url(package) {
        return package.to_owned();
    }
    let separators: &[char] = if is_url(index) { &['/'] } else { &['/', '\\'] };
    let folder = index.rfind(separators).map_or("", |end| &index[..=end]);
    format!("{folder}{package}")
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> CatalogError {
    let path = path.to_owned();
    |source| CatalogError::Io { path, source }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_packages_from_the_index() {
        let web = "https://a.example/index/index.json";
        assert_eq!(
            resolve(web, "p/a.baking"),
            "https://a.example/index/p/a.baking"
        );
        assert_eq!(resolve(web, "https://b.example/a"), "https://b.example/a");
        assert_eq!(resolve("/tmp/index.json", "a.baking"), "/tmp/a.baking");
        assert_eq!(resolve("C:\\c\\index.json", "a.baking"), "C:\\c\\a.baking");
        assert_eq!(resolve("index.json", "a.baking"), "a.baking");
    }
}
