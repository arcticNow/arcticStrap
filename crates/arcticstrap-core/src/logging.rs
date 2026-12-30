use tracing_subscriber::{fmt, EnvFilter};

use crate::{FoundationError, FoundationResult};

/// Initializes structured, environment-configurable console logging.
///
/// The default level is `info`. Set `RUST_LOG` to override filtering. This
/// foundation deliberately does not enable file logging or telemetry.
pub fn init_logging() -> FoundationResult<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    fmt()
        .with_env_filter(filter)
        .with_target(true)
        .try_init()
        .map_err(|error| FoundationError::LoggingInitialization(error.to_string()))
}
