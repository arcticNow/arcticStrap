use std::process::ExitCode;

use arcticstrap_core::{init_logging, ApplicationRuntime, ConfigStore, APPLICATION_NAME};

fn main() -> ExitCode {
    if let Err(error) = init_logging() {
        eprintln!("{APPLICATION_NAME}: {error}");
        return ExitCode::FAILURE;
    }

    let config_store = match ConfigStore::default_path() {
        Ok(store) => store,
        Err(error) => {
            tracing::error!(application = APPLICATION_NAME, %error, "configuration path unavailable");
            eprintln!("{APPLICATION_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let config = match config_store.load() {
        Ok(config) => config,
        Err(error) => {
            tracing::error!(application = APPLICATION_NAME, %error, "configuration load failed");
            eprintln!("{APPLICATION_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let runtime = ApplicationRuntime::new(config.clone());
    if let Err(error) = runtime.start() {
        tracing::error!(application = APPLICATION_NAME, %error, "runtime start failed");
        eprintln!("{APPLICATION_NAME}: {error}");
        return ExitCode::FAILURE;
    }

    tracing::info!(
        application = APPLICATION_NAME,
        state = ?runtime.state(),
        "runtime initialized"
    );

    if let Err(error) = config_store.save(&config) {
        tracing::error!(application = APPLICATION_NAME, %error, "configuration save failed");
        let _ = runtime.shutdown();
        eprintln!("{APPLICATION_NAME}: {error}");
        return ExitCode::FAILURE;
    }

    if let Err(error) = runtime.shutdown() {
        tracing::error!(application = APPLICATION_NAME, %error, "runtime shutdown failed");
        eprintln!("{APPLICATION_NAME}: {error}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
