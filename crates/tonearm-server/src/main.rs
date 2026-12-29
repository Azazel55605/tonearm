//! Tonearm media server binary. See the crate docs and `docs/development.md`.

use std::io::IsTerminal;
use std::process::ExitCode;

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("TONEARM_LOG")
                .unwrap_or_else(|_| "info,sqlx=warn,tower_http=warn".into()),
        )
        .with_ansi(std::io::stdout().is_terminal())
        .init();

    let paths = tonearm_server::config::paths(&|k| std::env::var(k).ok());
    if let Err(e) = std::fs::create_dir_all(&paths.config_dir) {
        tracing::error!("Cannot create the config directory: {e}");
        return ExitCode::FAILURE;
    }
    let lock = match std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths.config_dir.join("tonearm.lock"))
    {
        Ok(lock) => lock,
        Err(e) => {
            tracing::error!("Cannot open the data directory lock: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = lock.try_lock() {
        tracing::error!(
            "Cannot lock the config directory. Stop the other Tonearm server first: {e}"
        );
        return ExitCode::FAILURE;
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        return match tonearm_server::backup::command(&paths, &args).await {
            Ok(report) => {
                println!("{report:#}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                tracing::error!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    let settings = match tonearm_server::config::load(&|k| std::env::var(k).ok()) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("configuration: {e}");
            return ExitCode::FAILURE;
        }
    };
    match tonearm_server::run(settings).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
