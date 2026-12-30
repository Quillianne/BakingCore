//! Reads a plugin from its folder.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use bakingcore_api::manifest::{Contract, InvalidManifest, Logic, MANIFEST_FILE, Manifest};
use bakingcore_catalog::{
    archive::{Archive, ArchiveError, MAX_SIZE},
    index::digest,
};
use jsonschema::Validator;
use serde::de::DeserializeOwned;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{path}: {source}")]
    Invalid {
        path: PathBuf,
        source: InvalidManifest,
    },
    #[error("{path}: the schema of `{item}` is not valid: {message}")]
    Schema {
        path: PathBuf,
        item: String,
        message: String,
    },
    #[error("{0} is mentioned in the manifest but is missing")]
    MissingFile(PathBuf),
}

/// A plugin whose files have been read and checked.
#[derive(Debug)]
pub struct Package {
    pub folder: PathBuf,
    pub manifest: Manifest,
    pub contracts: Vec<Arc<LoadedContract>>,
    /// Different each time the app reads the plugin again.
    pub(crate) load: u64,
}

/// A contract with its schemas ready to use.
#[derive(Debug)]
pub struct LoadedContract {
    pub contract: Contract,
    pub(crate) data: BTreeMap<String, Validator>,
    pub(crate) inputs: BTreeMap<String, Validator>,
    pub(crate) outputs: BTreeMap<String, Validator>,
    pub(crate) points: BTreeMap<String, Validator>,
}

impl Package {
    pub fn load(folder: &Path) -> Result<Self, PackageError> {
        let package = Self::read(folder)?;
        match package.missing_files().into_iter().next() {
            Some(file) => Err(PackageError::MissingFile(file)),
            None => Ok(package),
        }
    }

    /// Reads the manifest and the contracts. The program and the pages may be
    /// absent, since the source code of a plugin does not hold them.
    pub fn read(folder: &Path) -> Result<Self, PackageError> {
        let folder = std::path::absolute(folder).map_err(|source| PackageError::Io {
            path: folder.to_owned(),
            source,
        })?;
        let path = folder.join(MANIFEST_FILE);
        let manifest: Manifest = read(&path)?;
        manifest
            .validate()
            .map_err(|source| PackageError::Invalid { path, source })?;
        let contracts = manifest
            .provides
            .iter()
            .map(|file| LoadedContract::load(&folder.join(file.as_str())).map(Arc::new))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            folder,
            manifest,
            contracts,
            load: 0,
        })
    }

    /// The program and the pages that are not there.
    pub fn missing_files(&self) -> Vec<PathBuf> {
        let manifest = &self.manifest;
        // An executable for another system may well be absent.
        let program = match &manifest.logic {
            Some(Logic::Node(file)) => Some(file),
            Some(Logic::Executable(programs)) => programs.current(),
            None => None,
        };
        let web = self.folder.join(manifest.web.as_str());
        let pages = manifest.pages.values();
        program
            .map(|file| self.folder.join(file.as_str()))
            .into_iter()
            .chain(pages.map(|page| web.join(page.file.as_str())))
            .filter(|file| !file.is_file())
            .collect()
    }
}

/// A plugin in a single file, read once so that what the user is shown is what
/// gets installed.
#[derive(Debug, Clone)]
pub struct PackageFile {
    pub(crate) archive: Archive,
    pub(crate) digest: String,
}

impl PackageFile {
    pub fn open(path: &Path) -> Result<Self, ArchiveError> {
        let at = |source| ArchiveError::Io {
            path: path.to_owned(),
            source,
        };
        if fs::metadata(path).map_err(at)?.len() > MAX_SIZE {
            return Err(ArchiveError::TooLarge);
        }
        Self::from_bytes(&fs::read(path).map_err(at)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ArchiveError> {
        Ok(Self {
            archive: Archive::from_bytes(bytes)?,
            digest: digest(bytes),
        })
    }

    pub fn archive(&self) -> &Archive {
        &self.archive
    }

    pub fn manifest(&self) -> &Manifest {
        &self.archive.manifest
    }
}

impl LoadedContract {
    fn load(path: &Path) -> Result<Self, PackageError> {
        let contract: Contract = read(path)?;
        contract
            .validate()
            .map_err(|source| PackageError::Invalid {
                path: path.to_owned(),
                source,
            })?;
        Self::compile(contract, path)
    }

    /// For the contracts of BakingCore itself.
    pub(crate) fn built_in(text: &str) -> Result<Self, PackageError> {
        let path = Path::new("built-in");
        let contract = serde_json::from_str(text).map_err(|source| PackageError::Json {
            path: path.to_owned(),
            source,
        })?;
        Self::compile(contract, path)
    }

    fn compile(contract: Contract, path: &Path) -> Result<Self, PackageError> {
        let compile = |schemas: Vec<(&String, &Value)>| {
            schemas
                .into_iter()
                .map(|(item, schema)| {
                    jsonschema::validator_for(schema)
                        .map(|validator| (item.clone(), validator))
                        .map_err(|error| PackageError::Schema {
                            path: path.to_owned(),
                            item: item.clone(),
                            message: error.to_string(),
                        })
                })
                .collect::<Result<BTreeMap<_, _>, _>>()
        };
        let functions = &contract.functions;
        Ok(Self {
            data: compile(contract.data.iter().collect())?,
            inputs: compile(functions.iter().map(|(n, f)| (n, &f.input)).collect())?,
            outputs: compile(functions.iter().map(|(n, f)| (n, &f.output)).collect())?,
            points: compile(contract.points.iter().collect())?,
            contract,
        })
    }
}

/// Says what is wrong with a value, or nothing if it fits.
pub(crate) fn mismatch(validator: &Validator, value: &Value) -> Option<String> {
    let error = validator.iter_errors(value).next()?;
    let place = error.instance_path().to_string();
    Some(if place.is_empty() {
        error.to_string()
    } else {
        format!("at {place}: {error}")
    })
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T, PackageError> {
    let bytes = fs::read(path).map_err(|source| PackageError::Io {
        path: path.to_owned(),
        source,
    })?;
    // Editors on Windows may add this mark at the beginning.
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    serde_json::from_slice(bytes).map_err(|source| PackageError::Json {
        path: path.to_owned(),
        source,
    })
}
