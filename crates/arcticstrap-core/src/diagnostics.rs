use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{FoundationError, FoundationResult};

const MAX_EVENTS: usize = 10_000;
const MAX_FIELD_BYTES: usize = 2_048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiagnosticLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticEvent {
    pub timestamp_unix: u64,
    pub level: DiagnosticLevel,
    pub component: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PrivacyPreferences {
    pub telemetry_opt_in: bool,
    pub include_detailed_diagnostics: bool,
}

#[derive(Clone)]
pub struct DiagnosticStore {
    root: PathBuf,
    events: Arc<Mutex<Vec<DiagnosticEvent>>>,
    privacy: Arc<Mutex<PrivacyPreferences>>,
}

impl DiagnosticStore {
    pub fn new(root: impl Into<PathBuf>, privacy: PrivacyPreferences) -> Self {
        Self {
            root: root.into(),
            events: Arc::new(Mutex::new(Vec::new())),
            privacy: Arc::new(Mutex::new(privacy)),
        }
    }

    pub fn open(root: impl Into<PathBuf>) -> FoundationResult<Self> {
        let root = root.into();
        let privacy = match fs::read(root.join("privacy.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                FoundationError::Diagnostics("saved privacy preferences are invalid".into())
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                PrivacyPreferences::default()
            }
            Err(error) => return Err(error.into()),
        };
        let events = match fs::read(root.join("diagnostics.json")) {
            Ok(bytes) => {
                let mut events: Vec<DiagnosticEvent> =
                    serde_json::from_slice(&bytes).map_err(|_| {
                        FoundationError::Diagnostics("saved diagnostics are invalid".into())
                    })?;
                if events.len() > MAX_EVENTS {
                    events.drain(..events.len() - MAX_EVENTS);
                }
                events
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            root,
            events: Arc::new(Mutex::new(events)),
            privacy: Arc::new(Mutex::new(privacy)),
        })
    }

    pub fn preferences(&self) -> PrivacyPreferences {
        self.privacy
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn event_count(&self) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .len()
    }

    pub fn recent_events(&self, limit: usize) -> Vec<DiagnosticEvent> {
        let events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        events.iter().rev().take(limit).cloned().collect()
    }

    pub fn set_preferences(&self, preferences: PrivacyPreferences) -> FoundationResult<()> {
        let path = self.root.join("privacy.json");
        write_json_atomic(&path, &preferences)?;
        *self
            .privacy
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = preferences;
        Ok(())
    }

    pub fn record(
        &self,
        level: DiagnosticLevel,
        component: &str,
        code: &str,
        message: &str,
    ) -> FoundationResult<()> {
        let component = sanitize_label(component)?;
        let code = sanitize_label(code)?;
        let message = sanitize_message(message);
        let timestamp_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let removed = if events.len() == MAX_EVENTS {
            Some(events.remove(0))
        } else {
            None
        };
        events.push(DiagnosticEvent {
            timestamp_unix,
            level,
            component,
            code,
            message,
        });
        if let Err(error) = write_json_atomic(&self.root.join("diagnostics.json"), &*events) {
            events.pop();
            if let Some(removed) = removed {
                events.insert(0, removed);
            }
            return Err(error);
        }
        Ok(())
    }

    pub fn export(&self, destination: &Path) -> FoundationResult<()> {
        let events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let preferences = self.preferences();
        let safe_events: Vec<_> = if preferences.include_detailed_diagnostics {
            events.clone()
        } else {
            events
                .iter()
                .map(|event| DiagnosticEvent {
                    timestamp_unix: event.timestamp_unix,
                    level: event.level,
                    component: event.component.clone(),
                    code: event.code.clone(),
                    message: "Details excluded by privacy settings".into(),
                })
                .collect()
        };
        write_json_atomic(destination, &safe_events)
    }

    pub fn telemetry_payload(&self) -> FoundationResult<Option<Vec<u8>>> {
        let preferences = self.preferences();
        if !preferences.telemetry_opt_in {
            return Ok(None);
        }
        let events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let safe_events: Vec<_> = if preferences.include_detailed_diagnostics {
            events.clone()
        } else {
            events
                .iter()
                .map(|event| DiagnosticEvent {
                    timestamp_unix: event.timestamp_unix,
                    level: event.level,
                    component: event.component.clone(),
                    code: event.code.clone(),
                    message: "Details excluded by privacy settings".into(),
                })
                .collect()
        };
        serde_json::to_vec(&safe_events).map(Some).map_err(|error| {
            FoundationError::Diagnostics(format!("could not encode diagnostic events: {error}"))
        })
    }
}

fn sanitize_label(value: &str) -> FoundationResult<String> {
    let value = value.trim();
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(FoundationError::Diagnostics(
            "diagnostic component and code must be short identifiers".into(),
        ));
    }
    Ok(value.to_owned())
}

fn sanitize_message(value: &str) -> String {
    let limited: String = value.chars().take(MAX_FIELD_BYTES).collect();
    let lower = limited.to_ascii_lowercase();
    let sensitive_markers = [
        "authorization:",
        "bearer ",
        "cookie:",
        "session=",
        "access_token",
        "access-token",
        "accesstoken",
        "refresh_token",
        "refresh-token",
        "refreshtoken",
        "password=",
        "password:",
        "client_secret",
        "client-secret",
        "api_key",
        "api-key",
        "roblosecurity",
        "token=",
    ];
    if sensitive_markers
        .iter()
        .any(|marker| lower.contains(marker))
    {
        return "Sensitive details redacted".into();
    }
    limited
        .chars()
        .map(|character| {
            if character.is_control() && character != '\n' && character != '\t' {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> FoundationResult<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| {
        FoundationError::Diagnostics(format!("could not encode diagnostic data: {error}"))
    })?;
    let temporary = path.with_extension("tmp");
    let backup = path.with_extension("json.bak");
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temporary)?;
        use std::io::Write;
        file.write_all(&bytes)?;
        file.sync_all()
    })();
    if let Err(error) = result {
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

    #[test]
    fn telemetry_is_off_by_default_and_export_redacts_details() {
        let root =
            std::env::temp_dir().join(format!("arcticstrap-diagnostics-{}", std::process::id()));
        let store = DiagnosticStore::new(&root, PrivacyPreferences::default());
        store
            .record(
                DiagnosticLevel::Error,
                "network",
                "request_failed",
                "failed request",
            )
            .unwrap();
        assert!(store.telemetry_payload().unwrap().is_none());
        let destination = root.join("export.json");
        store.export(&destination).unwrap();
        let bytes = fs::read(&destination).unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("Details excluded"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recent_event_summaries_are_bounded_and_newest_first() {
        let root = std::env::temp_dir().join(format!(
            "arcticstrap-diagnostics-recent-{}",
            std::process::id()
        ));
        let store = DiagnosticStore::new(&root, PrivacyPreferences::default());
        store
            .record(DiagnosticLevel::Info, "app", "action_succeeded", "safe")
            .unwrap();
        store
            .record(
                DiagnosticLevel::Error,
                "app",
                "action_failed",
                "private details",
            )
            .unwrap();

        let recent = store.recent_events(1);
        assert_eq!(store.event_count(), 2);
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].code, "action_failed");
        assert_eq!(recent[0].message, "private details");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sensitive_strings_are_redacted_and_telemetry_requires_opt_in() {
        let root = std::env::temp_dir().join(format!("arcticstrap-privacy-{}", std::process::id()));
        let store = DiagnosticStore::new(&root, PrivacyPreferences::default());
        store
            .record(DiagnosticLevel::Warning, "auth", "oauth", "Bearer abc123")
            .unwrap();
        assert!(!store.events.lock().unwrap()[0].message.contains("abc123"));
        store
            .set_preferences(PrivacyPreferences {
                telemetry_opt_in: true,
                include_detailed_diagnostics: true,
            })
            .unwrap();
        assert!(store.telemetry_payload().unwrap().is_some());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn diagnostics_and_privacy_preferences_survive_reopen() {
        let root = std::env::temp_dir().join(format!(
            "arcticstrap-diagnostics-reopen-{}",
            std::process::id()
        ));
        let store = DiagnosticStore::open(&root).unwrap();
        store
            .record(DiagnosticLevel::Info, "runtime", "started", "ready")
            .unwrap();
        store
            .set_preferences(PrivacyPreferences {
                telemetry_opt_in: true,
                include_detailed_diagnostics: false,
            })
            .unwrap();
        let reopened = DiagnosticStore::open(&root).unwrap();
        assert!(reopened.preferences().telemetry_opt_in);
        assert_eq!(reopened.events.lock().unwrap().len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn telemetry_respects_detailed_diagnostics_preference() {
        let root =
            std::env::temp_dir().join(format!("arcticstrap-privacy-detail-{}", std::process::id()));
        let store = DiagnosticStore::new(
            &root,
            PrivacyPreferences {
                telemetry_opt_in: true,
                include_detailed_diagnostics: false,
            },
        );
        store
            .record(
                DiagnosticLevel::Error,
                "network",
                "failed",
                "private detail",
            )
            .unwrap();

        let payload = store.telemetry_payload().unwrap().unwrap();
        let payload = String::from_utf8(payload).unwrap();
        assert!(!payload.contains("private detail"));
        assert!(payload.contains("Details excluded by privacy settings"));
        let _ = fs::remove_dir_all(root);
    }
}
