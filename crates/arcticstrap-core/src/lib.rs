//! Shared foundation for arcticStrap.
//!
//! This crate provides the earliest cross-cutting conventions: application
//! identity, structured error types, configuration storage, runtime lifecycle,
//! logging, and application-level networking coordination.

mod accessibility;
mod accounts;
mod config;
mod customization;
mod diagnostics;
mod error;
mod fast_flags;
mod integrations;
mod localization;
mod logging;
mod network;
mod plugin_store;
mod plugins;
mod quality;
mod roblox;
mod runtime;
mod ui;
mod wasm_plugins;

pub use accessibility::{
    AccessibilityPreferences, AccessibleDescription, FocusBehavior, SemanticRole,
};
pub use accounts::{
    AccountCredentialState, AccountSessionTokens, AccountStore, RobloxAccountProfile,
    RobloxOAuthAttempt, RobloxOAuthClient, RobloxOAuthUserInfo,
};
pub use config::{ApplicationConfig, ConfigStore, CONFIG_SCHEMA_VERSION};
pub use customization::{AppearanceProfile, CustomizationStore, ManagedAsset, ThemeMode};
pub use diagnostics::{DiagnosticEvent, DiagnosticLevel, DiagnosticStore, PrivacyPreferences};
pub use error::{FoundationError, FoundationResult};
pub use fast_flags::{FastFlagCatalog, FastFlagStore, FlagStatus, FlagValueKind, FlagVerification};
pub use integrations::{
    DiscordPresenceIntegration, ExternalApiClient, ExternalIntegration, IntegrationManager,
    IntegrationState, IntegrationStatus,
};
pub use localization::{LocalePreference, Localization, MessageSeverity, UserMessage};
pub use logging::init_logging;
pub use network::{
    Ane, DownloadOptions, DownloadProgress, NetworkConfig, NetworkDiagnostics, NetworkRequest,
    NetworkResponse, RequestPriority,
};
pub use plugin_store::{PluginLoadReport, PluginPackageStore};
pub use plugins::{
    PluginApiHandler, PluginLifecycle, PluginManager, PluginManifest, PluginPermission,
    PluginRecord, PluginState,
};
pub use quality::{BackgroundStatus, NotificationQueue, QualityPreferences, StatusIndicator};
pub use roblox::{
    InstallationOperation, InstallationState, OperationKind, OperationPhase, RobloxInstallation,
    RobloxInstallationFile, RobloxInstallationManifest, RobloxManager, RobloxPackageSource,
};
pub use runtime::{ApplicationRuntime, ApplicationService, RuntimeState};
pub use ui::{sidebar_navigation, AppPage, DesignTokens, NavigationItem, SidebarRegion, ViewState};

/// Stable application name used by foundation services and logging.
pub const APPLICATION_NAME: &str = "arcticStrap";

#[cfg(test)]
mod tests {
    use super::APPLICATION_NAME;

    #[test]
    fn application_name_is_preserved() {
        assert_eq!(APPLICATION_NAME, "arcticStrap");
    }
}
