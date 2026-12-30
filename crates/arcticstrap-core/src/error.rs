use thiserror::Error;

use crate::runtime::RuntimeState;

/// Result type shared by foundation and future application services.
pub type FoundationResult<T> = Result<T, FoundationError>;

/// Base error category for infrastructure operations.
///
/// Future subsystems should add domain-specific variants rather than formatting
/// errors to strings or exposing secrets through display implementations.
#[derive(Debug, Error)]
pub enum FoundationError {
    #[error("logging could not be initialized: {0}")]
    LoggingInitialization(String),

    #[error("configuration error: {0}")]
    Configuration(String),

    #[error("invalid runtime state {from:?} for {operation}")]
    InvalidState {
        from: RuntimeState,
        operation: &'static str,
    },

    #[error("service '{name}' failed: {message}")]
    Service { name: String, message: String },

    #[error("network error: {0}")]
    Network(String),

    #[error("HTTP {status} for {url}")]
    HttpStatus { status: u16, url: String },

    #[error("Roblox installation error: {0}")]
    Roblox(String),

    #[error("Roblox account error: {0}")]
    Account(String),

    #[error("Fast Flag configuration error: {0}")]
    FastFlag(String),

    #[error("customization error: {0}")]
    Customization(String),

    #[error("customization I/O error: {0}")]
    CustomizationIo(#[from] std::io::Error),

    #[error("customization serialization error: {0}")]
    CustomizationSerialization(#[from] serde_json::Error),

    #[error("plugin error: {0}")]
    Plugin(String),

    #[error("external integration error: {0}")]
    Integration(String),

    #[error("diagnostics error: {0}")]
    Diagnostics(String),

    #[error("diagnostics I/O error: {0}")]
    DiagnosticsIo(#[from] std::io::Error),
}
