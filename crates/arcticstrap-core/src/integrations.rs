use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use tokio_util::sync::CancellationToken;

use crate::{Ane, FoundationError, FoundationResult, NetworkRequest, NetworkResponse};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrationState {
    Disabled,
    Ready,
    Connected,
    Unavailable,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationStatus {
    pub id: String,
    pub state: IntegrationState,
    pub message: Option<String>,
}

const DISCORD_INTEGRATION_ID: &str = "discord-rich-presence";
const DISCORD_DISABLED: u8 = 0;
const DISCORD_READY: u8 = 1;
const DISCORD_CONNECTED: u8 = 2;
const DISCORD_UNAVAILABLE: u8 = 3;
const DISCORD_FAILED: u8 = 4;

/// Optional user-configured Discord presence. It exposes only generic arcticStrap
/// activity and never connects until the user explicitly requests it.
pub struct DiscordPresenceIntegration {
    client_id: Mutex<String>,
    client: Mutex<Option<DiscordIpcClient>>,
    state: AtomicU8,
}

impl Default for DiscordPresenceIntegration {
    fn default() -> Self {
        Self {
            client_id: Mutex::new(String::new()),
            client: Mutex::new(None),
            state: AtomicU8::new(DISCORD_DISABLED),
        }
    }
}

impl DiscordPresenceIntegration {
    pub fn configure_client_id(&self, client_id: &str) -> FoundationResult<()> {
        let client = self
            .client
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if client.is_some() {
            return Err(FoundationError::Integration(
                "disconnect Discord before changing its application ID".into(),
            ));
        }
        let client_id = client_id.trim();
        if !client_id.is_empty()
            && (client_id.len() > 20 || !client_id.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return Err(FoundationError::Integration(
                "Discord application ID must contain 1 to 20 digits".into(),
            ));
        }
        *self
            .client_id
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = client_id.to_owned();
        self.state.store(
            if client_id.is_empty() {
                DISCORD_DISABLED
            } else {
                DISCORD_READY
            },
            Ordering::Release,
        );
        Ok(())
    }
}

impl Drop for DiscordPresenceIntegration {
    fn drop(&mut self) {
        if let Ok(client_slot) = self.client.get_mut() {
            if let Some(mut client) = client_slot.take() {
                let _ = client.clear_activity();
                let _ = client.close();
            }
        }
    }
}

impl ExternalIntegration for DiscordPresenceIntegration {
    fn id(&self) -> &str {
        DISCORD_INTEGRATION_ID
    }

    fn connect(&self) -> FoundationResult<()> {
        let mut client_slot = self
            .client
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let client_id = self
            .client_id
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if client_id.is_empty() {
            self.state.store(DISCORD_DISABLED, Ordering::Release);
            return Err(FoundationError::Integration(
                "configure a Discord application ID before connecting".into(),
            ));
        }

        if let Some(client) = client_slot.as_mut() {
            if client.reconnect().is_err() {
                let _ = client.close();
                *client_slot = None;
                self.state.store(DISCORD_UNAVAILABLE, Ordering::Release);
                return Err(FoundationError::Integration(
                    "Discord IPC is unavailable; retry when Discord is running".into(),
                ));
            }
        } else {
            let mut client = DiscordIpcClient::new(&client_id);
            if client.connect().is_err() {
                let _ = client.close();
                self.state.store(DISCORD_UNAVAILABLE, Ordering::Release);
                return Err(FoundationError::Integration(
                    "Discord IPC is unavailable; retry when Discord is running".into(),
                ));
            }
            *client_slot = Some(client);
        }

        let activity = activity::Activity::new()
            .name("arcticStrap")
            .details("Managing Roblox Player")
            .state("Using arcticStrap");
        if client_slot
            .as_mut()
            .is_none_or(|client| client.set_activity(activity).is_err())
        {
            if let Some(mut client) = client_slot.take() {
                let _ = client.clear_activity();
                let _ = client.close();
            }
            self.state.store(DISCORD_UNAVAILABLE, Ordering::Release);
            return Err(FoundationError::Integration(
                "Discord IPC activity could not be updated".into(),
            ));
        }
        self.state.store(DISCORD_CONNECTED, Ordering::Release);
        Ok(())
    }

    fn disconnect(&self) -> FoundationResult<()> {
        let mut client_slot = self
            .client
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(mut client) = client_slot.take() {
            let clear_result = client.clear_activity();
            let close_result = client.close();
            if clear_result.is_err() || close_result.is_err() {
                self.state.store(DISCORD_FAILED, Ordering::Release);
                return Err(FoundationError::Integration(
                    "Discord IPC did not shut down cleanly".into(),
                ));
            }
        }
        let configured = !self
            .client_id
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_empty();
        self.state.store(
            if configured {
                DISCORD_READY
            } else {
                DISCORD_DISABLED
            },
            Ordering::Release,
        );
        Ok(())
    }

    fn status(&self) -> IntegrationStatus {
        let state = match self.state.load(Ordering::Acquire) {
            DISCORD_READY => IntegrationState::Ready,
            DISCORD_CONNECTED => IntegrationState::Connected,
            DISCORD_UNAVAILABLE => IntegrationState::Unavailable,
            DISCORD_FAILED => IntegrationState::Failed,
            _ => IntegrationState::Disabled,
        };
        IntegrationStatus {
            id: DISCORD_INTEGRATION_ID.into(),
            state,
            message: match state {
                IntegrationState::Ready => Some("Configured; not connected".into()),
                IntegrationState::Connected => Some("Connected with generic activity".into()),
                IntegrationState::Unavailable => Some("Discord IPC is unavailable".into()),
                IntegrationState::Failed => Some("Discord IPC shutdown failed".into()),
                IntegrationState::Disabled => Some("Not configured".into()),
            },
        }
    }
}

pub trait ExternalIntegration: Send + Sync {
    fn id(&self) -> &str;
    fn connect(&self) -> FoundationResult<()>;
    fn disconnect(&self) -> FoundationResult<()>;
    fn status(&self) -> IntegrationStatus;
}

/// Optional integrations are isolated behind a small lifecycle interface.
/// Failures are returned as status and never prevent core startup.
#[derive(Default, Clone)]
pub struct IntegrationManager {
    entries: Arc<Mutex<Vec<IntegrationEntry>>>,
}

#[derive(Clone)]
struct IntegrationEntry {
    id: String,
    integration: Arc<dyn ExternalIntegration>,
}

impl IntegrationManager {
    pub fn register(&self, integration: Arc<dyn ExternalIntegration>) -> FoundationResult<()> {
        let id = integration.id().to_owned();
        validate_id(&id)?;
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if entries.iter().any(|existing| existing.id == id) {
            return Err(FoundationError::Integration(
                "integration ID is already registered".into(),
            ));
        }
        entries.push(IntegrationEntry { id, integration });
        Ok(())
    }

    pub fn connect(&self, id: &str) -> FoundationResult<IntegrationStatus> {
        let integration = self.find(id)?;
        match catch_unwind(AssertUnwindSafe(|| integration.connect())) {
            Ok(Ok(())) => Ok(safe_status(&integration, id)),
            Err(_error) => Ok(IntegrationStatus {
                id: id.into(),
                state: IntegrationState::Failed,
                message: Some("optional integration panicked while connecting".into()),
            }),
            Ok(Err(_error)) => Ok(IntegrationStatus {
                id: id.into(),
                state: IntegrationState::Unavailable,
                message: Some("optional integration is unavailable".into()),
            }),
        }
    }

    pub fn disconnect(&self, id: &str) -> FoundationResult<IntegrationStatus> {
        let integration = self.find(id)?;
        match catch_unwind(AssertUnwindSafe(|| integration.disconnect())) {
            Ok(Ok(())) => Ok(safe_status(&integration, id)),
            Err(_error) => Ok(IntegrationStatus {
                id: id.into(),
                state: IntegrationState::Failed,
                message: Some("optional integration failed to disconnect".into()),
            }),
            Ok(Err(_error)) => Ok(IntegrationStatus {
                id: id.into(),
                state: IntegrationState::Failed,
                message: Some("optional integration failed to disconnect".into()),
            }),
        }
    }

    pub fn statuses(&self) -> Vec<IntegrationStatus> {
        let entry_guard = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let entries: Vec<_> = entry_guard
            .iter()
            .map(|entry| (entry.id.clone(), entry.integration.clone()))
            .collect();
        drop(entry_guard);
        let mut result: Vec<_> = entries
            .iter()
            .map(|(id, integration)| safe_status(integration, id))
            .collect();
        result.sort_by(|a, b| a.id.cmp(&b.id));
        result
    }

    fn find(&self, id: &str) -> FoundationResult<Arc<dyn ExternalIntegration>> {
        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.integration.clone())
            .ok_or_else(|| FoundationError::Integration("integration is not registered".into()))
    }
}

fn safe_status(integration: &Arc<dyn ExternalIntegration>, id: &str) -> IntegrationStatus {
    catch_unwind(AssertUnwindSafe(|| integration.status())).unwrap_or_else(|_| IntegrationStatus {
        id: id.to_owned(),
        state: IntegrationState::Failed,
        message: Some("optional integration status failed".into()),
    })
}

/// Small ANE-backed client for explicitly enabled, HTTPS external APIs.
/// Hosts are exact matches, avoiding suffix-confusion and credential leakage.
#[derive(Clone)]
pub struct ExternalApiClient {
    ane: Ane,
    allowed_hosts: BTreeSet<String>,
}

impl ExternalApiClient {
    pub fn new(
        ane: Ane,
        allowed_hosts: impl IntoIterator<Item = String>,
    ) -> FoundationResult<Self> {
        let mut hosts = BTreeSet::new();
        for host in allowed_hosts {
            let host = host.trim().to_ascii_lowercase();
            if host.is_empty()
                || host
                    .chars()
                    .any(|character| matches!(character, '/' | ':' | '@'))
                || !host.contains('.')
            {
                return Err(FoundationError::Integration(
                    "external API host is invalid".into(),
                ));
            }
            hosts.insert(host);
        }
        if hosts.is_empty() {
            return Err(FoundationError::Integration(
                "at least one explicit external API host is required".into(),
            ));
        }
        Ok(Self {
            ane,
            allowed_hosts: hosts,
        })
    }

    pub async fn request(
        &self,
        request: NetworkRequest,
        cancellation: CancellationToken,
    ) -> FoundationResult<NetworkResponse> {
        let host = request
            .url
            .host_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if request.url.scheme() != "https"
            || !self.allowed_hosts.contains(&host)
            || !request.url.username().is_empty()
            || request.url.password().is_some()
        {
            return Err(FoundationError::Integration(
                "request URL is outside the enabled HTTPS host list".into(),
            ));
        }
        self.ane
            .request(request, cancellation, None)
            .await
            .map_err(|_| FoundationError::Integration("external API request failed".into()))
    }
}

fn validate_id(id: &str) -> FoundationResult<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(FoundationError::Integration(
            "integration ID is invalid".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct OfflineIntegration(AtomicBool);
    impl ExternalIntegration for OfflineIntegration {
        fn id(&self) -> &str {
            "offline"
        }
        fn connect(&self) -> FoundationResult<()> {
            Err(FoundationError::Integration("service unavailable".into()))
        }
        fn disconnect(&self) -> FoundationResult<()> {
            self.0.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn status(&self) -> IntegrationStatus {
            IntegrationStatus {
                id: self.id().into(),
                state: IntegrationState::Ready,
                message: None,
            }
        }
    }

    #[test]
    fn discord_presence_registers_disconnected_and_can_be_configured_without_discord() {
        let manager = IntegrationManager::default();
        let integration = Arc::new(DiscordPresenceIntegration::default());
        manager.register(integration.clone()).unwrap();
        assert_eq!(manager.statuses()[0].state, IntegrationState::Disabled);

        integration
            .configure_client_id("123456789012345678")
            .unwrap();
        assert_eq!(manager.statuses()[0].state, IntegrationState::Ready);
        let disconnected = manager.disconnect(DISCORD_INTEGRATION_ID).unwrap();
        assert_eq!(disconnected.state, IntegrationState::Ready);
    }

    #[test]
    fn discord_presence_is_optional_and_validates_public_application_id() {
        let integration = DiscordPresenceIntegration::default();
        assert_eq!(integration.status().state, IntegrationState::Disabled);
        assert!(integration.configure_client_id("not-a-number").is_err());
        integration
            .configure_client_id("123456789012345678")
            .unwrap();
        assert_eq!(integration.status().state, IntegrationState::Ready);
        integration.configure_client_id("").unwrap();
        assert_eq!(integration.status().state, IntegrationState::Disabled);
    }

    #[test]
    fn unavailable_optional_service_does_not_escape_manager() {
        let manager = IntegrationManager::default();
        manager
            .register(Arc::new(OfflineIntegration(AtomicBool::new(false))))
            .unwrap();
        let status = manager.connect("offline").unwrap();
        assert_eq!(status.state, IntegrationState::Unavailable);
        assert!(status.message.is_some());
        assert!(manager
            .register(Arc::new(OfflineIntegration(AtomicBool::new(false))))
            .is_err());
    }

    #[test]
    fn external_client_requires_exact_https_host_allowlist() {
        let client = ExternalApiClient::new(
            Ane::new(crate::NetworkConfig::default()).unwrap(),
            ["api.example.com".into()],
        )
        .unwrap();
        let allowed = NetworkRequest::get("https://api.example.com/v1").unwrap();
        let wrong = NetworkRequest::get("https://evilapi.example.com/v1").unwrap();
        assert!(client
            .allowed_hosts
            .contains(allowed.url.host_str().unwrap()));
        assert!(!client.allowed_hosts.contains(wrong.url.host_str().unwrap()));
        assert!(ExternalApiClient::new(
            Ane::new(crate::NetworkConfig::default()).unwrap(),
            ["https://api.example.com".into()]
        )
        .is_err());
    }

    #[test]
    fn status_callbacks_run_without_holding_registration_lock() {
        struct RegisterDuringStatus {
            manager: IntegrationManager,
            registered: AtomicBool,
        }

        impl ExternalIntegration for RegisterDuringStatus {
            fn id(&self) -> &str {
                "register-during-status"
            }

            fn connect(&self) -> FoundationResult<()> {
                Ok(())
            }

            fn disconnect(&self) -> FoundationResult<()> {
                Ok(())
            }

            fn status(&self) -> IntegrationStatus {
                if !self.registered.swap(true, Ordering::SeqCst) {
                    let _ = self
                        .manager
                        .register(Arc::new(OfflineIntegration(AtomicBool::new(false))));
                }
                IntegrationStatus {
                    id: self.id().into(),
                    state: IntegrationState::Ready,
                    message: None,
                }
            }
        }

        let manager = IntegrationManager::default();
        manager
            .register(Arc::new(RegisterDuringStatus {
                manager: manager.clone(),
                registered: AtomicBool::new(false),
            }))
            .unwrap();

        assert_eq!(manager.statuses().len(), 1);
        assert_eq!(manager.statuses().len(), 2);
    }
}
