#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use lieshees_backend::{BackendConfig, BackendError};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "lieshees-backend", version, about = "Lieshees control plane")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the control-plane HTTP API.
    Serve {
        #[arg(long)]
        config: PathBuf,
    },
    /// Create an admin account (reads the password from one stdin line).
    CreateAdmin {
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        username: String,
    },
    /// Create an API bearer token for an existing user.
    CreateToken {
        #[arg(long)]
        config: PathBuf,
        #[arg(long)]
        username: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        expires_in_days: Option<u32>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Serve { config } => serve(config).await,
        Command::CreateAdmin { config, username } => create_admin_cmd(config, username).await,
        Command::CreateToken {
            config,
            username,
            name,
            expires_in_days,
        } => create_token_cmd(config, username, name, expires_in_days).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("lieshees-backend error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn load_config(path: &Path) -> Result<BackendConfig, BackendError> {
    BackendConfig::from_path(path).map_err(|e| BackendError::Config(e.to_string()))
}

async fn serve(config_path: PathBuf) -> Result<(), BackendError> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let config = load_config(&config_path)?;
    let backend = lieshees_backend::start(config).await?;
    tracing::info!(bind = %backend.local_addr(), "lieshees backend listening");
    wait_for_shutdown_signal().await;
    tracing::info!("shutdown requested");
    backend.shutdown().await
}

async fn create_admin_cmd(config_path: PathBuf, username: String) -> Result<(), BackendError> {
    let config = load_config(&config_path)?;
    let mut line = String::new();
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    lock.read_line(&mut line).map_err(BackendError::Io)?;
    let password = line.trim_end_matches(['\r', '\n']).to_owned();
    let created = lieshees_backend::create_admin(&config, &username, &password).await?;
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "Admin created: {} ({}, id {})",
        created.username, created.role, created.user_id
    )?;
    writeln!(out, "TOTP secret (base32): {}", created.totp_secret_base32)?;
    writeln!(out, "TOTP otpauth URL: {}", created.otpauth_url)?;
    writeln!(out, "Recovery codes (shown once, single-use):")?;
    for code in &created.recovery_codes {
        writeln!(out, "  {code}")?;
    }
    out.flush()?;
    Ok(())
}

async fn create_token_cmd(
    config_path: PathBuf,
    username: String,
    name: String,
    expires_in_days: Option<u32>,
) -> Result<(), BackendError> {
    let config = load_config(&config_path)?;
    let created =
        lieshees_backend::create_token(&config, &username, &name, expires_in_days).await?;
    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "API token created for {} (name: {}, id: {}, expires_at: {})",
        created.username,
        created.name,
        created.id,
        created.expires_at.as_deref().unwrap_or("never")
    )?;
    writeln!(out, "{}", created.token)?;
    writeln!(out, "This token is shown once; store it securely.")?;
    out.flush()?;
    Ok(())
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = match signal(SignalKind::terminate()) {
            Ok(sig) => sig,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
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
