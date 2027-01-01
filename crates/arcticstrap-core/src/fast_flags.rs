use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Ane, FoundationError, FoundationResult};

const OFFICIAL_ALLOWLIST_URL: &str =
    "https://clientsettingscdn.roblox.com/v2/settings/application/PCDesktopClient";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FlagValueKind {
    Boolean,
    Integer,
    String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagVerification {
    VerifiedSupported,
    Unverified,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagStatus {
    pub name: String,
    pub verification: FlagVerification,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FastFlagProfile {
    name: String,
    #[serde(default)]
    flags: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default)]
pub struct FastFlagCatalog {
    supported: HashSet<String>,
    conflict_groups: HashMap<String, String>,
}

impl FastFlagCatalog {
    pub fn from_names(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            supported: names
                .into_iter()
                .filter(|name| validate_flag_name(name).is_ok())
                .collect(),
            conflict_groups: HashMap::new(),
        }
    }

    /// Refreshes the current Roblox Player allowlist. Roblox may change this
    /// allowlist; failures are returned so callers do not silently call a stale
    /// catalog current.
    pub async fn refresh_official(ane: &Ane) -> FoundationResult<Self> {
        let response = ane.get(OFFICIAL_ALLOWLIST_URL).await?;
        let settings: Value = serde_json::from_slice(&response.bytes).map_err(|error| {
            FoundationError::FastFlag(format!(
                "Roblox allowlist response was invalid JSON: {error}"
            ))
        })?;
        let raw = settings
            .get("DFStringAllowedPublicFlags")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                FoundationError::FastFlag(
                    "Roblox response did not contain DFStringAllowedPublicFlags".into(),
                )
            })?;
        let names: Vec<String> = match serde_json::from_str::<Value>(raw) {
            Ok(Value::Array(values)) => values
                .into_iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect(),
            Ok(Value::Object(values)) => values.into_iter().map(|(name, _)| name).collect(),
            _ => raw
                .split(',')
                .map(|name| name.trim().trim_matches('"'))
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        if names.is_empty() {
            return Err(FoundationError::FastFlag(
                "Roblox returned an empty Fast Flag allowlist".into(),
            ));
        }
        Ok(Self::from_names(names))
    }

    pub fn mark_incompatible(&mut self, flag: impl Into<String>, group: impl Into<String>) {
        self.conflict_groups.insert(flag.into(), group.into());
    }

    pub fn supports(&self, name: &str) -> bool {
        self.supported.contains(name)
    }

    pub fn supported_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self.supported.iter().cloned().collect();
        names.sort();
        names
    }
}

pub struct FastFlagStore {
    root: PathBuf,
    catalog: FastFlagCatalog,
    active_profile: String,
}

impl FastFlagStore {
    pub fn new(root: impl Into<PathBuf>, catalog: FastFlagCatalog) -> Self {
        Self {
            root: root.into(),
            catalog,
            active_profile: "default".to_owned(),
        }
    }

    pub fn catalog(&self) -> &FastFlagCatalog {
        &self.catalog
    }

    pub fn replace_catalog(&mut self, catalog: FastFlagCatalog) {
        self.catalog = catalog;
    }

    pub fn active_profile(&self) -> &str {
        &self.active_profile
    }

    pub fn restore_active_profile(&mut self) -> FoundationResult<()> {
        let path = self.root.join("active-profile.json");
        let backup = path.with_extension("json.bak");
        let primary = fs::read(&path);
        let (name, restore_backup) = match primary {
            Ok(bytes) => match parse_active_profile(&bytes) {
                Ok(name) => (name, false),
                Err(primary_error) => {
                    let backup_bytes = fs::read(&backup).map_err(|_| primary_error)?;
                    (parse_active_profile(&backup_bytes)?, true)
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => match fs::read(&backup) {
                Ok(bytes) => (parse_active_profile(&bytes)?, true),
                Err(backup_error) if backup_error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(())
                }
                Err(error) => {
                    return Err(FoundationError::FastFlag(format!(
                        "could not read active profile backup: {error}"
                    )))
                }
            },
            Err(error) => {
                return Err(FoundationError::FastFlag(format!(
                    "could not read active profile: {error}"
                )))
            }
        };
        if restore_backup {
            fs::copy(&backup, &path).map_err(|error| {
                FoundationError::FastFlag(format!(
                    "could not restore active profile backup: {error}"
                ))
            })?;
        }
        let profile_path = self.profile_path(&name);
        if !profile_path.exists() && !profile_path.with_extension("json.bak").exists() {
            self.active_profile = "default".to_owned();
            self.persist_active_profile()?;
            return Ok(());
        }
        self.load_profile(&name)?;
        self.active_profile = name;
        Ok(())
    }

    pub fn profiles(&self) -> FoundationResult<Vec<String>> {
        let directory = self.root.join("profiles");
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(FoundationError::FastFlag(format!(
                    "could not inspect Fast Flag profiles: {error}"
                )))
            }
        };
        let mut profiles = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                FoundationError::FastFlag(format!("could not inspect Fast Flag profile: {error}"))
            })?;
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            if !fs::symlink_metadata(&path)
                .map_err(|error| {
                    FoundationError::FastFlag(format!(
                        "could not inspect Fast Flag profile: {error}"
                    ))
                })?
                .file_type()
                .is_file()
            {
                continue;
            }
            let data = fs::read(&path).map_err(|error| {
                FoundationError::FastFlag(format!("could not read Fast Flag profile: {error}"))
            })?;
            let profile: FastFlagProfile = serde_json::from_slice(&data).map_err(|error| {
                FoundationError::FastFlag(format!("could not parse Fast Flag profile: {error}"))
            })?;
            let file_name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .ok_or_else(|| FoundationError::FastFlag("profile file name is invalid".into()))?;
            validate_profile_identity(&profile, file_name)?;
            profiles.push(file_name.to_owned());
        }
        profiles.sort();
        Ok(profiles)
    }

    pub fn create_profile(&mut self, name: &str) -> FoundationResult<()> {
        validate_profile_name(name)?;
        let path = self.profile_path(name);
        if path.exists() {
            return Err(FoundationError::FastFlag("profile already exists".into()));
        }
        self.save_profile(&FastFlagProfile {
            name: name.to_owned(),
            flags: BTreeMap::new(),
        })?;
        self.active_profile = name.to_owned();
        Ok(())
    }

    pub fn select_profile(&mut self, name: &str) -> FoundationResult<()> {
        let _ = self.load_profile(name)?;
        let previous = self.active_profile.clone();
        self.active_profile = name.to_owned();
        if let Err(error) = self.persist_active_profile() {
            self.active_profile = previous;
            return Err(error);
        }
        Ok(())
    }

    pub fn set_flag(
        &self,
        name: &str,
        value: Value,
        allow_unverified: bool,
    ) -> FoundationResult<FlagStatus> {
        validate_flag_name(name)?;
        let supported = self.catalog.supports(name);
        if !supported && !allow_unverified {
            return Err(FoundationError::FastFlag(format!(
                "{name} is not in the current verified Roblox allowlist"
            )));
        }
        validate_value(name, &value)?;
        let mut profile = self.load_profile(&self.active_profile)?;
        profile.flags.insert(name.to_owned(), value);
        self.save_profile(&profile)?;
        Ok(FlagStatus {
            name: name.to_owned(),
            verification: if supported {
                FlagVerification::VerifiedSupported
            } else {
                FlagVerification::Unverified
            },
            message: (!supported).then(|| "Roblox may ignore this unverified flag".to_owned()),
        })
    }

    pub fn remove_flag(&self, name: &str) -> FoundationResult<bool> {
        let mut profile = self.load_profile(&self.active_profile)?;
        let removed = profile.flags.remove(name).is_some();
        if removed {
            self.save_profile(&profile)?;
        }
        Ok(removed)
    }

    pub fn search(
        &self,
        query: &str,
    ) -> FoundationResult<Vec<(String, Option<Value>, FlagStatus)>> {
        let profile = self.load_profile(&self.active_profile)?;
        let query = query.to_lowercase();
        let mut names: HashSet<String> = self.catalog.supported.iter().cloned().collect();
        names.extend(profile.flags.keys().cloned());
        let mut result: Vec<_> = names
            .into_iter()
            .filter(|name| name.to_lowercase().contains(&query))
            .map(|name| {
                let value = profile.flags.get(&name).cloned();
                let supported = self.catalog.supports(&name);
                let valid = value
                    .as_ref()
                    .is_none_or(|value| validate_value(&name, value).is_ok());
                let message = if !valid {
                    Some("stored value does not match the flag type".to_owned())
                } else if !supported {
                    Some("not present in the current Roblox allowlist".to_owned())
                } else {
                    None
                };
                let status = FlagStatus {
                    name: name.clone(),
                    verification: if !valid {
                        FlagVerification::Invalid
                    } else if supported {
                        FlagVerification::VerifiedSupported
                    } else {
                        FlagVerification::Unverified
                    },
                    message,
                };
                (name, value, status)
            })
            .collect();
        result.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(result)
    }

    pub fn incompatible_flags(&self) -> FoundationResult<Vec<Vec<String>>> {
        let profile = self.load_profile(&self.active_profile)?;
        let mut groups: HashMap<&str, Vec<String>> = HashMap::new();
        for name in profile.flags.keys() {
            if let Some(group) = self.catalog.conflict_groups.get(name) {
                groups.entry(group).or_default().push(name.clone());
            }
        }
        Ok(groups
            .into_values()
            .filter(|flags| flags.len() > 1)
            .collect())
    }

    pub fn export_profile(&self) -> FoundationResult<Vec<u8>> {
        let profile = self.load_profile(&self.active_profile)?;
        serde_json::to_vec_pretty(&profile.flags).map_err(|error| {
            FoundationError::FastFlag(format!("could not export profile: {error}"))
        })
    }

    pub fn import_profile(&self, data: &[u8], allow_unverified: bool) -> FoundationResult<usize> {
        let flags: BTreeMap<String, Value> = serde_json::from_slice(data).map_err(|error| {
            FoundationError::FastFlag(format!("invalid Fast Flag JSON: {error}"))
        })?;
        for (name, value) in &flags {
            validate_flag_name(name)?;
            validate_value(name, value)?;
            if !allow_unverified && !self.catalog.supports(name) {
                return Err(FoundationError::FastFlag(format!(
                    "{name} is not in the current verified Roblox allowlist"
                )));
            }
        }
        let count = flags.len();
        self.save_profile(&FastFlagProfile {
            name: self.active_profile.clone(),
            flags,
        })?;
        Ok(count)
    }

    pub fn reset_profile(&self) -> FoundationResult<()> {
        self.save_profile(&FastFlagProfile {
            name: self.active_profile.clone(),
            flags: BTreeMap::new(),
        })
    }

    pub fn remove_profile(&mut self, name: &str) -> FoundationResult<()> {
        validate_profile_name(name)?;
        if name == "default" {
            return Err(FoundationError::FastFlag(
                "the default profile cannot be removed".into(),
            ));
        }
        let path = self.profile_path(name);
        if !path.exists() {
            return Err(FoundationError::FastFlag("profile was not found".into()));
        }
        let backup = path.with_extension("json.bak");
        if backup.exists() {
            fs::remove_file(backup).map_err(|error| {
                FoundationError::FastFlag(format!("could not remove profile backup: {error}"))
            })?;
        }
        fs::remove_file(&path).map_err(|error| {
            FoundationError::FastFlag(format!("could not remove profile: {error}"))
        })?;
        if self.active_profile == name {
            self.active_profile = "default".to_owned();
            self.persist_active_profile()?;
        }
        Ok(())
    }

    fn persist_active_profile(&self) -> FoundationResult<()> {
        let data = serde_json::to_vec(&self.active_profile).map_err(|error| {
            FoundationError::FastFlag(format!("could not encode active profile: {error}"))
        })?;
        atomic_write_with_backup(&self.root.join("active-profile.json"), &data)
    }

    fn profile_path(&self, name: &str) -> PathBuf {
        self.root.join("profiles").join(format!("{name}.json"))
    }

    fn load_profile(&self, name: &str) -> FoundationResult<FastFlagProfile> {
        validate_profile_name(name)?;
        let path = self.profile_path(name);
        match fs::read(&path) {
            Ok(data) => match serde_json::from_slice::<FastFlagProfile>(&data) {
                Ok(profile) => {
                    validate_profile_identity(&profile, name)?;
                    Ok(profile)
                }
                Err(primary_error) => {
                    let backup = path.with_extension("json.bak");
                    let backup_data = fs::read(&backup).map_err(|_| {
                        FoundationError::FastFlag(format!(
                            "could not parse {}: {primary_error}",
                            path.display()
                        ))
                    })?;
                    let profile = serde_json::from_slice(&backup_data).map_err(|error| {
                        FoundationError::FastFlag(format!(
                            "could not recover profile backup: {error}"
                        ))
                    })?;
                    validate_profile_identity(&profile, name)?;
                    fs::copy(backup, &path).map_err(|error| {
                        FoundationError::FastFlag(format!(
                            "could not restore profile backup: {error}"
                        ))
                    })?;
                    Ok(profile)
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let backup = path.with_extension("json.bak");
                match fs::read(&backup) {
                    Ok(data) => {
                        let profile = serde_json::from_slice(&data).map_err(|parse_error| {
                            FoundationError::FastFlag(format!(
                                "could not recover profile backup: {parse_error}"
                            ))
                        })?;
                        validate_profile_identity(&profile, name)?;
                        fs::copy(backup, &path).map_err(|error| {
                            FoundationError::FastFlag(format!(
                                "could not restore profile backup: {error}"
                            ))
                        })?;
                        Ok(profile)
                    }
                    Err(backup_error) if backup_error.kind() == std::io::ErrorKind::NotFound => {
                        Ok(FastFlagProfile {
                            name: name.to_owned(),
                            flags: BTreeMap::new(),
                        })
                    }
                    Err(backup_error) => Err(FoundationError::FastFlag(format!(
                        "could not read profile backup after {error}: {backup_error}"
                    ))),
                }
            }
            Err(error) => Err(FoundationError::FastFlag(format!(
                "could not read {}: {error}",
                path.display()
            ))),
        }
    }

    fn save_profile(&self, profile: &FastFlagProfile) -> FoundationResult<()> {
        validate_profile_name(&profile.name)?;
        atomic_write_with_backup(
            &self.profile_path(&profile.name),
            &serde_json::to_vec_pretty(profile).map_err(|error| {
                FoundationError::FastFlag(format!("could not encode profile: {error}"))
            })?,
        )
    }
}

fn parse_active_profile(bytes: &[u8]) -> FoundationResult<String> {
    let name: String = serde_json::from_slice(bytes).map_err(|error| {
        FoundationError::FastFlag(format!("active profile record is invalid: {error}"))
    })?;
    validate_profile_name(&name)?;
    Ok(name)
}

fn validate_profile_identity(
    profile: &FastFlagProfile,
    requested_name: &str,
) -> FoundationResult<()> {
    validate_profile_name(&profile.name)?;
    if profile.name != requested_name {
        return Err(FoundationError::FastFlag(
            "Fast Flag profile name does not match its file".into(),
        ));
    }
    Ok(())
}

fn validate_profile_name(name: &str) -> FoundationResult<()> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(FoundationError::FastFlag(
            "profile name must contain only letters, numbers, hyphens, or underscores".into(),
        ));
    }
    Ok(())
}

fn validate_flag_name(name: &str) -> FoundationResult<()> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(FoundationError::FastFlag(
            "Fast Flag name is invalid".into(),
        ));
    }
    Ok(())
}

fn validate_value(name: &str, value: &Value) -> FoundationResult<()> {
    let kind =
        if name.starts_with("FFlag") || name.starts_with("DFFlag") || name.starts_with("SFFlag") {
            FlagValueKind::Boolean
        } else if name.starts_with("FInt") || name.starts_with("DFInt") || name.starts_with("SInt")
        {
            FlagValueKind::Integer
        } else if name.starts_with("FString")
            || name.starts_with("DFString")
            || name.starts_with("SString")
        {
            FlagValueKind::String
        } else {
            return Err(FoundationError::FastFlag(
                "Fast Flag type prefix is not recognized; value was left unchanged".into(),
            ));
        };
    let valid = match kind {
        FlagValueKind::Boolean => value.is_boolean(),
        FlagValueKind::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
        FlagValueKind::String => value.is_string(),
    };
    if valid {
        Ok(())
    } else {
        Err(FoundationError::FastFlag(format!(
            "value does not match the {kind:?} type for {name}"
        )))
    }
}

fn atomic_write_with_backup(path: &Path, data: &[u8]) -> FoundationResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| FoundationError::FastFlag("profile path has no parent directory".into()))?;
    fs::create_dir_all(parent).map_err(|error| {
        FoundationError::FastFlag(format!("could not create profile directory: {error}"))
    })?;
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(data)?;
        file.sync_all()
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(FoundationError::FastFlag(format!(
            "could not write profile: {error}"
        )));
    }
    if path.exists() {
        if backup.exists() {
            fs::remove_file(&backup).map_err(|error| {
                FoundationError::FastFlag(format!("could not clear profile backup: {error}"))
            })?;
        }
        fs::rename(path, &backup).map_err(|error| {
            FoundationError::FastFlag(format!("could not back up profile: {error}"))
        })?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        return Err(FoundationError::FastFlag(format!(
            "could not replace profile: {error}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str, supported: &[&str]) -> FastFlagStore {
        FastFlagStore::new(
            std::env::temp_dir().join(format!("arcticstrap-flags-{name}-{}", std::process::id())),
            FastFlagCatalog::from_names(supported.iter().map(|value| (*value).to_owned())),
        )
    }

    #[test]
    fn typed_flags_require_allowlist_or_explicit_unverified_choice() {
        let mut store = store("validation", &["FFlagExample"]);
        store.create_profile("default").unwrap();
        assert!(store
            .set_flag("FFlagExample", Value::Bool(true), false)
            .is_ok());
        assert!(store
            .set_flag("FFlagExample", Value::String("true".into()), false)
            .is_err());
        assert!(store
            .set_flag("FFlagUnknown", Value::Bool(false), false)
            .is_err());
        let status = store
            .set_flag("FFlagUnknown", Value::Bool(false), true)
            .unwrap();
        assert_eq!(status.verification, FlagVerification::Unverified);
    }

    #[test]
    fn import_export_reset_and_profile_switch_work() {
        let mut store = store("profiles", &["FFlagOne", "FIntTwo"]);
        store.create_profile("default").unwrap();
        assert_eq!(
            store
                .import_profile(br#"{"FFlagOne":true,"FIntTwo":3}"#, false)
                .unwrap(),
            2
        );
        let exported: Value = serde_json::from_slice(&store.export_profile().unwrap()).unwrap();
        assert_eq!(exported["FFlagOne"], true);
        store.create_profile("quiet").unwrap();
        store.select_profile("default").unwrap();
        store.reset_profile().unwrap();
        assert!(store
            .search("")
            .unwrap()
            .iter()
            .all(|(_, value, _)| value.is_none()));
    }

    #[test]
    fn selected_profile_survives_restart_and_active_removal_falls_back_to_default() {
        let root = std::env::temp_dir().join(format!(
            "arcticstrap-flags-active-profile-{}",
            std::process::id()
        ));
        let catalog = FastFlagCatalog::from_names(["FFlagOne".to_owned()]);
        let mut first = FastFlagStore::new(&root, catalog.clone());
        first.create_profile("default").unwrap();
        first.create_profile("quiet").unwrap();
        first.select_profile("quiet").unwrap();
        first.select_profile("default").unwrap();
        fs::write(root.join("active-profile.json"), b"{").unwrap();

        let mut reopened = FastFlagStore::new(&root, catalog.clone());
        reopened.restore_active_profile().unwrap();
        assert_eq!(reopened.active_profile(), "quiet");
        reopened.remove_profile("quiet").unwrap();
        assert_eq!(reopened.active_profile(), "default");
        assert!(reopened.remove_profile("default").is_err());

        let mut reopened_again = FastFlagStore::new(&root, catalog);
        reopened_again.restore_active_profile().unwrap();
        assert_eq!(reopened_again.active_profile(), "default");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn malformed_profile_name_cannot_escape_profile_directory() {
        let root =
            std::env::temp_dir().join(format!("arcticstrap-flags-path-{}", std::process::id()));
        let store = FastFlagStore::new(&root, FastFlagCatalog::from_names(["FFlagOne".to_owned()]));
        let profile_dir = root.join("profiles");
        fs::create_dir_all(&profile_dir).unwrap();
        fs::write(
            profile_dir.join("default.json"),
            br#"{"name":"../escaped","flags":{}}"#,
        )
        .unwrap();

        assert!(store
            .set_flag("FFlagOne", Value::Bool(true), false)
            .is_err());
        assert!(!root.join("escaped.json").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn compatibility_groups_are_reported_without_applying_flags() {
        let mut catalog = FastFlagCatalog::from_names(["FFlagA".into(), "FFlagB".into()]);
        catalog.mark_incompatible("FFlagA", "one-choice");
        catalog.mark_incompatible("FFlagB", "one-choice");
        let mut store = FastFlagStore::new(
            std::env::temp_dir().join(format!(
                "arcticstrap-flags-conflicts-{}",
                std::process::id()
            )),
            catalog,
        );
        store.create_profile("default").unwrap();
        store.set_flag("FFlagA", Value::Bool(true), false).unwrap();
        store.set_flag("FFlagB", Value::Bool(false), false).unwrap();
        assert_eq!(store.incompatible_flags().unwrap().len(), 1);
    }
}
