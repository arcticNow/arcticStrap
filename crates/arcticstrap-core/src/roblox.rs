use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::{Ane, DownloadOptions, FoundationError, FoundationResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallationState {
    NotInstalled,
    Installed,
    Incomplete,
    NeedsRepair,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperationKind {
    Install,
    Update,
    Repair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperationPhase {
    Queued,
    Downloading,
    Downloaded,
    VerifyingPackage,
    InstallerLaunched,
    VerifyingInstallation,
    Completed,
    Interrupted,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobloxInstallation {
    pub root: PathBuf,
    pub executable: Option<PathBuf>,
    pub version: Option<String>,
    pub state: InstallationState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobloxPackageSource {
    pub version: String,
    pub download_url: String,
    pub sha256: Option<String>,
    pub max_bytes: Option<u64>,
    #[serde(default)]
    pub installation_manifest: Option<RobloxInstallationManifest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobloxInstallationFile {
    pub relative_path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobloxInstallationManifest {
    pub version: String,
    pub files: Vec<RobloxInstallationFile>,
}

impl RobloxInstallationManifest {
    fn validate(&self) -> FoundationResult<()> {
        if self.version.trim().is_empty() || self.files.is_empty() {
            return Err(FoundationError::Roblox(
                "installation manifest must include a version and files".into(),
            ));
        }
        for file in &self.files {
            if file.relative_path.as_os_str().is_empty()
                || file
                    .relative_path
                    .components()
                    .any(|component| !matches!(component, std::path::Component::Normal(_)))
                || file.sha256.len() != 64
                || !file
                    .sha256
                    .chars()
                    .all(|character| character.is_ascii_hexdigit())
            {
                return Err(FoundationError::Roblox(
                    "installation manifest contains an unsafe path or invalid SHA-256".into(),
                ));
            }
        }
        Ok(())
    }
}

impl RobloxPackageSource {
    pub fn validate(&self) -> FoundationResult<()> {
        if self.version.trim().is_empty() {
            return Err(FoundationError::Roblox(
                "package version must not be empty".into(),
            ));
        }

        let url = reqwest::Url::parse(&self.download_url)
            .map_err(|error| FoundationError::Roblox(format!("invalid package URL: {error}")))?;
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        if url.scheme() != "https"
            || url.port().is_some_and(|port| port != 443)
            || !(host == "rbxcdn.com" || host.ends_with(".rbxcdn.com"))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(FoundationError::Roblox(
                "package URL must use HTTPS on a Roblox-controlled domain".into(),
            ));
        }

        if self.sha256.as_ref().is_some_and(|expected| {
            expected.len() != 64
                || !expected
                    .chars()
                    .all(|character| character.is_ascii_hexdigit())
        }) {
            return Err(FoundationError::Roblox("package SHA-256 is invalid".into()));
        }
        if self.max_bytes == Some(0) {
            return Err(FoundationError::Roblox(
                "package maximum size must be greater than zero".into(),
            ));
        }
        if let Some(manifest) = &self.installation_manifest {
            manifest.validate()?;
        }

        Ok(())
    }

    pub async fn latest_player(network: &Ane) -> FoundationResult<Self> {
        #[derive(Deserialize)]
        struct ClientVersion {
            #[serde(rename = "clientVersionUpload")]
            upload: String,
        }
        let response = network
            .get("https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer")
            .await?;
        let version: ClientVersion = serde_json::from_slice(&response.bytes).map_err(|error| {
            FoundationError::Roblox(format!(
                "Roblox Player version response was invalid: {error}"
            ))
        })?;
        if !version.upload.starts_with("version-")
            || !version
                .upload
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err(FoundationError::Roblox(
                "Roblox returned an invalid Windows Player version identifier".into(),
            ));
        }
        let source = Self {
            version: version.upload.clone(),
            download_url: format!(
                "https://setup.rbxcdn.com/{}-RobloxPlayerInstaller.exe",
                version.upload
            ),
            sha256: None,
            max_bytes: Some(512 * 1024 * 1024),
            installation_manifest: None,
        };
        source.validate()?;
        Ok(source)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallationOperation {
    pub id: u64,
    pub kind: OperationKind,
    pub phase: OperationPhase,
    pub package_path: Option<PathBuf>,
    #[serde(default)]
    pub package_source: Option<RobloxPackageSource>,
    #[serde(default)]
    pub received_bytes: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct OperationEntry {
    operation: InstallationOperation,
    cancellation: CancellationToken,
    received_bytes: Arc<AtomicU64>,
    total_bytes: Arc<AtomicU64>,
}

#[derive(Clone)]
pub struct RobloxManager {
    network: Ane,
    state_dir: PathBuf,
    operations: Arc<Mutex<HashMap<u64, OperationEntry>>>,
    operation_persistence: Arc<Mutex<()>>,
    next_operation_id: Arc<AtomicU64>,
}

impl RobloxManager {
    pub fn new(network: Ane, state_dir: impl Into<PathBuf>) -> Self {
        let state_dir = state_dir.into();
        let next_operation_id = fs::read_dir(&state_dir)
            .ok()
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .filter_map(|entry| {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        name.strip_prefix("operation-")
                            .and_then(|value| value.strip_suffix(".json"))
                            .and_then(|value| value.parse::<u64>().ok())
                    })
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);

        Self {
            network,
            state_dir,
            operations: Arc::new(Mutex::new(HashMap::new())),
            operation_persistence: Arc::new(Mutex::new(())),
            next_operation_id: Arc::new(AtomicU64::new(next_operation_id)),
        }
    }

    pub fn default_install_root() -> FoundationResult<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            if let Some(local_app_data) = dirs::data_local_dir() {
                return Ok(local_app_data.join("Roblox"));
            }

            Err(FoundationError::Roblox(
                "could not determine the Windows local application data directory".into(),
            ))
        }

        #[cfg(not(target_os = "windows"))]
        {
            Err(FoundationError::Roblox(
                "Roblox Player installation discovery is supported only on Windows".into(),
            ))
        }
    }

    pub fn discover_default(&self) -> FoundationResult<Vec<RobloxInstallation>> {
        Self::discover_in(&Self::default_install_root()?)
    }

    pub fn discover_in(root: &Path) -> FoundationResult<Vec<RobloxInstallation>> {
        let versions = root.join("Versions");
        let mut installations = Vec::new();

        if !root.exists() {
            return Ok(installations);
        }

        if versions.is_dir() {
            let entries = fs::read_dir(&versions).map_err(|error| {
                FoundationError::Roblox(format!(
                    "could not inspect Roblox versions at {}: {error}",
                    versions.display()
                ))
            })?;

            for entry in entries {
                let entry = entry.map_err(|error| {
                    FoundationError::Roblox(format!(
                        "could not inspect Roblox version directory: {error}"
                    ))
                })?;
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }

                installations.push(Self::inspect_installation(&path));
            }
        } else {
            let legacy_executable = root.join("RobloxPlayerBeta.exe");
            if legacy_executable.is_file() {
                installations.push(RobloxInstallation {
                    root: root.to_owned(),
                    executable: Some(legacy_executable),
                    version: read_version_file(root),
                    state: InstallationState::Installed,
                });
            }
        }

        installations.sort_by(|left, right| {
            right
                .version
                .cmp(&left.version)
                .then_with(|| left.root.cmp(&right.root))
        });
        Ok(installations)
    }

    fn inspect_installation(root: &Path) -> RobloxInstallation {
        let executable = root.join("RobloxPlayerBeta.exe");
        let state = if executable.is_file() {
            match executable.metadata() {
                Ok(metadata) if metadata.len() > 0 => InstallationState::Installed,
                Ok(_) => InstallationState::NeedsRepair,
                Err(_) => InstallationState::Unknown,
            }
        } else if root.read_dir().is_ok() {
            InstallationState::Incomplete
        } else {
            InstallationState::Unknown
        };

        RobloxInstallation {
            root: root.to_owned(),
            executable: executable.is_file().then_some(executable),
            version: read_version_file(root).or_else(|| version_from_directory(root)),
            state,
        }
    }

    pub fn preferred_installation(
        installations: &[RobloxInstallation],
    ) -> Option<RobloxInstallation> {
        let mut installed = installations
            .iter()
            .filter(|installation| installation.state == InstallationState::Installed);
        let preferred = installed.next()?.clone();
        installed.next().is_none().then_some(preferred)
    }

    pub fn verify_installation(installation: &RobloxInstallation) -> FoundationResult<()> {
        match installation.state {
            InstallationState::Installed => {
                let executable = installation.executable.as_ref().ok_or_else(|| {
                    FoundationError::Roblox("installed Player executable is missing".into())
                })?;
                if !executable.is_file() {
                    return Err(FoundationError::Roblox(format!(
                        "Player executable is missing: {}",
                        executable.display()
                    )));
                }
                let metadata = executable.metadata().map_err(|error| {
                    FoundationError::Roblox(format!(
                        "could not inspect Player executable {}: {error}",
                        executable.display()
                    ))
                })?;
                if metadata.len() == 0 {
                    return Err(FoundationError::Roblox(
                        "Player executable is empty and needs repair".into(),
                    ));
                }
                Ok(())
            }
            InstallationState::NotInstalled => Err(FoundationError::Roblox(
                "Roblox Player is not installed".into(),
            )),
            InstallationState::Incomplete => Err(FoundationError::Roblox(
                "Roblox Player installation is incomplete".into(),
            )),
            InstallationState::NeedsRepair => Err(FoundationError::Roblox(
                "Roblox Player installation needs repair".into(),
            )),
            InstallationState::Unknown => Err(FoundationError::Roblox(
                "Roblox Player installation state is unknown".into(),
            )),
        }
    }

    pub fn verify_installation_manifest(
        installation: &RobloxInstallation,
        manifest: &RobloxInstallationManifest,
    ) -> FoundationResult<()> {
        manifest.validate()?;
        let expected_version = manifest.version.trim_start_matches("version-");
        let actual_version = installation
            .version
            .as_deref()
            .unwrap_or_default()
            .trim_start_matches("version-");
        if expected_version != actual_version {
            return Err(FoundationError::Roblox(format!(
                "installation version does not match manifest version {}",
                manifest.version
            )));
        }
        let canonical_root = fs::canonicalize(&installation.root).map_err(|error| {
            FoundationError::Roblox(format!("could not resolve installation root: {error}"))
        })?;
        for file in &manifest.files {
            let path = installation.root.join(&file.relative_path);
            let canonical_path = fs::canonicalize(&path).map_err(|error| {
                FoundationError::Roblox(format!(
                    "manifest file is missing or unreadable ({}): {error}",
                    file.relative_path.display()
                ))
            })?;
            if !canonical_path.starts_with(&canonical_root) {
                return Err(FoundationError::Roblox(
                    "installation manifest path resolved outside the Roblox installation".into(),
                ));
            }
            verify_sha256(&canonical_path, &file.sha256)?;
        }
        Ok(())
    }

    pub fn launch(installation: &RobloxInstallation) -> FoundationResult<()> {
        if installation.state != InstallationState::Installed {
            return Err(FoundationError::Roblox(
                "cannot launch a Player that is not installed".into(),
            ));
        }

        let executable = installation
            .executable
            .as_ref()
            .ok_or_else(|| FoundationError::Roblox("Roblox Player executable is missing".into()))?;
        let executable = validated_player_executable(&installation.root, executable)?;

        #[cfg(target_os = "windows")]
        {
            Command::new(&executable)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| {
                    FoundationError::Roblox(format!(
                        "could not launch Roblox Player {}: {error}",
                        executable.display()
                    ))
                })?;
            Ok(())
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = executable;
            Err(FoundationError::Roblox(
                "supported Roblox Player launching is available only on Windows".into(),
            ))
        }
    }

    pub async fn prepare_package(
        &self,
        kind: OperationKind,
        source: RobloxPackageSource,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        source.validate()?;

        let id = self.next_operation_id.fetch_add(1, Ordering::Relaxed) + 1;
        let package_name = package_filename(&source.download_url)
            .unwrap_or_else(|| "RobloxPlayerSetup.exe".to_owned());
        let package_dir = self.state_dir.join("packages");
        fs::create_dir_all(&package_dir).map_err(|error| {
            FoundationError::Roblox(format!(
                "could not create package directory {}: {error}",
                package_dir.display()
            ))
        })?;
        let package_path = package_dir.join(format!("operation-{id}-{package_name}"));

        let operation = InstallationOperation {
            id,
            kind,
            phase: OperationPhase::Queued,
            package_path: Some(package_path.clone()),
            package_source: Some(source.clone()),
            received_bytes: 0,
            total_bytes: None,
            error: None,
        };
        self.insert_operation(operation.clone(), cancellation.clone())
            .await;
        self.update_operation_phase(id, OperationPhase::Downloading, None)
            .await?;

        let received = Arc::new(AtomicU64::new(0));
        let total = Arc::new(AtomicU64::new(0));
        {
            let mut operations = self.operations.lock().await;
            if let Some(entry) = operations.get_mut(&id) {
                entry.received_bytes = received.clone();
                entry.total_bytes = total.clone();
            }
        }
        let progress_received = received.clone();
        let progress_total = total.clone();
        let download = self
            .network
            .download_with_progress(
                source.download_url.clone(),
                DownloadOptions {
                    destination: package_path.clone(),
                    sha256: source.sha256.clone(),
                    max_bytes: Some(source.max_bytes.unwrap_or(512 * 1024 * 1024)),
                    allowed_host_suffixes: Some(vec!["rbxcdn.com".to_owned()]),
                },
                cancellation.clone(),
                move |progress| {
                    progress_received.store(progress.received_bytes, Ordering::Relaxed);
                    progress_total.store(progress.total_bytes.unwrap_or(0), Ordering::Relaxed);
                },
            )
            .await;

        match download {
            Ok(path) => {
                self.update_operation_phase(id, OperationPhase::VerifyingPackage, None)
                    .await?;
                if !path.is_file() {
                    let error =
                        FoundationError::Roblox("downloaded Roblox package is missing".into());
                    self.update_operation_phase(
                        id,
                        OperationPhase::Failed,
                        Some(error.to_string()),
                    )
                    .await?;
                    return Err(error);
                }
                let actual_sha256 = match sha256_file(&path) {
                    Ok(hash) => hash,
                    Err(error) => {
                        self.update_operation_phase(
                            id,
                            OperationPhase::Failed,
                            Some(error.to_string()),
                        )
                        .await?;
                        return Err(error);
                    }
                };
                if source
                    .sha256
                    .as_ref()
                    .is_some_and(|expected| !expected.eq_ignore_ascii_case(&actual_sha256))
                {
                    let error = FoundationError::Roblox(
                        "downloaded Roblox package SHA-256 did not match the trusted source".into(),
                    );
                    self.update_operation_phase(
                        id,
                        OperationPhase::Failed,
                        Some(error.to_string()),
                    )
                    .await?;
                    return Err(error);
                }
                if let Err(error) = verify_windows_executable(&path) {
                    self.update_operation_phase(
                        id,
                        OperationPhase::Failed,
                        Some(error.to_string()),
                    )
                    .await?;
                    return Err(error);
                }
                let mut verified_source = source.clone();
                verified_source.sha256 = Some(actual_sha256);
                {
                    let mut operations = self.operations.lock().await;
                    let entry = operations.get_mut(&id).ok_or_else(|| {
                        FoundationError::Roblox(format!("operation {id} disappeared"))
                    })?;
                    entry.operation.package_source = Some(verified_source);
                }
                self.update_operation_phase(id, OperationPhase::Downloaded, None)
                    .await?;
                Ok(id)
            }
            Err(error) => {
                let phase = if cancellation.is_cancelled() {
                    OperationPhase::Cancelled
                } else {
                    OperationPhase::Failed
                };
                self.update_operation_phase(id, phase, Some(error.to_string()))
                    .await?;
                Err(error)
            }
        }
    }

    pub async fn operation(&self, id: u64) -> FoundationResult<InstallationOperation> {
        let operations = self.operations.lock().await;
        operations
            .get(&id)
            .map(|entry| {
                let mut operation = entry.operation.clone();
                operation.received_bytes = entry.received_bytes.load(Ordering::Relaxed);
                let total = entry.total_bytes.load(Ordering::Relaxed);
                operation.total_bytes = (total != 0).then_some(total);
                operation
            })
            .ok_or_else(|| FoundationError::Roblox(format!("unknown operation {id}")))
    }

    pub async fn cancel_operation(&self, id: u64) -> FoundationResult<()> {
        let operations = self.operations.lock().await;
        let entry = operations
            .get(&id)
            .ok_or_else(|| FoundationError::Roblox(format!("unknown operation {id}")))?;
        if matches!(
            entry.operation.phase,
            OperationPhase::InstallerLaunched | OperationPhase::VerifyingInstallation
        ) {
            return Err(FoundationError::Roblox(
                "the official Roblox installer is running and cannot be cancelled by arcticStrap"
                    .into(),
            ));
        }
        entry.cancellation.cancel();
        Ok(())
    }

    pub async fn recover_interrupted(&self) -> FoundationResult<Vec<InstallationOperation>> {
        let mut recovered = Vec::new();
        let entries = match fs::read_dir(&self.state_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(recovered),
            Err(error) => {
                return Err(FoundationError::Roblox(format!(
                    "could not inspect operation state: {error}"
                )));
            }
        };

        for entry in entries {
            let entry = entry.map_err(|error| {
                FoundationError::Roblox(format!("could not inspect operation state: {error}"))
            })?;
            let entry_path = entry.path();
            let is_primary = entry_path
                .extension()
                .and_then(|extension| extension.to_str())
                == Some("json");
            let is_backup = entry_path
                .extension()
                .and_then(|extension| extension.to_str())
                == Some("bak");
            if !is_primary && !is_backup {
                continue;
            }
            let path = if is_backup {
                let Some(path_text) = entry_path.to_str() else {
                    continue;
                };
                let Some(primary_text) = path_text.strip_suffix(".bak") else {
                    continue;
                };
                let primary = PathBuf::from(primary_text);
                if primary.exists() {
                    continue;
                }
                primary
            } else {
                entry_path.clone()
            };

            let backup = path.with_extension("json.bak");
            let primary_operation = fs::read(&path)
                .ok()
                .and_then(|data| serde_json::from_slice::<InstallationOperation>(&data).ok());
            let (mut operation, restore_backup) = match primary_operation {
                Some(operation) => (operation, false),
                None => {
                    let backup_operation = fs::read(&backup).ok().and_then(|data| {
                        serde_json::from_slice::<InstallationOperation>(&data).ok()
                    });
                    let Some(operation) = backup_operation else {
                        continue;
                    };
                    (operation, true)
                }
            };
            let expected_name = format!("operation-{}.json", operation.id);
            if path
                .file_name()
                .is_none_or(|name| name.to_string_lossy() != expected_name)
            {
                continue;
            }

            if restore_backup {
                fs::copy(&backup, &path).map_err(|error| {
                    FoundationError::Roblox(format!(
                        "could not restore operation state backup: {error}"
                    ))
                })?;
            }

            if matches!(
                operation.phase,
                OperationPhase::Queued
                    | OperationPhase::Downloading
                    | OperationPhase::VerifyingPackage
                    | OperationPhase::VerifyingInstallation
                    | OperationPhase::InstallerLaunched
            ) {
                operation.phase = OperationPhase::Interrupted;
            }
            let recovered_operation = operation.clone();
            let cancellation = CancellationToken::new();
            self.insert_operation(operation, cancellation).await;
            if recovered_operation.phase == OperationPhase::Interrupted {
                self.update_operation_phase(
                    recovered_operation.id,
                    OperationPhase::Interrupted,
                    recovered_operation.error.clone(),
                )
                .await?;
                recovered.push(recovered_operation);
            }
        }

        Ok(recovered)
    }

    pub async fn launch_prepared_installer(&self, id: u64) -> FoundationResult<()> {
        #[cfg(not(target_os = "windows"))]
        {
            let _ = id;
            Err(FoundationError::Roblox(
                "Roblox installer launching is supported only on Windows".into(),
            ))
        }

        #[cfg(target_os = "windows")]
        {
            let operation = self.operation(id).await?;
            let cancelled = {
                let operations = self.operations.lock().await;
                operations
                    .get(&id)
                    .is_some_and(|entry| entry.cancellation.is_cancelled())
            };
            if cancelled {
                self.update_operation_phase(id, OperationPhase::Cancelled, None)
                    .await?;
                return Err(FoundationError::Roblox(
                    "installation operation was cancelled".into(),
                ));
            }
            let package_path = operation.package_path.ok_or_else(|| {
                FoundationError::Roblox(format!("operation {id} has no prepared package"))
            })?;
            let expected_directory = self.state_dir.join("packages");
            if package_path.parent() != Some(expected_directory.as_path())
                || !package_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(&format!("operation-{id}-")))
            {
                return Err(FoundationError::Roblox(
                    "prepared installer path is outside the managed package directory".into(),
                ));
            }
            if operation.phase != OperationPhase::Downloaded {
                return Err(FoundationError::Roblox(format!(
                    "operation {id} is not ready for installer launch"
                )));
            }
            if !package_path.is_file() {
                return Err(FoundationError::Roblox(format!(
                    "prepared package is missing: {}",
                    package_path.display()
                )));
            }

            let source = operation.package_source.as_ref().ok_or_else(|| {
                FoundationError::Roblox(format!("operation {id} has no trusted package source"))
            })?;
            source.validate()?;
            let expected_hash = source.sha256.as_deref().ok_or_else(|| {
                FoundationError::Roblox(format!("operation {id} has no recorded package digest"))
            })?;
            verify_sha256(&package_path, expected_hash)?;
            verify_windows_executable(&package_path)?;

            self.update_operation_phase(id, OperationPhase::InstallerLaunched, None)
                .await?;
            let child = match Command::new(&package_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(child) => child,
                Err(error) => {
                    let error = FoundationError::Roblox(format!(
                        "could not launch Roblox official installer {}: {error}",
                        package_path.display()
                    ));
                    self.update_operation_phase(
                        id,
                        OperationPhase::Failed,
                        Some(error.to_string()),
                    )
                    .await?;
                    return Err(error);
                }
            };
            let status = tokio::task::spawn_blocking(move || child.wait())
                .await
                .map_err(|error| {
                    FoundationError::Roblox(format!("installer wait task failed: {error}"))
                })?
                .map_err(|error| {
                    FoundationError::Roblox(format!("could not wait for Roblox installer: {error}"))
                })?;
            if !status.success() {
                let error = FoundationError::Roblox(format!(
                    "Roblox installer exited with status {status}"
                ));
                self.update_operation_phase(id, OperationPhase::Failed, Some(error.to_string()))
                    .await?;
                return Err(error);
            }

            self.update_operation_phase(id, OperationPhase::VerifyingInstallation, None)
                .await?;
            let installed = Self::discover_in(&Self::default_install_root()?)?;
            let source = operation.package_source.as_ref().ok_or_else(|| {
                FoundationError::Roblox(format!("operation {id} has no package source to verify"))
            })?;
            let installation =
                installation_for_version(&installed, &source.version).ok_or_else(|| {
                    FoundationError::Roblox(format!(
                        "installer exited successfully but Player version {} was not found",
                        source.version
                    ))
                })?;
            Self::verify_installation(&installation)?;
            if let Some(manifest) = source.installation_manifest.as_ref() {
                if let Err(error) = Self::verify_installation_manifest(&installation, manifest) {
                    self.update_operation_phase(
                        id,
                        OperationPhase::Failed,
                        Some(error.to_string()),
                    )
                    .await?;
                    return Err(error);
                }
            }
            self.update_operation_phase(id, OperationPhase::Completed, None)
                .await?;
            Ok(())
        }
    }

    pub async fn install_player(
        &self,
        source: RobloxPackageSource,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        if !Self::discover_in(&Self::default_install_root()?)?.is_empty() {
            return Err(FoundationError::Roblox(
                "Roblox Player is already installed; use update or repair".into(),
            ));
        }
        self.prepare_and_run(OperationKind::Install, source, cancellation)
            .await
    }

    pub async fn install_latest_player(
        &self,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        let source = RobloxPackageSource::latest_player(&self.network).await?;
        self.install_player(source, cancellation).await
    }

    pub async fn update_player(
        &self,
        source: RobloxPackageSource,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        if !self
            .discover_default()?
            .iter()
            .any(|installation| installation.state == InstallationState::Installed)
        {
            return Err(FoundationError::Roblox(
                "no complete Roblox Player installation was found to update".into(),
            ));
        }
        self.prepare_and_run(OperationKind::Update, source, cancellation)
            .await
    }

    pub async fn update_to_latest_player(
        &self,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        let source = RobloxPackageSource::latest_player(&self.network).await?;
        self.update_player(source, cancellation).await
    }

    pub async fn repair_player(
        &self,
        source: RobloxPackageSource,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        if self.discover_default()?.is_empty() {
            return Err(FoundationError::Roblox(
                "no Roblox Player installation was found to repair".into(),
            ));
        }
        self.prepare_and_run(OperationKind::Repair, source, cancellation)
            .await
    }

    pub async fn repair_to_latest_player(
        &self,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        let source = RobloxPackageSource::latest_player(&self.network).await?;
        self.repair_player(source, cancellation).await
    }

    async fn prepare_and_run(
        &self,
        kind: OperationKind,
        source: RobloxPackageSource,
        cancellation: CancellationToken,
    ) -> FoundationResult<u64> {
        let id = self
            .prepare_package(kind, source, cancellation.clone())
            .await?;
        if cancellation.is_cancelled() {
            self.update_operation_phase(id, OperationPhase::Cancelled, None)
                .await?;
            return Err(FoundationError::Roblox(
                "installation operation was cancelled".into(),
            ));
        }
        self.launch_prepared_installer(id).await?;
        Ok(id)
    }

    pub async fn resume_operation(&self, id: u64) -> FoundationResult<()> {
        let operation = self.operation(id).await?;
        if operation.phase != OperationPhase::Interrupted {
            return Err(FoundationError::Roblox(format!(
                "operation {id} is not interrupted"
            )));
        }
        let path = operation.package_path.as_ref().ok_or_else(|| {
            FoundationError::Roblox(format!("operation {id} has no saved package path"))
        })?;
        if path.parent() != Some(self.state_dir.join("packages").as_path())
            || !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&format!("operation-{id}-")))
        {
            return Err(FoundationError::Roblox(
                "saved installer path is outside the managed package directory".into(),
            ));
        }
        let mut source = operation.package_source.ok_or_else(|| {
            FoundationError::Roblox(format!("operation {id} has no saved package source"))
        })?;
        source.validate()?;
        if let Some(expected_hash) = source.sha256.as_deref() {
            verify_sha256(path, expected_hash)?;
        } else {
            source.sha256 = Some(sha256_file(path)?);
        }
        verify_windows_executable(path)?;
        {
            let mut operations = self.operations.lock().await;
            let entry = operations
                .get_mut(&id)
                .ok_or_else(|| FoundationError::Roblox(format!("operation {id} disappeared")))?;
            entry.operation.package_source = Some(source);
        }
        self.update_operation_phase(id, OperationPhase::Downloaded, None)
            .await?;
        self.launch_prepared_installer(id).await
    }

    async fn insert_operation(
        &self,
        operation: InstallationOperation,
        cancellation: CancellationToken,
    ) {
        let received_bytes = operation.received_bytes;
        let total_bytes = operation.total_bytes.unwrap_or(0);
        self.operations.lock().await.insert(
            operation.id,
            OperationEntry {
                operation,
                cancellation,
                received_bytes: Arc::new(AtomicU64::new(received_bytes)),
                total_bytes: Arc::new(AtomicU64::new(total_bytes)),
            },
        );
    }

    async fn update_operation_phase(
        &self,
        id: u64,
        phase: OperationPhase,
        error: Option<String>,
    ) -> FoundationResult<()> {
        let _persistence_guard = self.operation_persistence.lock().await;
        let mut operation = self.operation(id).await?;
        operation.phase = phase;
        operation.error = error;
        fs::create_dir_all(&self.state_dir).map_err(|error| {
            FoundationError::Roblox(format!(
                "could not create operation state directory: {error}"
            ))
        })?;
        let data = serde_json::to_vec_pretty(&operation).map_err(|error| {
            FoundationError::Roblox(format!("could not serialize operation state: {error}"))
        })?;
        let path = self.state_dir.join(format!("operation-{id}.json"));
        let temporary = self.state_dir.join(format!("operation-{id}.json.tmp"));
        let backup = self.state_dir.join(format!("operation-{id}.json.bak"));
        use std::io::Write;
        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&temporary)?;
            file.write_all(&data)?;
            file.sync_all()
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary);
            return Err(FoundationError::Roblox(format!(
                "could not persist operation {id}: {error}"
            )));
        }
        if path.exists() {
            if backup.exists() {
                fs::remove_file(&backup).map_err(|error| {
                    FoundationError::Roblox(format!("could not clear operation backup: {error}"))
                })?;
            }
            fs::rename(&path, &backup).map_err(|error| {
                FoundationError::Roblox(format!("could not back up operation state: {error}"))
            })?;
        }
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            if backup.exists() {
                let _ = fs::rename(&backup, &path);
            }
            return Err(FoundationError::Roblox(format!(
                "could not replace operation state: {error}"
            )));
        }
        if backup.exists() {
            let _ = fs::remove_file(&backup);
        }
        let mut operations = self.operations.lock().await;
        if let Some(entry) = operations.get_mut(&id) {
            entry.operation.phase = phase;
            entry.operation.error = operation.error;
        }
        Ok(())
    }
}

fn sha256_file(path: &Path) -> FoundationResult<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let mut file = fs::File::open(path).map_err(|error| {
        FoundationError::Roblox(format!("could not open package for verification: {error}"))
    })?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|error| {
            FoundationError::Roblox(format!("could not verify package: {error}"))
        })?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn verify_sha256(path: &Path, expected: &str) -> FoundationResult<()> {
    let actual = sha256_file(path)?;
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(FoundationError::Roblox(
            "prepared Roblox package failed SHA-256 verification".into(),
        ));
    }
    Ok(())
}

fn validated_player_executable(root: &Path, executable: &Path) -> FoundationResult<PathBuf> {
    let canonical_root = fs::canonicalize(root).map_err(|_| {
        FoundationError::Roblox("Roblox installation directory is unavailable".into())
    })?;
    let canonical_executable = fs::canonicalize(executable)
        .map_err(|_| FoundationError::Roblox("Roblox Player executable is unavailable".into()))?;
    let is_player_executable = canonical_executable
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("RobloxPlayerBeta.exe"));
    let is_regular_file = canonical_executable
        .metadata()
        .map(|metadata| metadata.is_file() && metadata.len() > 0)
        .unwrap_or(false);
    if canonical_executable.parent() != Some(canonical_root.as_path())
        || !is_player_executable
        || !is_regular_file
    {
        return Err(FoundationError::Roblox(
            "Player executable is outside the installation or has an invalid file name".into(),
        ));
    }
    Ok(canonical_executable)
}

fn verify_windows_executable(path: &Path) -> FoundationResult<()> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path).map_err(|error| {
        FoundationError::Roblox(format!("could not inspect downloaded installer: {error}"))
    })?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header).map_err(|error| {
        FoundationError::Roblox(format!(
            "downloaded installer has an incomplete PE header: {error}"
        ))
    })?;
    if &header[..2] != b"MZ" {
        return Err(FoundationError::Roblox(
            "downloaded Roblox package is not a Windows executable".into(),
        ));
    }
    let pe_offset = u32::from_le_bytes(header[0x3c..0x40].try_into().expect("four-byte PE offset"));
    file.seek(SeekFrom::Start(u64::from(pe_offset)))
        .map_err(|error| {
            FoundationError::Roblox(format!("could not inspect installer PE signature: {error}"))
        })?;
    let mut signature = [0u8; 4];
    file.read_exact(&mut signature).map_err(|error| {
        FoundationError::Roblox(format!(
            "downloaded installer has an incomplete PE signature: {error}"
        ))
    })?;
    if &signature != b"PE\0\0" {
        return Err(FoundationError::Roblox(
            "downloaded Roblox package has an invalid Windows PE signature".into(),
        ));
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
fn installation_for_version(
    installations: &[RobloxInstallation],
    version: &str,
) -> Option<RobloxInstallation> {
    let expected = version.trim_start_matches("version-");
    installations
        .iter()
        .find(|installation| {
            installation.state == InstallationState::Installed
                && installation
                    .version
                    .as_deref()
                    .is_some_and(|installed| installed.trim_start_matches("version-") == expected)
        })
        .cloned()
}

fn read_version_file(root: &Path) -> Option<String> {
    let version_file = root.join("version.txt");
    fs::read_to_string(version_file)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn version_from_directory(root: &Path) -> Option<String> {
    let name = root.file_name()?.to_str()?;
    Some(name.trim_start_matches("version-").trim().to_owned()).filter(|value| !value.is_empty())
}

fn package_filename(download_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(download_url).ok()?;
    let name = url.path_segments()?.next_back()?.trim();
    let name = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();

    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_installation_is_reported() {
        let root =
            std::env::temp_dir().join(format!("arcticstrap-no-roblox-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let installations = RobloxManager::discover_in(&root).unwrap();
        assert!(installations.is_empty());
    }

    #[test]
    fn installed_version_is_discovered() {
        let root = std::env::temp_dir().join(format!(
            "arcticstrap-roblox-installed-{}",
            std::process::id()
        ));
        let version_root = root.join("Versions").join("version-test");
        fs::create_dir_all(&version_root).unwrap();
        fs::write(version_root.join("RobloxPlayerBeta.exe"), b"test").unwrap();
        fs::write(version_root.join("version.txt"), "version-0.1-test").unwrap();

        let installations = RobloxManager::discover_in(&root).unwrap();
        assert_eq!(installations.len(), 1);
        assert_eq!(installations[0].state, InstallationState::Installed);
        assert_eq!(
            installations[0].version.as_deref(),
            Some("version-0.1-test")
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn incomplete_installation_is_detected() {
        let root = std::env::temp_dir().join(format!(
            "arcticstrap-roblox-incomplete-{}",
            std::process::id()
        ));
        let version_root = root.join("Versions").join("version-test");
        fs::create_dir_all(&version_root).unwrap();

        let installations = RobloxManager::discover_in(&root).unwrap();
        assert_eq!(installations.len(), 1);
        assert_eq!(installations[0].state, InstallationState::Incomplete);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn package_source_requires_https_and_valid_sha() {
        let source = RobloxPackageSource {
            version: "1".to_owned(),
            download_url: "http://setup.rbxcdn.com/RobloxPlayerSetup.exe".to_owned(),
            sha256: Some("invalid".to_owned()),
            max_bytes: None,
            installation_manifest: None,
        };
        assert!(source.validate().is_err());

        let source = RobloxPackageSource {
            download_url: "https://malicious-example.com/RobloxPlayerSetup.exe".to_owned(),
            ..source.clone()
        };
        assert!(source.validate().is_err());

        let source = RobloxPackageSource {
            download_url: "https://setup.rbxcdn.com/RobloxPlayerSetup.exe".to_owned(),
            sha256: Some("0123456789abcdef".repeat(4)),
            ..source
        };
        assert!(source.validate().is_ok());
    }

    #[test]
    fn package_filename_is_sanitized() {
        assert_eq!(
            package_filename("https://example.com/files/Roblox%20Setup.exe?token=secret"),
            Some("Roblox_20Setup.exe".to_owned())
        );
    }

    #[tokio::test]
    async fn operation_state_persists_and_recovers() {
        let state_dir =
            std::env::temp_dir().join(format!("arcticstrap-roblox-state-{}", std::process::id()));
        fs::create_dir_all(&state_dir).unwrap();
        let operation = InstallationOperation {
            id: 7,
            kind: OperationKind::Repair,
            phase: OperationPhase::Downloading,
            package_path: Some(state_dir.join("package.exe")),
            package_source: None,
            received_bytes: 0,
            total_bytes: None,
            error: None,
        };
        fs::write(
            state_dir.join("operation-7.json"),
            serde_json::to_vec_pretty(&operation).unwrap(),
        )
        .unwrap();

        let network = Ane::new(crate::NetworkConfig::default()).unwrap();
        let manager = RobloxManager::new(network, &state_dir);
        let recovered = manager.recover_interrupted().await.unwrap();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].phase, OperationPhase::Interrupted);

        let _ = fs::remove_dir_all(state_dir);
    }

    #[tokio::test]
    async fn corrupt_operation_state_recovers_from_valid_backup() {
        let state_dir = std::env::temp_dir().join(format!(
            "arcticstrap-roblox-corrupt-state-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&state_dir);
        fs::create_dir_all(&state_dir).unwrap();
        let operation = InstallationOperation {
            id: 8,
            kind: OperationKind::Repair,
            phase: OperationPhase::Downloading,
            package_path: None,
            package_source: None,
            received_bytes: 0,
            total_bytes: None,
            error: None,
        };
        fs::write(state_dir.join("operation-8.json"), b"{").unwrap();
        fs::write(
            state_dir.join("operation-8.json.bak"),
            serde_json::to_vec(&operation).unwrap(),
        )
        .unwrap();

        let manager = RobloxManager::new(
            Ane::new(crate::NetworkConfig::default()).unwrap(),
            &state_dir,
        );
        let recovered = manager.recover_interrupted().await.unwrap();

        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].id, 8);
        assert_eq!(recovered[0].phase, OperationPhase::Interrupted);
        let restored: InstallationOperation =
            serde_json::from_slice(&fs::read(state_dir.join("operation-8.json")).unwrap()).unwrap();
        assert_eq!(restored.phase, OperationPhase::Interrupted);
        let _ = fs::remove_dir_all(state_dir);
    }

    #[tokio::test]
    async fn failed_operation_persistence_does_not_advance_memory_state() {
        let root = std::env::temp_dir().join(format!(
            "arcticstrap-operation-state-failure-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let blocked_state_dir = root.join("not-a-directory");
        fs::write(&blocked_state_dir, b"block directory creation").unwrap();
        let manager = RobloxManager::new(
            Ane::new(crate::NetworkConfig::default()).unwrap(),
            &blocked_state_dir,
        );
        let operation = InstallationOperation {
            id: 1,
            kind: OperationKind::Install,
            phase: OperationPhase::Queued,
            package_path: None,
            package_source: None,
            received_bytes: 0,
            total_bytes: None,
            error: None,
        };
        manager
            .insert_operation(operation, CancellationToken::new())
            .await;

        assert!(manager
            .update_operation_phase(1, OperationPhase::Downloading, None)
            .await
            .is_err());
        assert_eq!(
            manager.operation(1).await.unwrap().phase,
            OperationPhase::Queued
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn missing_installation_cannot_be_launched_or_verified() {
        let installation = RobloxInstallation {
            root: std::env::temp_dir().join("missing-roblox"),
            executable: None,
            version: None,
            state: InstallationState::NotInstalled,
        };

        assert!(RobloxManager::verify_installation(&installation).is_err());
        assert!(RobloxManager::launch(&installation).is_err());
    }

    #[test]
    fn player_launch_rejects_executable_outside_roblox_installation() {
        let root =
            std::env::temp_dir().join(format!("arcticstrap-launch-root-{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("arcticstrap-launch-outside-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("RobloxPlayerBeta.exe"), b"player").unwrap();
        fs::write(outside.with_extension("exe"), b"other").unwrap();
        assert!(validated_player_executable(&root, &outside.with_extension("exe")).is_err());
        assert!(validated_player_executable(&root, &root.join("RobloxPlayerBeta.exe")).is_ok());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(outside.with_extension("exe"));
    }

    #[test]
    fn installation_manifest_verifies_files_and_rejects_parent_paths() {
        use sha2::{Digest, Sha256};

        let root = std::env::temp_dir().join(format!(
            "arcticstrap-roblox-manifest-{}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let contents = b"verified player file";
        fs::write(root.join("RobloxPlayerBeta.exe"), contents).unwrap();
        let hash = format!("{:x}", Sha256::digest(contents));
        let installation = RobloxInstallation {
            root: root.clone(),
            executable: Some(root.join("RobloxPlayerBeta.exe")),
            version: Some("version-test".to_owned()),
            state: InstallationState::Installed,
        };
        let manifest = RobloxInstallationManifest {
            version: "test".to_owned(),
            files: vec![RobloxInstallationFile {
                relative_path: PathBuf::from("RobloxPlayerBeta.exe"),
                sha256: hash,
            }],
        };
        assert!(RobloxManager::verify_installation_manifest(&installation, &manifest).is_ok());

        let unsafe_manifest = RobloxInstallationManifest {
            version: "test".to_owned(),
            files: vec![RobloxInstallationFile {
                relative_path: PathBuf::from("../outside.exe"),
                sha256: "0".repeat(64),
            }],
        };
        assert!(
            RobloxManager::verify_installation_manifest(&installation, &unsafe_manifest).is_err()
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn preferred_installation_rejects_ambiguous_versions() {
        let incomplete = RobloxInstallation {
            root: std::env::temp_dir().join("incomplete"),
            executable: None,
            version: Some("999".to_owned()),
            state: InstallationState::Incomplete,
        };
        let older = RobloxInstallation {
            root: std::env::temp_dir().join("older"),
            executable: Some(std::env::temp_dir().join("older.exe")),
            version: Some("1".to_owned()),
            state: InstallationState::Installed,
        };
        let newer = RobloxInstallation {
            root: std::env::temp_dir().join("newer"),
            executable: Some(std::env::temp_dir().join("newer.exe")),
            version: Some("2".to_owned()),
            state: InstallationState::Installed,
        };

        assert!(RobloxManager::preferred_installation(&[incomplete, older, newer]).is_none());
    }

    #[test]
    fn installation_version_lookup_matches_opaque_ids_exactly() {
        let old = RobloxInstallation {
            root: std::env::temp_dir().join("version-old"),
            executable: Some(std::env::temp_dir().join("old.exe")),
            version: Some("version-9".into()),
            state: InstallationState::Installed,
        };
        let requested = RobloxInstallation {
            root: std::env::temp_dir().join("version-requested"),
            executable: Some(std::env::temp_dir().join("requested.exe")),
            version: Some("version-10".into()),
            state: InstallationState::Installed,
        };

        assert_eq!(
            installation_for_version(&[old, requested.clone()], "version-10"),
            Some(requested)
        );
    }
}
