#![forbid(unsafe_code)]

mod api;
mod auth;
mod challenge;
mod config;
mod crypto;
mod db;
mod dns;
mod error;
mod policy;
mod rate_limit;
mod snapshot;
mod telemetry;
mod timeutil;
mod views;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::watch;

pub use auth::{create_admin, create_token, AdminCreated, AdminUser, TokenCreated};
pub use config::{BackendConfig, ConfigError};
pub use crypto::{current_totp_code, load_master_key, MasterKey, TotpEnrollment};
pub use dns::{HickoryTxtResolver, TxtResolver};
pub use error::{ApiError, BackendError};

/// Bootstrap/migrate the SQLite database at `db_path`.
pub fn init_database(db_path: &Path) -> Result<(), BackendError> {
    let _ = db::Db::open(db_path)?;
    Ok(())
}

pub struct RunningBackend {
    local_addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    serve_task: Option<tokio::task::JoinHandle<Result<(), BackendError>>>,
    refresh_task: Option<tokio::task::JoinHandle<()>>,
    cleanup_task: Option<tokio::task::JoinHandle<()>>,
}

impl RunningBackend {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub async fn shutdown(mut self) -> Result<(), BackendError> {
        let _ = self.shutdown_tx.send(true);
        let mut result = Ok(());
        if let Some(task) = self.serve_task.take() {
            result = match task.await {
                Ok(inner) => inner,
                Err(e) => Err(BackendError::internal(format!("server task failed: {e}"))),
            };
        }
        if let Some(task) = self.refresh_task.take() {
            let _ = task.await;
        }
        if let Some(task) = self.cleanup_task.take() {
            let _ = task.await;
        }
        result
    }
}

/// Purge expired challenge sessions immediately. The running backend also
/// performs this on a bounded interval.
pub fn purge_expired_challenge_sessions(config: &BackendConfig) -> Result<usize, BackendError> {
    let db = db::Db::open(&config.db_path)?;
    db.run_sync(|conn| {
        let now = timeutil::format_ts(timeutil::now_utc());
        Ok(conn.execute(
            "DELETE FROM challenge_sessions WHERE expires_at <= ?1",
            [now],
        )?)
    })
}

pub async fn start(config: BackendConfig) -> Result<RunningBackend, BackendError> {
    config
        .validate()
        .map_err(|e| BackendError::Config(e.to_string()))?;
    let resolver: Arc<dyn TxtResolver> = Arc::new(HickoryTxtResolver::from_system()?);
    start_with_resolver(config, resolver).await
}

pub async fn start_with_resolver(
    config: BackendConfig,
    resolver: Arc<dyn TxtResolver>,
) -> Result<RunningBackend, BackendError> {
    config
        .validate()
        .map_err(|e| BackendError::Config(e.to_string()))?;
    let master_key = load_master_key(&config.master_key_path)?;
    let telemetry_token_hash = config
        .telemetry_token_path
        .as_deref()
        .map(telemetry::load_token_hash)
        .transpose()?;
    let db = Arc::new(db::Db::open(&config.db_path)?);
    let initial_snapshot_at = db.run_sync(|conn| Ok(db::get_state(conn, "last_snapshot_at")?))?;
    let snapshot_state = Arc::new(snapshot::SnapshotState::new(initial_snapshot_at));
    let limiter = Arc::new(rate_limit::LoginRateLimiter::new(
        config.login_max_failures,
        config.login_window_secs,
    ));
    let challenge_limits = Arc::new(challenge::ChallengeLimiters::new(&config));
    let config = Arc::new(config);

    let listener = TcpListener::bind(config.bind).await?;
    let local_addr = listener.local_addr()?;

    let state = Arc::new(api::AppState {
        config: Arc::clone(&config),
        db: Arc::clone(&db),
        master_key: Arc::new(master_key),
        resolver,
        limiter,
        challenge_limits,
        snapshot_state: Arc::clone(&snapshot_state),
        telemetry_token_hash,
    });

    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let refresh_task = tokio::spawn(refresh_loop(Arc::clone(&state), shutdown_rx.clone()));
    let cleanup_task = tokio::spawn(challenge_cleanup_loop(
        Arc::clone(&state),
        shutdown_rx.clone(),
    ));

    let router = api::build_router(Arc::clone(&state));
    let mut serve_shutdown = shutdown_rx;
    let serve_task = tokio::spawn(async move {
        let service = router.into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(listener, service)
            .with_graceful_shutdown(async move {
                let _ = serve_shutdown.changed().await;
            })
            .await
            .map_err(BackendError::Io)
    });

    Ok(RunningBackend {
        local_addr,
        shutdown_tx,
        serve_task: Some(serve_task),
        refresh_task: Some(refresh_task),
        cleanup_task: Some(cleanup_task),
    })
}

async fn refresh_loop(state: Arc<api::AppState>, mut shutdown: watch::Receiver<bool>) {
    let interval_secs = state.config.snapshot_refresh_secs.max(1);
    let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = interval.tick() => {
                match snapshot::write_current(
                    &state.db,
                    &state.config,
                    &state.snapshot_state,
                    &state.master_key,
                )
                .await
                {
                    Ok(Some(written)) => {
                        tracing::debug!(
                            version = written.version,
                            domains = written.domains,
                            expires_at = %written.expires_at,
                            "snapshot refreshed"
                        );
                    }
                    Ok(None) => {}
                    Err(err) => {
                        tracing::warn!(error = %err, "snapshot refresh failed");
                    }
                }
            }
        }
    }
}

async fn challenge_cleanup_loop(state: Arc<api::AppState>, mut shutdown: watch::Receiver<bool>) {
    let interval_secs = state.config.challenge_cleanup_interval_secs.max(1);
    let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = interval.tick() => {
                match challenge::purge_expired(&state.db).await {
                    Ok(0) => {}
                    Ok(removed) => tracing::debug!(removed, "purged expired challenge sessions"),
                    Err(err) => tracing::warn!(error = %err, "challenge cleanup failed"),
                }
            }
        }
    }
}

// Re-export snapshot helper types for library consumers/tests that inspect
// writer state.
pub use snapshot::SnapshotState;
