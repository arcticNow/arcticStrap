use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::{
    AccessibilityPreferences, FoundationError, FoundationResult, LocalePreference,
    QualityPreferences,
};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplicationConfig {
    pub schema_version: u32,
    pub telemetry_enabled: bool,
    pub portable_mode: bool,
    pub roblox_oauth_client_id: String,
    pub roblox_oauth_redirect_uri: String,
    pub discord_application_id: String,
    pub locale: LocalePreference,
    pub accessibility: AccessibilityPreferences,
    pub quality: QualityPreferences,
}

impl ApplicationConfig {
    pub fn validated(mut self) -> FoundationResult<Self> {
        if self.schema_version != CONFIG_SCHEMA_VERSION {
            return Err(FoundationError::Configuration(format!(
                "unsupported configuration schema {}",
                self.schema_version
            )));
        }
        if self.roblox_oauth_client_id.len() > 256
            || self.roblox_oauth_client_id.chars().any(char::is_control)
            || self.roblox_oauth_redirect_uri.len() > 2048
            || self.roblox_oauth_redirect_uri.chars().any(char::is_control)
            || (!self.discord_application_id.is_empty()
                && (self.discord_application_id.len() > 20
                    || !self
                        .discord_application_id
                        .bytes()
                        .all(|byte| byte.is_ascii_digit())))
        {
            return Err(FoundationError::Configuration(
                "OAuth or Discord application settings are invalid".into(),
            ));
        }

        self.locale.locale = self.locale.normalized();
        self.accessibility = self.accessibility.validated();
        Ok(self)
    }
}

impl Default for ApplicationConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            telemetry_enabled: false,
            portable_mode: false,
            roblox_oauth_client_id: String::new(),
            roblox_oauth_redirect_uri: "http://127.0.0.1:43829/callback".into(),
            discord_application_id: String::new(),
            locale: LocalePreference::default(),
            accessibility: AccessibilityPreferences::default(),
            quality: QualityPreferences::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl ConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn default_path() -> FoundationResult<Self> {
        let standard = Self::standard_path()?;
        let portable = Self::portable_path()?;
        Self::resolve_storage_mode(standard, portable)
    }

    pub fn standard_path() -> FoundationResult<Self> {
        let base = dirs::config_dir().ok_or_else(|| {
            FoundationError::Configuration("could not determine OS configuration directory".into())
        })?;
        Ok(Self::new(base.join("arcticStrap").join("config.json")))
    }

    pub fn portable_path() -> FoundationResult<Self> {
        let executable_directory = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .ok_or_else(|| {
                FoundationError::Configuration("could not determine executable directory".into())
            })?;
        let application_directory = if executable_directory
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == "versions")
        {
            executable_directory
                .parent()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or(executable_directory.clone())
        } else {
            executable_directory
        };
        Ok(Self::new(
            application_directory
                .join("arcticStrap-data")
                .join("config.json"),
        ))
    }

    fn resolve_storage_mode(standard: Self, portable: Self) -> FoundationResult<Self> {
        let standard_config = standard.load()?;
        let portable_config = portable
            .path
            .exists()
            .then(|| portable.load())
            .transpose()?;
        if portable_config
            .as_ref()
            .is_some_and(|config| config.portable_mode)
        {
            merge_storage_tree(&standard.path, &portable.path)?;
            return Ok(portable);
        }
        if standard_config.portable_mode {
            merge_storage_tree(&standard.path, &portable.path)?;
            portable.save(&standard_config)?;
            return Ok(portable);
        }
        if let Some(config) = portable_config.filter(|config| !config.portable_mode) {
            if !standard.path.exists() {
                standard.save(&config)?;
            }
            merge_storage_tree(&portable.path, &standard.path)?;
            return Ok(standard);
        }
        Ok(standard)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> FoundationResult<ApplicationConfig> {
        let _guard = self
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let primary_error = match fs::read(&self.path) {
            Ok(data) => match serde_json::from_slice::<ApplicationConfig>(&data) {
                Ok(config) => match config.validated() {
                    Ok(config) => return Ok(config),
                    Err(error) => Some(error),
                },
                Err(error) => Some(FoundationError::Configuration(format!(
                    "could not parse {}: {error}",
                    self.path.display()
                ))),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => Some(FoundationError::Configuration(format!(
                "could not read {}: {error}",
                self.path.display()
            ))),
        };

        let backup = self.path.with_extension("json.bak");
        match fs::read(&backup) {
            Ok(data) => match serde_json::from_slice::<ApplicationConfig>(&data) {
                Ok(config) => match config.validated() {
                    Ok(config) => {
                        if let Ok(normalized) = serde_json::to_vec_pretty(&config) {
                            let _ = fs::write(&self.path, normalized);
                        }
                        Ok(config)
                    }
                    Err(error) => Err(error),
                },
                Err(error) => Err(FoundationError::Configuration(format!(
                    "could not parse backup {}: {error}",
                    backup.display()
                ))),
            },
            Err(_) => match primary_error {
                Some(error) => Err(error),
                None => Ok(ApplicationConfig::default()),
            },
        }
    }

    pub fn save(&self, config: &ApplicationConfig) -> FoundationResult<()> {
        let config = config.clone().validated()?;
        let _guard = self
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if config.schema_version != CONFIG_SCHEMA_VERSION {
            return Err(FoundationError::Configuration(format!(
                "cannot save unsupported configuration schema {}",
                config.schema_version
            )));
        }

        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| {
                FoundationError::Configuration(format!(
                    "could not create {}: {error}",
                    parent.display()
                ))
            })?;
        }

        let data = serde_json::to_vec_pretty(&config).map_err(|error| {
            FoundationError::Configuration(format!("could not serialize configuration: {error}"))
        })?;

        let temporary = self.path.with_extension("json.tmp");
        let backup = self.path.with_extension("json.bak");

        if backup.exists() {
            fs::remove_file(&backup).map_err(|error| {
                FoundationError::Configuration(format!(
                    "could not clear stale backup {}: {error}",
                    backup.display()
                ))
            })?;
        }

        if self.path.exists() {
            fs::rename(&self.path, &backup).map_err(|error| {
                FoundationError::Configuration(format!(
                    "could not back up {}: {error}",
                    self.path.display()
                ))
            })?;
        }

        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&temporary)?;
            file.write_all(&data)?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary);
            if backup.exists() {
                let _ = fs::rename(&backup, &self.path);
            }
            return Err(FoundationError::Configuration(format!(
                "could not write {}: {error}",
                temporary.display()
            )));
        }

        if let Err(error) = fs::rename(&temporary, &self.path) {
            let _ = fs::remove_file(&temporary);
            if backup.exists() {
                let _ = fs::rename(&backup, &self.path);
            }
            return Err(FoundationError::Configuration(format!(
                "could not replace {}: {error}",
                self.path.display()
            )));
        }

        if backup.exists() {
            let _ = fs::remove_file(&backup);
        }

        Ok(())
    }
}

fn merge_storage_tree(source_config: &Path, destination_config: &Path) -> FoundationResult<()> {
    let Some(source) = source_config.parent() else {
        return Ok(());
    };
    let Some(destination) = destination_config.parent() else {
        return Ok(());
    };
    if source == destination {
        return Ok(());
    }
    merge_directory(source, destination)
}

fn merge_directory(source: &Path, destination: &Path) -> FoundationResult<()> {
    validate_directory_path(source, true)?;
    validate_directory_path(destination, false)?;
    let entries = match fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(FoundationError::Configuration(error.to_string())),
    };
    if destination.exists() {
        let metadata = fs::symlink_metadata(destination)
            .map_err(|error| FoundationError::Configuration(error.to_string()))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(FoundationError::Configuration(
                "storage migration destination is not a regular directory".into(),
            ));
        }
    } else {
        fs::create_dir_all(destination)
            .map_err(|error| FoundationError::Configuration(error.to_string()))?;
    }

    for entry in entries {
        let entry = entry.map_err(|error| FoundationError::Configuration(error.to_string()))?;
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path)
            .map_err(|error| FoundationError::Configuration(error.to_string()))?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        let destination_path = destination.join(entry.file_name());
        if metadata.is_dir() {
            merge_directory(&source_path, &destination_path)?;
        } else if metadata.is_file() && !destination_path.exists() {
            fs::copy(source_path, destination_path)
                .map_err(|error| FoundationError::Configuration(error.to_string()))?;
        }
    }
    Ok(())
}

fn validate_directory_path(path: &Path, must_exist: bool) -> FoundationResult<()> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(FoundationError::Configuration(
                    "storage migration refuses symlinked directories".into(),
                ));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(FoundationError::Configuration(
                    "storage migration path contains a non-directory".into(),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !must_exist => break,
            Err(error) => {
                return Err(FoundationError::Configuration(format!(
                    "could not inspect storage migration path: {error}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_private_and_schema_one() {
        let config = ApplicationConfig::default();
        assert_eq!(config.schema_version, 1);
        assert!(!config.telemetry_enabled);
        assert!(!config.portable_mode);
        assert_eq!(config.locale.locale, "en-US");
        assert_eq!(config.accessibility.text_scale_percent, 100);
        assert!(config.quality.notifications_enabled);
    }

    #[test]
    fn missing_config_returns_default() {
        let directory =
            std::env::temp_dir().join(format!("arcticstrap-config-test-{}", std::process::id()));
        let store = ConfigStore::new(directory.join("missing.json"));
        let config = store.load().unwrap();
        assert_eq!(config, ApplicationConfig::default());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn config_round_trip_and_schema_validation() {
        let directory =
            std::env::temp_dir().join(format!("arcticstrap-config-test-{}", std::process::id()));
        let store = ConfigStore::new(directory.join("config.json"));
        let config = ApplicationConfig {
            telemetry_enabled: true,
            portable_mode: true,
            ..ApplicationConfig::default()
        };

        store.save(&config).unwrap();
        assert_eq!(store.load().unwrap(), config);

        let updated = ApplicationConfig {
            telemetry_enabled: false,
            portable_mode: false,
            ..ApplicationConfig::default()
        };
        store.save(&updated).unwrap();
        assert_eq!(store.load().unwrap(), updated);

        let unsupported = ApplicationConfig {
            schema_version: 99,
            ..ApplicationConfig::default()
        };
        assert!(store.save(&unsupported).is_err());

        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn invalid_json_is_reported() {
        let directory =
            std::env::temp_dir().join(format!("arcticstrap-config-invalid-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("config.json");
        fs::write(&path, "not json").unwrap();
        assert!(ConfigStore::new(path).load().is_err());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn corrupt_primary_falls_back_to_valid_backup() {
        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-config-recovery-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let store = ConfigStore::new(directory.join("config.json"));

        let valid = ApplicationConfig {
            telemetry_enabled: true,
            portable_mode: true,
            ..ApplicationConfig::default()
        };
        fs::write(
            directory.join("config.json.bak"),
            serde_json::to_vec(&valid).unwrap(),
        )
        .unwrap();
        fs::write(directory.join("config.json"), "not json").unwrap();

        assert_eq!(store.load().unwrap(), valid);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn unsupported_primary_falls_back_to_valid_backup() {
        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-config-schema-recovery-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let store = ConfigStore::new(directory.join("config.json"));

        let valid = ApplicationConfig::default();
        fs::write(
            directory.join("config.json.bak"),
            serde_json::to_vec(&valid).unwrap(),
        )
        .unwrap();
        let unsupported = ApplicationConfig {
            schema_version: 99,
            ..ApplicationConfig::default()
        };
        fs::write(
            directory.join("config.json"),
            serde_json::to_vec(&unsupported).unwrap(),
        )
        .unwrap();

        assert_eq!(store.load().unwrap(), valid);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn missing_primary_falls_back_to_valid_backup() {
        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-config-missing-primary-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let store = ConfigStore::new(directory.join("config.json"));

        let valid = ApplicationConfig {
            telemetry_enabled: true,
            portable_mode: true,
            ..ApplicationConfig::default()
        };
        fs::write(
            directory.join("config.json.bak"),
            serde_json::to_vec(&valid).unwrap(),
        )
        .unwrap();

        assert_eq!(store.load().unwrap(), valid);
        assert!(directory.join("config.json").exists());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn enabling_portable_mode_migrates_config_without_deleting_original() {
        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-portable-enable-{}",
            std::process::id()
        ));
        let standard_path = directory.join("standard").join("config.json");
        let portable_path = directory.join("portable").join("config.json");
        let standard = ConfigStore::new(&standard_path);
        let portable = ConfigStore::new(&portable_path);
        let config = ApplicationConfig {
            portable_mode: true,
            telemetry_enabled: true,
            ..ApplicationConfig::default()
        };
        standard.save(&config).unwrap();
        let account_data = standard_path.parent().unwrap().join("accounts.json");
        fs::write(&account_data, b"account metadata").unwrap();
        let portable_root = portable_path.parent().unwrap();
        fs::create_dir_all(portable_root).unwrap();
        fs::write(
            portable_root.join("accounts.json"),
            b"existing portable data",
        )
        .unwrap();

        let selected = ConfigStore::resolve_storage_mode(standard, portable).unwrap();

        assert_eq!(selected.path(), portable_path);
        assert_eq!(selected.load().unwrap(), config);
        assert_eq!(
            fs::read(portable_root.join("accounts.json")).unwrap(),
            b"existing portable data"
        );
        assert_eq!(fs::read(account_data).unwrap(), b"account metadata");
        assert!(standard_path.exists());
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn disabling_portable_mode_migrates_config_back_without_deleting_copy() {
        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-portable-disable-{}",
            std::process::id()
        ));
        let standard_path = directory.join("standard").join("config.json");
        let portable_path = directory.join("portable").join("config.json");
        let standard = ConfigStore::new(&standard_path);
        let portable = ConfigStore::new(&portable_path);
        let config = ApplicationConfig {
            portable_mode: false,
            telemetry_enabled: true,
            ..ApplicationConfig::default()
        };
        portable.save(&config).unwrap();
        let portable_asset = portable_path
            .parent()
            .unwrap()
            .join("customization")
            .join("asset.png");
        fs::create_dir_all(portable_asset.parent().unwrap()).unwrap();
        fs::write(&portable_asset, b"asset data").unwrap();

        let selected = ConfigStore::resolve_storage_mode(standard, portable).unwrap();

        assert_eq!(selected.path(), standard_path);
        assert_eq!(selected.load().unwrap(), config);
        assert!(portable_path.exists());
        assert_eq!(
            fs::read(
                standard_path
                    .parent()
                    .unwrap()
                    .join("customization/asset.png")
            )
            .unwrap(),
            b"asset data"
        );
        assert_eq!(fs::read(portable_asset).unwrap(), b"asset data");
        let _ = fs::remove_dir_all(directory);
    }

    #[cfg(unix)]
    #[test]
    fn storage_migration_does_not_follow_symlinks() {
        use std::os::unix::fs::symlink;

        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-portable-symlink-{}",
            std::process::id()
        ));
        let source = directory.join("source");
        let destination = directory.join("destination");
        let outside = directory.join("outside");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret"), b"secret").unwrap();
        symlink(&outside, source.join("linked")).unwrap();

        merge_directory(&source, &destination).unwrap();

        assert!(!destination.join("linked").exists());
        assert_eq!(fs::read(outside.join("secret")).unwrap(), b"secret");
        let _ = fs::remove_dir_all(directory);
    }

    #[cfg(unix)]
    #[test]
    fn storage_migration_rejects_symlinked_root() {
        use std::os::unix::fs::symlink;

        let directory = std::env::temp_dir().join(format!(
            "arcticstrap-portable-root-symlink-{}",
            std::process::id()
        ));
        let actual = directory.join("actual");
        let linked = directory.join("linked");
        let destination = directory.join("destination");
        fs::create_dir_all(&actual).unwrap();
        symlink(&actual, &linked).unwrap();

        assert!(merge_directory(&linked, &destination).is_err());
        assert!(!destination.exists());
        let _ = fs::remove_dir_all(directory);
    }
}
