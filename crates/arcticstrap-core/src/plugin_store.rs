use crate::plugins::validate_manifest;
use crate::{
    DiagnosticStore, FoundationError, FoundationResult, PluginManager, PluginManifest,
    PluginPermission,
};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MANIFEST_FILE: &str = "plugin.json";
const MODULE_FILE: &str = "plugin.wasm";
const GRANTS_FILE: &str = "grants.json";
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_MODULE_BYTES: u64 = 8 * 1024 * 1024;
static STAGING_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PluginLoadReport {
    pub loaded: Vec<String>,
    pub failed: Vec<String>,
}

#[derive(Clone)]
pub struct PluginPackageStore {
    root: PathBuf,
}

impl PluginPackageStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn discover(&self) -> FoundationResult<Vec<String>> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let root_metadata = fs::symlink_metadata(&self.root)?;
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            return Err(FoundationError::Plugin(
                "plugin directory must be a regular directory".into(),
            ));
        }
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                continue;
            }
            if let Some(id) = entry.file_name().to_str() {
                ids.push(id.to_owned());
            }
        }
        ids.sort();
        Ok(ids)
    }

    pub fn install_from_directory(
        &self,
        source: &Path,
        granted: BTreeSet<PluginPermission>,
        manager: &PluginManager,
        diagnostics: Option<DiagnosticStore>,
    ) -> FoundationResult<String> {
        let source_metadata = fs::symlink_metadata(source).map_err(|error| {
            FoundationError::Plugin(format!("could not inspect plugin package: {error}"))
        })?;
        if !source_metadata.is_dir() || source_metadata.file_type().is_symlink() {
            return Err(FoundationError::Plugin(
                "plugin package source must be a regular directory".into(),
            ));
        }
        let manifest_bytes =
            read_bounded_regular_file(&source.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)?;
        let wasm = read_bounded_regular_file(&source.join(MODULE_FILE), MAX_MODULE_BYTES)?;
        let manifest: PluginManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|_| FoundationError::Plugin("plugin manifest is invalid".into()))?;
        validate_manifest(&manifest)?;
        if !granted.is_subset(&manifest.requested_permissions) {
            return Err(FoundationError::Plugin(
                "granted permissions must be requested by the plugin".into(),
            ));
        }
        let id = manifest.id.clone();
        if !self.root.exists() {
            fs::create_dir_all(&self.root)?;
        }
        let root_metadata = fs::symlink_metadata(&self.root)?;
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            return Err(FoundationError::Plugin(
                "plugin directory must be a regular directory".into(),
            ));
        }
        let destination = self.root.join(&id);
        if destination.exists() {
            return Err(FoundationError::Plugin(
                "plugin is already installed".into(),
            ));
        }
        let staging = self.root.join(format!(
            ".stage-{}-{}",
            std::process::id(),
            STAGING_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&staging)?;
        let installed = (|| -> FoundationResult<()> {
            write_new_file(&staging.join(MANIFEST_FILE), &manifest_bytes)?;
            write_new_file(&staging.join(MODULE_FILE), &wasm)?;
            let grants = serde_json::to_vec(&granted).map_err(|_| {
                FoundationError::Plugin("could not encode plugin permissions".into())
            })?;
            write_new_file(&staging.join(GRANTS_FILE), &grants)?;
            fs::rename(&staging, &destination)?;
            manager.register_wasm(manifest, granted, &wasm, diagnostics)?;
            Ok(())
        })();
        if installed.is_err() {
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_dir_all(&destination);
        }
        installed.map(|()| id)
    }

    pub fn load_installed(
        &self,
        manager: &PluginManager,
        diagnostics: Option<DiagnosticStore>,
    ) -> PluginLoadReport {
        let mut report = PluginLoadReport::default();
        let Ok(ids) = self.discover() else {
            report.failed.push("plugin_directory".into());
            return report;
        };
        for id in ids {
            if manager
                .records()
                .iter()
                .any(|record| record.manifest.id == id)
            {
                report.loaded.push(id);
                continue;
            }
            let loaded = self
                .read_installed(&id)
                .and_then(|(manifest, grants, wasm)| {
                    manager.register_wasm(manifest, grants, &wasm, diagnostics.clone())
                });
            match loaded {
                Ok(()) => report.loaded.push(id),
                Err(_) => report.failed.push(id),
            }
        }
        report
    }

    pub fn remove(&self, id: &str) -> FoundationResult<()> {
        crate::plugins::validate_id(id)?;
        let directory = self.root.join(id);
        let metadata = fs::symlink_metadata(&directory).map_err(|error| {
            FoundationError::Plugin(format!("could not inspect installed plugin: {error}"))
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(FoundationError::Plugin(
                "plugin removal requires a regular package directory".into(),
            ));
        }
        fs::remove_dir_all(directory)
            .map_err(|error| FoundationError::Plugin(format!("could not remove plugin: {error}")))
    }

    fn read_installed(
        &self,
        id: &str,
    ) -> FoundationResult<(PluginManifest, BTreeSet<PluginPermission>, Vec<u8>)> {
        crate::plugins::validate_id(id)?;
        let directory = self.root.join(id);
        let metadata = fs::symlink_metadata(&directory)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(FoundationError::Plugin(
                "installed plugin directory is not a regular directory".into(),
            ));
        }
        let manifest_bytes =
            read_bounded_regular_file(&directory.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)?;
        let wasm = read_bounded_regular_file(&directory.join(MODULE_FILE), MAX_MODULE_BYTES)?;
        let grants_bytes =
            read_bounded_regular_file(&directory.join(GRANTS_FILE), MAX_MANIFEST_BYTES)?;
        let manifest: PluginManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|_| FoundationError::Plugin("installed plugin manifest is invalid".into()))?;
        validate_manifest(&manifest)?;
        if manifest.id != id {
            return Err(FoundationError::Plugin(
                "installed plugin identity does not match its directory".into(),
            ));
        }
        let grants: BTreeSet<PluginPermission> =
            serde_json::from_slice(&grants_bytes).map_err(|_| {
                FoundationError::Plugin("installed permission record is invalid".into())
            })?;
        if !grants.is_subset(&manifest.requested_permissions) {
            return Err(FoundationError::Plugin(
                "installed permissions exceed the manifest request".into(),
            ));
        }
        Ok((manifest, grants, wasm))
    }
}

fn read_bounded_regular_file(path: &Path, limit: u64) -> FoundationResult<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        FoundationError::Plugin(format!("could not inspect plugin package file: {error}"))
    })?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return Err(FoundationError::Plugin(
            "plugin package contains a non-regular or oversized file".into(),
        ));
    }
    fs::read(path).map_err(|error| {
        FoundationError::Plugin(format!("could not read plugin package file: {error}"))
    })
}

fn write_new_file(path: &Path, contents: &[u8]) -> FoundationResult<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            FoundationError::Plugin(format!("could not write plugin package: {error}"))
        })?;
    file.write_all(contents)
        .and_then(|()| file.sync_all())
        .map_err(|error| {
            FoundationError::Plugin(format!("could not persist plugin package: {error}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFECYCLE_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x03, 0x02, 0x00, 0x00, 0x07, 0x1e, 0x02, 0x0c, b'p', b'l', b'u', b'g', b'i', b'n', b'_',
        b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0b, b'p', b'l', b'u', b'g', b'i', b'n', b'_',
        b's', b't', b'o', b'p', 0x00, 0x01, 0x0a, 0x07, 0x02, 0x02, 0x00, 0x0b, 0x02, 0x00, 0x0b,
    ];

    fn manifest() -> PluginManifest {
        PluginManifest {
            id: "package-test".into(),
            name: "Package test".into(),
            version: "1.0.0".into(),
            api_version: 1,
            requested_permissions: BTreeSet::new(),
        }
    }

    fn temp_root(suffix: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "arcticstrap-plugin-store-{suffix}-{}-{stamp}",
            std::process::id()
        ))
    }

    #[test]
    fn package_install_discovery_and_reload_are_sandboxed_and_persistent() {
        let root = temp_root("install");
        let source = root.join("source");
        let managed = root.join("managed");
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join(MANIFEST_FILE),
            serde_json::to_vec(&manifest()).unwrap(),
        )
        .unwrap();
        fs::write(source.join(MODULE_FILE), LIFECYCLE_MODULE).unwrap();

        let store = PluginPackageStore::new(&managed);
        let manager = PluginManager::default();
        let installed = store
            .install_from_directory(&source, BTreeSet::new(), &manager, None)
            .unwrap();
        assert_eq!(installed, "package-test");
        assert_eq!(store.discover().unwrap(), vec!["package-test"]);
        manager.enable(&installed).unwrap();
        manager.disable(&installed).unwrap();

        let reloaded = PluginManager::default();
        let report = store.load_installed(&reloaded, None);
        assert_eq!(report.loaded, vec!["package-test"]);
        assert!(report.failed.is_empty());
        assert_eq!(reloaded.records()[0].state, crate::PluginState::Registered);
        reloaded.enable("package-test").unwrap();
        reloaded.disable("package-test").unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn package_install_rejects_symlinked_module() {
        use std::os::unix::fs::symlink;

        let root = temp_root("symlink");
        let source = root.join("source");
        let managed = root.join("managed");
        fs::create_dir_all(&source).unwrap();
        let outside = root.join("outside.wasm");
        fs::write(&outside, LIFECYCLE_MODULE).unwrap();
        symlink(&outside, source.join(MODULE_FILE)).unwrap();
        fs::write(
            source.join(MANIFEST_FILE),
            serde_json::to_vec(&manifest()).unwrap(),
        )
        .unwrap();

        let store = PluginPackageStore::new(managed);
        assert!(store
            .install_from_directory(&source, BTreeSet::new(), &PluginManager::default(), None)
            .is_err());
        let _ = fs::remove_dir_all(root);
    }
}
