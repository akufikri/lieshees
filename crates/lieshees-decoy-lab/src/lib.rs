#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{CONTENT_TYPE, HOST};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::{watch, Semaphore};

mod config;
mod telemetry;

pub use config::{ConfigError, DecoyLabConfig, TelemetryConfig};

const HTML: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Synthetic archive</title></head><body><h1>Synthetic archive</h1><p>This is a lab-only fixture with no real data.</p><ul><li>Fixture record 001</li><li>Fixture record 002</li></ul><p><a href="/api/synthetic/records">Synthetic records</a></p></body></html>"#;
const JSON: &str = r#"{"synthetic":true,"records":[{"id":"fixture-001","label":"Synthetic record one"},{"id":"fixture-002","label":"Synthetic record two"}]}"#;
const NOT_FOUND: &str = "Not found.\n";
const NOT_ALLOWED: &str = "Method not allowed.\n";
const LIMITED: &str = "Too many requests.\n";
const MISDIRECTED: &str = "Misdirected request.\n";

#[derive(Debug, Error)]
pub enum DecoyError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid telemetry configuration: {0}")]
    Telemetry(String),
    #[error("server task failed: {0}")]
    Task(String),
    #[error("server shutdown timed out")]
    ShutdownTimeout,
}

#[derive(Default)]
pub struct DecoyMetrics {
    requests: AtomicU64,
    limited: AtomicU64,
}

impl DecoyMetrics {
    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    pub fn limited(&self) -> u64 {
        self.limited.load(Ordering::Relaxed)
    }
}

pub struct RunningDecoy {
    addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    task: Option<tokio::task::JoinHandle<Result<(), DecoyError>>>,
    telemetry_task: Option<tokio::task::JoinHandle<()>>,
    state: Option<Arc<DecoyState>>,
    metrics: Arc<DecoyMetrics>,
}

impl RunningDecoy {
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn metrics(&self) -> Arc<DecoyMetrics> {
        self.metrics.clone()
    }

    pub fn telemetry_dropped(&self) -> u64 {
        self.state
            .as_ref()
            .and_then(|state| state.telemetry.as_ref())
            .map_or(0, |telemetry| telemetry.dropped())
    }

    pub async fn shutdown(mut self) -> Result<(), DecoyError> {
        let _ = self.shutdown_tx.send(true);
        let mut serve_result = Ok(());
        if let Some(task) = self.task.take() {
            match tokio::time::timeout(Duration::from_secs(3), task).await {
                Ok(Ok(result)) => serve_result = result,
                Ok(Err(err)) => serve_result = Err(DecoyError::Task(err.to_string())),
                Err(_) => serve_result = Err(DecoyError::ShutdownTimeout),
            }
        }
        self.state.take();
        if let Some(task) = self.telemetry_task.take() {
            if tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .is_err()
            {
                return Err(DecoyError::ShutdownTimeout);
            }
        }
        serve_result
    }
}

struct Session {
    started: Instant,
    requests: usize,
}

struct DecoyState {
    config: DecoyLabConfig,
    sessions: Mutex<HashMap<SocketAddr, Session>>,
    slots: Arc<Semaphore>,
    telemetry: Option<telemetry::TelemetryHandle>,
    metrics: Arc<DecoyMetrics>,
}

impl DecoyState {
    fn record(&self, outcome: &'static str) {
        if let Some(telemetry) = &self.telemetry {
            telemetry.record(&self.config.hostname, outcome);
        }
    }

    fn limited(&self) -> Response {
        self.limited_with(StatusCode::TOO_MANY_REQUESTS)
    }

    fn limited_with(&self, status: StatusCode) -> Response {
        self.metrics.limited.fetch_add(1, Ordering::Relaxed);
        self.record("decoy_limited");
        static_response(status, "text/plain", LIMITED)
    }
}

pub async fn start(config: DecoyLabConfig) -> Result<RunningDecoy, DecoyError> {
    config.validate()?;
    let listener = TcpListener::bind(config.bind).await?;
    let addr = listener.local_addr()?;
    let (telemetry, telemetry_task) = match &config.telemetry {
        Some(telemetry_config) => {
            let (handle, task) =
                telemetry::start(telemetry_config).map_err(DecoyError::Telemetry)?;
            (Some(handle), Some(task))
        }
        None => (None, None),
    };
    let metrics = Arc::new(DecoyMetrics::default());
    let state = Arc::new(DecoyState {
        slots: Arc::new(Semaphore::new(config.max_concurrent_requests)),
        config,
        sessions: Mutex::new(HashMap::new()),
        telemetry,
        metrics: metrics.clone(),
    });
    let app = Router::new().fallback(handle).with_state(state.clone());
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.changed().await;
        })
        .await
        .map_err(DecoyError::Io)
    });
    Ok(RunningDecoy {
        addr,
        shutdown_tx,
        task: Some(task),
        telemetry_task,
        state: Some(state),
        metrics,
    })
}

async fn handle(
    State(state): State<Arc<DecoyState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let state_after_timeout = state.clone();
    let timeout = Duration::from_millis(state.config.request_timeout_ms);
    match tokio::time::timeout(timeout, handle_inner(state, peer, request)).await {
        Ok(response) => response,
        Err(_) => state_after_timeout.limited(),
    }
}

async fn handle_inner(state: Arc<DecoyState>, peer: SocketAddr, request: Request) -> Response {
    state.metrics.requests.fetch_add(1, Ordering::Relaxed);
    let config = &state.config;
    if !host_matches(request.headers(), &config.hostname) {
        return static_response(StatusCode::MISDIRECTED_REQUEST, "text/plain", MISDIRECTED);
    }
    if !config.enabled {
        return static_response(StatusCode::NOT_FOUND, "text/plain", NOT_FOUND);
    }
    if let Some(value) = request.headers().get(http::header::CONTENT_LENGTH) {
        let too_large = value
            .to_str()
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .is_none_or(|value| value > config.max_body_bytes);
        if too_large {
            return state.limited_with(StatusCode::PAYLOAD_TOO_LARGE);
        }
    }
    if !admit_session(&state, peer) {
        return state.limited();
    }
    let Ok(_permit) = state.slots.clone().try_acquire_owned() else {
        return state.limited();
    };
    let method = request.method().clone();
    let path = request.uri().path();
    let outcome;
    let response = if !matches!(method, Method::GET | Method::HEAD) {
        outcome = "decoy_not_allowed";
        static_response(StatusCode::METHOD_NOT_ALLOWED, "text/plain", NOT_ALLOWED)
    } else if path == "/" {
        outcome = "decoy_page";
        static_response(StatusCode::OK, "text/html; charset=utf-8", HTML)
    } else if path == "/api/synthetic/records" {
        outcome = "decoy_api";
        static_response(StatusCode::OK, "application/json", JSON)
    } else {
        outcome = "decoy_not_found";
        static_response(StatusCode::NOT_FOUND, "text/plain", NOT_FOUND)
    };
    state.record(outcome);
    response
}

fn admit_session(state: &DecoyState, peer: SocketAddr) -> bool {
    let now = Instant::now();
    let ttl = Duration::from_secs(state.config.session_ttl_secs);
    let mut sessions = state
        .sessions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    sessions.retain(|_, session| now.duration_since(session.started) < ttl);
    if let Some(session) = sessions.get_mut(&peer) {
        if session.requests >= state.config.max_requests_per_session {
            return false;
        }
        session.requests += 1;
        return true;
    }
    if sessions.len() >= state.config.max_sessions {
        return false;
    }
    sessions.insert(
        peer,
        Session {
            started: now,
            requests: 1,
        },
    );
    true
}

fn host_matches(headers: &HeaderMap, expected: &str) -> bool {
    let mut values = headers.get_all(HOST).iter();
    let Some(value) = values.next() else {
        return false;
    };
    if values.next().is_some() {
        return false;
    }
    let Ok(value) = value.to_str() else {
        return false;
    };
    let Ok(authority) = value.parse::<http::uri::Authority>() else {
        return false;
    };
    lieshees_core::canonical_hostname(authority.host())
        .ok()
        .as_deref()
        == Some(expected)
}

fn static_response(status: StatusCode, content_type: &'static str, body: &'static str) -> Response {
    let mut response = (status, Body::from(body)).into_response();
    response
        .headers_mut()
        .insert(CONTENT_TYPE, http::HeaderValue::from_static(content_type));
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        http::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        http::header::HeaderName::from_static("x-content-type-options"),
        http::HeaderValue::from_static("nosniff"),
    );
    response.headers_mut().insert(
        http::header::CONTENT_LENGTH,
        http::HeaderValue::from_str(&body.len().to_string()).unwrap(),
    );
    response
}
