#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use lieshees_decoy_lab::{start, DecoyError, DecoyLabConfig};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "lieshees-decoy-lab",
    version,
    about = "Experimental synthetic decoy lab"
)]
struct Cli {
    #[arg(long)]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("decoy lab error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), DecoyError> {
    let config = DecoyLabConfig::from_path(&cli.config)?;
    let decoy = start(config).await?;
    tracing::info!(public = %decoy.local_addr(), "synthetic decoy lab listening (experimental; not production routing)");
    wait_for_shutdown_signal().await;
    tracing::info!("shutdown requested");
    decoy.shutdown().await
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
