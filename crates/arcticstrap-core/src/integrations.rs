use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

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
    entries: Arc<Mutex<Vec<Arc<dyn ExternalIntegration>>>>,
}

impl IntegrationManager {
    pub fn register(&self, integration: Arc<dyn ExternalIntegration>) -> FoundationResult<()> {
        validate_id(integration.id())?;
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if entries
            .iter()
            .any(|existing| existing.id() == integration.id())
        {
            return Err(FoundationError::Integration(
                "integration ID is already registered".into(),
            ));
        }
        entries.push(integration);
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
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut result: Vec<_> = entries
            .iter()
            .map(|entry| safe_status(entry, entry.id()))
            .collect();
        result.sort_by(|a, b| a.id.cmp(&b.id));
        result
    }

    fn find(&self, id: &str) -> FoundationResult<Arc<dyn ExternalIntegration>> {
        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .find(|entry| entry.id() == id)
            .cloned()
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
}
