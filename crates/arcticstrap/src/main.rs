mod app;

use std::process::ExitCode;

use arcticstrap_core::{init_logging, APPLICATION_NAME};

fn main() -> ExitCode {
    if let Err(error) = init_logging() {
        eprintln!("{APPLICATION_NAME}: {error}");
        return ExitCode::FAILURE;
    }

    match app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(application = APPLICATION_NAME, %error, "desktop application failed");
            eprintln!("{APPLICATION_NAME}: {error}");
            ExitCode::FAILURE
        }
    }
}
