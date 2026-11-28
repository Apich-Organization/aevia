//! Private rootless Podman worker for the Aevia Book.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::indexing_slicing,
        clippy::nursery,
        clippy::panic,
        clippy::pedantic,
        clippy::single_call_fn,
        clippy::unreachable
    )
)]

use std::path::PathBuf;
use std::process::ExitCode;

use aevia_registry::sandbox;
use aevia_registry::sandbox::WorkerConfig;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    if let Err(error) = serve().await {
        tracing::error!(%error, "playground worker stopped");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[allow(
    clippy::single_call_fn,
    reason = "CLI argument parsing is separated from worker startup"
)]
fn parse_args() -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    let mut local_dev = false;
    let mut aevia_bin: Option<PathBuf> = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--local-dev" {
            local_dev = true;
        } else if arg == "--aevia" {
            let value = args
                .next()
                .ok_or("--aevia requires a path to the aevia CLI binary")?;
            aevia_bin = Some(PathBuf::from(value));
        } else {
            return Err(format!("unknown argument: {}", arg.to_string_lossy()).into());
        }
    }
    match (local_dev, aevia_bin) {
        | (false, None) => Ok(None),
        | (true, Some(path)) => Ok(Some(path)),
        | (true, None) => Err("--local-dev requires --aevia <path>".into()),
        | (false, Some(_)) => Err("--aevia requires --local-dev".into()),
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "worker startup is separate from process exit status and error logging"
)]
async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let config = match parse_args()? {
        | Some(aevia_bin) => WorkerConfig::local_dev_from_env(aevia_bin)?,
        | None => WorkerConfig::from_env()?,
    };
    config.check_runtime().await?;
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    tracing::info!(bind = %listener.local_addr()?, "playground worker ready");
    axum::serve(listener, sandbox::router(config)).await?;
    Ok(())
}
