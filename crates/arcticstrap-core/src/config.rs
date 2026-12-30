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
        let base = dirs::config_dir().ok_or_else(|| {
            FoundationError::Configuration("could not determine OS configuration directory".into())
        })?;
        Ok(Self::new(base.join("arcticStrap").join("config.json")))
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
}
