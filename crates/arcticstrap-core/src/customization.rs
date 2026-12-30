use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{FoundationError, FoundationResult};

const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Dark
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceProfile {
    pub name: String,
    pub theme: ThemeMode,
    pub accent_hex: String,
    pub asset_ids: BTreeMap<String, String>,
}

impl Default for AppearanceProfile {
    fn default() -> Self {
        Self {
            name: "default".into(),
            theme: ThemeMode::Dark,
            accent_hex: "#78A6FF".into(),
            asset_ids: BTreeMap::new(),
        }
    }
}

impl AppearanceProfile {
    fn validate(&self) -> FoundationResult<()> {
        validate_name(&self.name)?;
        if self.accent_hex.len() != 7
            || !self.accent_hex.starts_with('#')
            || !self.accent_hex[1..]
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(FoundationError::Customization(
                "accent must be #RRGGBB".into(),
            ));
        }
        for (slot, asset_id) in &self.asset_ids {
            validate_name(slot)?;
            validate_asset_id(asset_id)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedAsset {
    pub id: String,
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
}

pub struct CustomizationStore {
    root: PathBuf,
    write_lock: Arc<Mutex<()>>,
}

impl CustomizationStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn profile_names(&self) -> FoundationResult<Vec<String>> {
        let directory = self.root.join("profiles");
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json")
                && fs::symlink_metadata(&path)?.file_type().is_file()
            {
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if validate_name(&name).is_ok() {
                    names.push(name);
                }
            }
        }
        names.sort();
        Ok(names)
    }

    pub fn load_profile(&self, name: &str) -> FoundationResult<AppearanceProfile> {
        validate_name(name)?;
        let path = self.profile_path(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(primary) => {
                let backup = path.with_extension("json.bak");
                let bytes = fs::read(&backup).map_err(|_| {
                    FoundationError::Customization(format!(
                        "could not read appearance profile: {primary}"
                    ))
                })?;
                let profile: AppearanceProfile = serde_json::from_slice(&bytes)?;
                profile.validate()?;
                if profile.name != name {
                    return Err(FoundationError::Customization(
                        "backup profile name does not match its file".into(),
                    ));
                }
                restore_backup(&backup, &path)?;
                return Ok(profile);
            }
        };
        let profile: AppearanceProfile = match serde_json::from_slice(&bytes) {
            Ok(profile) => profile,
            Err(primary) => {
                let backup = path.with_extension("json.bak");
                let bytes = fs::read(&backup).map_err(|_| {
                    FoundationError::Customization(format!(
                        "could not parse appearance profile: {primary}"
                    ))
                })?;
                let profile: AppearanceProfile = serde_json::from_slice(&bytes)?;
                profile.validate()?;
                if profile.name != name {
                    return Err(FoundationError::Customization(
                        "backup profile name does not match its file".into(),
                    ));
                }
                restore_backup(&backup, &path)?;
                return Ok(profile);
            }
        };
        profile.validate()?;
        if profile.name != name {
            return Err(FoundationError::Customization(
                "profile name does not match its file".into(),
            ));
        }
        Ok(profile)
    }

    pub fn save_profile(&self, profile: &AppearanceProfile) -> FoundationResult<()> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        profile.validate()?;
        let path = self.profile_path(&profile.name);
        let bytes = serde_json::to_vec_pretty(profile)?;
        atomic_write(&path, &bytes)
    }

    pub fn import_profile(&self, bytes: &[u8]) -> FoundationResult<AppearanceProfile> {
        let profile: AppearanceProfile = serde_json::from_slice(bytes)?;
        profile.validate()?;
        self.save_profile(&profile)?;
        Ok(profile)
    }

    pub fn export_profile(&self, name: &str) -> FoundationResult<Vec<u8>> {
        Ok(serde_json::to_vec_pretty(&self.load_profile(name)?)?)
    }

    pub fn reset_profile(&self, name: &str) -> FoundationResult<()> {
        validate_name(name)?;
        self.save_profile(&AppearanceProfile {
            name: name.to_owned(),
            ..AppearanceProfile::default()
        })
    }

    pub fn remove_profile(&self, name: &str) -> FoundationResult<()> {
        validate_name(name)?;
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let path = self.profile_path(name);
        if !path.exists() {
            return Err(FoundationError::Customization(
                "appearance profile was not found".into(),
            ));
        }
        let backup = path.with_extension("json.bak");
        if backup.exists() {
            fs::remove_file(backup)?;
        }
        fs::remove_file(path)?;
        Ok(())
    }

    pub fn import_asset(&self, source: &Path) -> FoundationResult<ManagedAsset> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let metadata = fs::symlink_metadata(source)?;
        if !metadata.file_type().is_file()
            || metadata.len() == 0
            || metadata.len() > MAX_ASSET_BYTES
        {
            return Err(FoundationError::Customization(
                "asset must be a regular file between 1 byte and 32 MiB".into(),
            ));
        }
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            return Err(FoundationError::Customization(
                "asset file type is not supported".into(),
            ));
        }
        let bytes = fs::read(source)?;
        if bytes.len() as u64 != metadata.len() || bytes.len() as u64 > MAX_ASSET_BYTES {
            return Err(FoundationError::Customization(
                "asset changed while being imported".into(),
            ));
        }
        validate_asset_content(&extension, &bytes)?;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let id = format!("{digest}.{extension}");
        let path = self.root.join("assets").join(&id);
        if path.exists() {
            let existing = fs::read(&path)?;
            if existing != bytes {
                return Err(FoundationError::Customization(
                    "managed asset digest collision".into(),
                ));
            }
        } else {
            atomic_write(&path, &bytes)?;
        }
        Ok(ManagedAsset {
            id,
            path,
            sha256: digest,
            bytes: metadata.len(),
        })
    }

    pub fn resolve_asset(&self, id: &str) -> FoundationResult<ManagedAsset> {
        validate_asset_id(id)?;
        let path = self.root.join("assets").join(id);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.file_type().is_file()
            || metadata.len() == 0
            || metadata.len() > MAX_ASSET_BYTES
        {
            return Err(FoundationError::Customization(
                "managed asset is not a safe regular file".into(),
            ));
        }
        let bytes = fs::read(&path)?;
        let (digest, extension) = id
            .split_once('.')
            .ok_or_else(|| FoundationError::Customization("invalid managed asset ID".into()))?;
        if format!("{:x}", Sha256::digest(&bytes)) != digest {
            return Err(FoundationError::Customization(
                "managed asset integrity check failed".into(),
            ));
        }
        validate_asset_content(extension, &bytes)?;
        Ok(ManagedAsset {
            id: id.to_owned(),
            path,
            sha256: digest.to_owned(),
            bytes: metadata.len(),
        })
    }

    pub fn remove_asset(&self, id: &str) -> FoundationResult<()> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let asset = self.resolve_asset(id)?;
        for profile_name in self.profile_names()? {
            if self
                .load_profile(&profile_name)?
                .asset_ids
                .values()
                .any(|value| value == id)
            {
                return Err(FoundationError::Customization(
                    "asset is referenced by an appearance profile".into(),
                ));
            }
        }
        fs::remove_file(asset.path)?;
        Ok(())
    }

    pub fn export_asset(&self, id: &str, destination: &Path) -> FoundationResult<()> {
        let asset = self.resolve_asset(id)?;
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty());
        if let Some(parent) = parent {
            fs::create_dir_all(parent)?;
        }
        let bytes = fs::read(asset.path)?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        if let Err(error) = output.write_all(&bytes).and_then(|_| output.sync_all()) {
            drop(output);
            let _ = fs::remove_file(destination);
            return Err(error.into());
        }
        Ok(())
    }

    fn profile_path(&self, name: &str) -> PathBuf {
        self.root.join("profiles").join(format!("{name}.json"))
    }
}

fn validate_name(name: &str) -> FoundationResult<()> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(FoundationError::Customization(
            "name may contain only ASCII letters, digits, hyphens, and underscores".into(),
        ));
    }
    Ok(())
}

fn validate_asset_id(id: &str) -> FoundationResult<()> {
    let path = Path::new(id);
    if id.len() > 80
        || path.components().count() != 1
        || !matches!(path.components().next(), Some(Component::Normal(_)))
        || id
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':'))
    {
        return Err(FoundationError::Customization("asset ID is invalid".into()));
    }
    let (digest, extension) = id
        .split_once('.')
        .ok_or_else(|| FoundationError::Customization("asset ID is invalid".into()))?;
    if digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !matches!(extension, "png" | "jpg" | "jpeg" | "webp")
    {
        return Err(FoundationError::Customization("asset ID is invalid".into()));
    }
    Ok(())
}

fn validate_asset_content(extension: &str, bytes: &[u8]) -> FoundationResult<()> {
    let valid = match extension {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "webp" => bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(FoundationError::Customization(
            "asset content does not match its supported file type or contains unsafe SVG markup"
                .into(),
        ))
    }
}

fn restore_backup(backup: &Path, path: &Path) -> FoundationResult<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::copy(backup, path)?;
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> FoundationResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| FoundationError::Customization("path has no parent".into()))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("tmp");
    let backup = path.with_extension("json.bak");
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    if path.exists() {
        if backup.exists() {
            fs::remove_file(&backup)?;
        }
        fs::rename(path, &backup)?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("arcticstrap-custom-{tag}-{}", std::process::id()))
    }

    #[test]
    fn appearance_profiles_validate_and_round_trip() {
        let root = root("profiles");
        let store = CustomizationStore::new(&root);
        let profile = AppearanceProfile {
            name: "night_mode".into(),
            accent_hex: "#12aBef".into(),
            ..AppearanceProfile::default()
        };
        store.save_profile(&profile).unwrap();
        assert_eq!(store.load_profile("night_mode").unwrap(), profile);
        assert!(store.import_profile(br#"{"name":"../escape"}"#).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn assets_are_content_checked_and_integrity_checked() {
        let root = root("assets");
        fs::create_dir_all(&root).unwrap();
        let input = root.join("input.png");
        fs::write(&input, b"\x89PNG\r\n\x1a\nrest").unwrap();
        let store = CustomizationStore::new(root.join("managed"));
        let asset = store.import_asset(&input).unwrap();
        assert_eq!(store.resolve_asset(&asset.id).unwrap(), asset);
        let exported = root.join("exported.png");
        store.export_asset(&asset.id, &exported).unwrap();
        assert_eq!(fs::read(&exported).unwrap(), b"\x89PNG\r\n\x1a\nrest");
        assert!(store.export_asset(&asset.id, &exported).is_err());
        fs::write(&asset.path, b"tampered").unwrap();
        assert!(store.resolve_asset(&asset.id).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn svg_is_not_accepted_without_a_real_sanitizer() {
        assert!(validate_asset_content("svg", b"<svg></svg>").is_err());
    }
}
