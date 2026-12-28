use std::convert::Infallible;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::{Bytes, BytesMut};
use http::header::{
    ACCEPT, CACHE_CONTROL, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, EXPECT, HOST, UPGRADE,
    USER_AGENT,
};
use http::{
    HeaderMap, HeaderName, HeaderValue, Method, Request, Response, StatusCode, Uri, Version,
};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use lieshees_core::challenge::{
    canonicalize_request_path, is_challenge_api_path, verify_clearance, ChallengeTrigger,
};
use lieshees_core::geoip::OfflineGeoIp;
use lieshees_core::inspection::{
    is_private_or_reserved, pseudonymous_source_key, resolve_source_ip, ClientClass,
    EnrichmentStatus, InspectionObservation, ReasonId, RiskContext,
    RiskState as InspectionRiskState, RouteLabel, SourceStatus, INSPECTION_SCHEMA_VERSION,
};
use lieshees_core::scoring::{
    route_label_for_scope, RequestSignals, RiskEngine, RiskEvaluation, RiskState,
};
use lieshees_core::{
    canonical_hostname, canonicalize_host_header, SnapshotError, ValidatedSnapshot,
};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::ServerConfig;
use serde_json::json;
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, Semaphore};
use tokio::task::{JoinHandle, JoinSet};
use tokio_rustls::TlsAcceptor;
use tracing::{debug, info, warn};

use crate::config::{ConfigError, GuardConfig, SecurityHeadersConfig, TlsFiles};
use crate::telemetry::{Event, Sender as TelemetrySender, Telemetry};

type ProxyBody = UnsyncBoxBody<Bytes, std::io::Error>;
type HttpClient = Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

#[derive(Debug, Error)]
pub enum GuardError {
    #[error("config error: {0}")]
    Config(#[from] ConfigError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("snapshot error: {0}")]
    Snapshot(#[from] SnapshotError),
    #[error("snapshot expired at unix {0}")]
    SnapshotExpired(i64),
    #[error("tls error: {0}")]
    Tls(String),
    #[error("http client error: {0}")]
    Http(String),
    #[error("background task failed: {0}")]
    Join(String),
}

pub struct RunningGuard {
    public_addr: SocketAddr,
    status_addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    task: Option<JoinHandle<Result<(), GuardError>>>,
}

impl RunningGuard {
    pub fn public_addr(&self) -> SocketAddr {
        self.public_addr
    }

    pub fn status_addr(&self) -> SocketAddr {
        self.status_addr
    }

    pub async fn shutdown(mut self) -> Result<(), GuardError> {
        let _ = self.shutdown_tx.send(true);
        self.finish().await
    }

    async fn finish(&mut self) -> Result<(), GuardError> {
        match self.task.take() {
            Some(task) => match task.await {
                Ok(result) => result,
                Err(e) => Err(GuardError::Join(e.to_string())),
            },
            None => Ok(()),
        }
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[derive(Debug)]
struct SnapshotStore {
    inner: RwLock<Arc<ValidatedSnapshot>>,
    path: std::path::PathBuf,
}

impl SnapshotStore {
    fn new(path: std::path::PathBuf, snapshot: ValidatedSnapshot) -> Self {
        Self {
            inner: RwLock::new(Arc::new(snapshot)),
            path,
        }
    }

    fn current(&self) -> Arc<ValidatedSnapshot> {
        self.inner.read().expect("snapshot lock poisoned").clone()
    }

    fn replace(&self, snapshot: ValidatedSnapshot) {
        *self.inner.write().expect("snapshot lock poisoned") = Arc::new(snapshot);
    }
}

#[derive(Debug, Default)]
struct Counters {
    requests_total: AtomicU64,
    unknown_host_total: AtomicU64,
    host_sni_mismatch_total: AtomicU64,
    authority_mismatch_total: AtomicU64,
    concurrency_rejected_total: AtomicU64,
    body_too_large_total: AtomicU64,
    upstream_errors_total: AtomicU64,
    timeouts_total: AtomicU64,
    connection_limit_rejections_total: AtomicU64,
    tls_handshake_failures_total: AtomicU64,
    challenges_served_total: AtomicU64,
    challenge_exempted_total: AtomicU64,
    challenge_api_requests_total: AtomicU64,
    challenge_api_errors_total: AtomicU64,
    clearance_accepted_total: AtomicU64,
    clearance_rejected_total: AtomicU64,
    clearance_replay_rejected_total: AtomicU64,
    inspection_observations_total: AtomicU64,
    geoip_ok_total: AtomicU64,
    geoip_private_or_reserved_total: AtomicU64,
    geoip_missing_db_total: AtomicU64,
    geoip_stale_db_total: AtomicU64,
    geoip_lookup_failed_total: AtomicU64,
    geoip_not_attempted_total: AtomicU64,
    geoip_unknown_total: AtomicU64,
}

impl Counters {
    fn record_geoip(&self, status: EnrichmentStatus) {
        let counter = match status {
            EnrichmentStatus::Ok => &self.geoip_ok_total,
            EnrichmentStatus::PrivateOrReserved => &self.geoip_private_or_reserved_total,
            EnrichmentStatus::MissingDb => &self.geoip_missing_db_total,
            EnrichmentStatus::StaleDb => &self.geoip_stale_db_total,
            EnrichmentStatus::LookupFailed => &self.geoip_lookup_failed_total,
            EnrichmentStatus::NotAttempted => &self.geoip_not_attempted_total,
            EnrichmentStatus::Unknown => &self.geoip_unknown_total,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

const REPLAY_CACHE_MAX: usize = 4096;

#[derive(Debug, Default)]
struct ReplayCacheInner {
    entries: std::collections::HashMap<String, (String, i64)>,
    order: std::collections::VecDeque<String>,
}

/// Bounded in-memory clearance nonce cache. A clearance cookie is intentionally
/// reusable by the same HttpOnly binding until its short TTL expires; the cache
/// pins each nonce to its first binding and rejects replay under another one.
/// A Guard restart clears this cache; strict global one-shot redemption would
/// require a shared store or explicit backend exchange for select routes.
#[derive(Debug, Default)]
struct ReplayCache {
    inner: Mutex<ReplayCacheInner>,
}

impl ReplayCache {
    fn accept(&self, nonce: &str, binding_hash: &str, exp: i64, now: i64) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((stored_binding, _stored_exp)) = inner.entries.get(nonce) {
            return stored_binding == binding_hash;
        }
        if inner.entries.len() >= REPLAY_CACHE_MAX {
            inner.entries.retain(|_, (_, expiry)| *expiry > now);
            while inner.entries.len() >= REPLAY_CACHE_MAX {
                let Some(oldest) = inner.order.pop_front() else {
                    break;
                };
                inner.entries.remove(&oldest);
            }
        }
        inner.order.push_back(nonce.to_owned());
        inner
            .entries
            .insert(nonce.to_owned(), (binding_hash.to_owned(), exp));
        true
    }
}

struct GuardState {
    config: Arc<GuardConfig>,
    snapshot: Arc<SnapshotStore>,
    client: HttpClient,
    concurrency: Arc<Semaphore>,
    connections: Arc<Semaphore>,
    counters: Counters,
    replay_cache: ReplayCache,
    risk_engine: Mutex<RiskEngine>,
    inspection_secret: Option<Vec<u8>>,
    geoip: OfflineGeoIp,
    telemetry: Option<Telemetry>,
}

pub async fn start(config: GuardConfig) -> Result<RunningGuard, GuardError> {
    config.validate()?;
    let inspection_secret = load_inspection_secret(&config)?;
    let geoip = OfflineGeoIp::load(&config.inspection.geoip)
        .map_err(|e| GuardError::Config(ConfigError::Invalid(format!("inspection.geoip: {e}"))))?;
    let now = OffsetDateTime::now_utc();
    let snapshot = load_snapshot(&config.snapshot_path, now).await?;
    let snapshot_store = Arc::new(SnapshotStore::new(config.snapshot_path.clone(), snapshot));
    let tls_acceptor = match &config.tls {
        Some(files) => Some(TlsAcceptor::from(load_tls_config(
            files,
            snapshot_store.clone(),
        )?)),
        None => None,
    };
    let public_listener = TcpListener::bind(config.bind).await?;
    let status_listener = TcpListener::bind(config.status_bind).await?;
    let public_addr = public_listener.local_addr()?;
    let status_addr = status_listener.local_addr()?;
    let client = build_http_client()?;
    let (telemetry, telemetry_sender) = match (&config.telemetry_url, &config.telemetry_token_path)
    {
        (Some(url), Some(path)) => {
            let (telemetry, sender) =
                crate::telemetry::setup(url, path, config.telemetry_spool_path.clone())
                    .map_err(|e| GuardError::Config(ConfigError::Invalid(e.into())))?;
            (Some(telemetry), Some(sender))
        }
        _ => (None, None),
    };

    let concurrency = Arc::new(Semaphore::new(config.max_concurrent_requests));
    let connections = Arc::new(Semaphore::new(config.max_connections));
    let config = Arc::new(config);
    let state = Arc::new(GuardState {
        config: config.clone(),
        snapshot: snapshot_store,
        client,
        concurrency,
        connections,
        counters: Counters::default(),
        replay_cache: ReplayCache::default(),
        risk_engine: Mutex::new(RiskEngine::default()),
        inspection_secret,
        geoip,
        telemetry,
    });

    let current = state.snapshot.current();
    info!(
        version = current.version(),
        domains = current.domain_count(),
        public = %public_addr,
        status = %status_addr,
        tls = tls_acceptor.is_some(),
        "lieshees guard started"
    );

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(supervise(
        public_listener,
        status_listener,
        state,
        tls_acceptor,
        shutdown_rx,
        telemetry_sender,
    ));

    Ok(RunningGuard {
        public_addr,
        status_addr,
        shutdown_tx,
        task: Some(task),
    })
}

async fn load_snapshot(
    path: &std::path::Path,
    now: OffsetDateTime,
) -> Result<ValidatedSnapshot, GuardError> {
    let text = tokio::fs::read_to_string(path).await?;
    let snapshot = ValidatedSnapshot::parse(&text)?;
    if snapshot.is_expired(now) {
        return Err(GuardError::SnapshotExpired(
            snapshot.expires_at().unix_timestamp(),
        ));
    }
    Ok(snapshot)
}

fn load_tls_config(
    files: &TlsFiles,
    snapshot: Arc<SnapshotStore>,
) -> Result<Arc<ServerConfig>, GuardError> {
    let cert_file = std::fs::File::open(&files.cert_path)
        .map_err(|e| GuardError::Tls(format!("open cert: {e}")))?;
    let certs = rustls_pemfile::certs(&mut std::io::BufReader::new(cert_file))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| GuardError::Tls(format!("read cert: {e}")))?;
    if certs.is_empty() {
        return Err(GuardError::Tls("no certificates in cert_path".into()));
    }
    let key_file = std::fs::File::open(&files.key_path)
        .map_err(|e| GuardError::Tls(format!("open key: {e}")))?;
    let key = rustls_pemfile::private_key(&mut std::io::BufReader::new(key_file))
        .map_err(|e| GuardError::Tls(format!("read key: {e}")))?
        .ok_or_else(|| GuardError::Tls("no private key in key_path".into()))?;
    let signing_key = rustls::crypto::ring::sign::any_supported_type(&key)
        .map_err(|e| GuardError::Tls(format!("unsupported private key: {e}")))?;
    let certified = Arc::new(CertifiedKey::new(certs, signing_key));
    let config = ServerConfig::builder_with_provider(ring_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| GuardError::Tls(format!("tls protocol versions: {e}")))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SniCertResolver {
            snapshot,
            certified,
        }));
    Ok(Arc::new(config))
}

#[derive(Debug)]
struct SniCertResolver {
    snapshot: Arc<SnapshotStore>,
    certified: Arc<CertifiedKey>,
}

impl ResolvesServerCert for SniCertResolver {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name()?;
        let canonical = canonicalize_host_header(name).ok()?;
        let current = self.snapshot.current();
        if current.is_expired(OffsetDateTime::now_utc()) || !current.contains_host(&canonical) {
            return None;
        }
        Some(self.certified.clone())
    }
}

fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[allow(deprecated)]
    {
        Arc::new(rustls::crypto::ring::default_provider())
    }
}

pub(crate) fn build_http_client() -> Result<HttpClient, GuardError> {
    let connector = HttpsConnectorBuilder::new()
        .with_provider_and_native_roots(ring_provider())
        .map_err(|e| GuardError::Http(format!("load native roots: {e}")))?
        .https_or_http()
        .enable_http1()
        .build();
    Ok(Client::builder(TokioExecutor::new()).build(connector))
}

async fn supervise(
    public_listener: TcpListener,
    status_listener: TcpListener,
    state: Arc<GuardState>,
    tls: Option<TlsAcceptor>,
    shutdown_rx: watch::Receiver<bool>,
    telemetry_sender: Option<TelemetrySender>,
) -> Result<(), GuardError> {
    let mut connections = JoinSet::new();
    let mut background = JoinSet::new();
    background.spawn(serve_status(
        status_listener,
        state.clone(),
        shutdown_rx.clone(),
    ));
    background.spawn(watch_snapshot(state.clone(), shutdown_rx.clone()));
    let (telemetry_shutdown, telemetry_rx) = watch::channel(false);
    if let Some(sender) = telemetry_sender {
        background.spawn(sender.run(state.client.clone(), telemetry_rx));
    }
    let mut shutdown = shutdown_rx;

    loop {
        tokio::select! {
            biased;
            _ = wait_shutdown(&mut shutdown) => break,
            accepted = public_listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        let permit = match state.connections.clone().try_acquire_owned() {
                            Ok(permit) => permit,
                            Err(_) => {
                                state.counters.connection_limit_rejections_total.fetch_add(1, Ordering::Relaxed);
                                debug!(%peer, "connection limit reached; dropping connection");
                                continue;
                            }
                        };
                        let state = state.clone();
                        let tls = tls.clone();
                        let rx = shutdown.clone();
                        connections.spawn(async move {
                            let _permit = permit;
                            handle_connection(stream, peer, tls, state, rx).await;
                        });
                    }
                    Err(e) => {
                        warn!(error = %e, "accept failed");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
            Some(joined) = connections.join_next(), if !connections.is_empty() => {
                if let Err(e) = joined {
                    debug!(error = %e, "connection task failed");
                }
            }
        }
    }

    let grace = Duration::from_millis(state.config.shutdown_grace_ms);
    drain_tasks(
        &mut connections,
        &mut background,
        &telemetry_shutdown,
        grace,
    )
    .await;
    Ok(())
}

async fn drain_tasks(
    connections: &mut JoinSet<()>,
    background: &mut JoinSet<()>,
    telemetry_shutdown: &watch::Sender<bool>,
    grace: Duration,
) {
    if tokio::time::timeout(grace, async {
        while connections.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        warn!("connection shutdown timed out; aborting remaining connections");
        connections.abort_all();
        while connections.join_next().await.is_some() {}
    }
    let _ = telemetry_shutdown.send(true);
    if tokio::time::timeout(grace, async {
        while background.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        warn!("background shutdown timed out; aborting remaining tasks");
        background.abort_all();
    }
}

async fn handle_connection(
    stream: TcpStream,
    peer: SocketAddr,
    tls: Option<TlsAcceptor>,
    state: Arc<GuardState>,
    shutdown_rx: watch::Receiver<bool>,
) {
    if let Some(acceptor) = tls {
        let handshake = acceptor.accept(stream);
        let timeout = Duration::from_millis(state.config.header_read_timeout_ms);
        let tls_stream = match tokio::time::timeout(timeout, handshake).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(e)) => {
                state
                    .counters
                    .tls_handshake_failures_total
                    .fetch_add(1, Ordering::Relaxed);
                debug!(%peer, error = %e, "tls handshake failed");
                return;
            }
            Err(_) => {
                state
                    .counters
                    .tls_handshake_failures_total
                    .fetch_add(1, Ordering::Relaxed);
                debug!(%peer, "tls handshake timed out");
                return;
            }
        };
        let sni = match tls_stream.get_ref().1.server_name() {
            Some(name) => match canonical_hostname(name) {
                Ok(host) => Some(host),
                Err(_) => {
                    state
                        .counters
                        .tls_handshake_failures_total
                        .fetch_add(1, Ordering::Relaxed);
                    debug!(%peer, "tls connection with invalid server name");
                    return;
                }
            },
            None => {
                state
                    .counters
                    .tls_handshake_failures_total
                    .fetch_add(1, Ordering::Relaxed);
                debug!(%peer, "tls connection without server name");
                return;
            }
        };
        serve_http_proxy(tls_stream, state, sni, peer, shutdown_rx).await;
    } else {
        serve_http_proxy(stream, state, None, peer, shutdown_rx).await;
    }
}

async fn wait_shutdown(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

async fn serve_http_proxy<I>(
    io: I,
    state: Arc<GuardState>,
    sni: Option<String>,
    peer: SocketAddr,
    mut shutdown: watch::Receiver<bool>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .max_buf_size(state.config.max_header_bytes)
        .max_headers(state.config.max_headers)
        .timer(TokioTimer::default())
        .header_read_timeout(Duration::from_millis(state.config.header_read_timeout_ms));
    let service_state = state.clone();
    let service_sni = sni;
    let service = service_fn(move |req: Request<Incoming>| {
        let state = service_state.clone();
        let sni = service_sni.clone();
        async move { Ok::<Response<ProxyBody>, Infallible>(handle_proxy(req, state, sni, peer).await) }
    });
    let mut conn = pin!(builder.serve_connection(TokioIo::new(io), service));
    tokio::select! {
        res = &mut conn => {
            if let Err(e) = res {
                debug!(error = %e, "http connection closed with error");
            }
        }
        _ = wait_shutdown(&mut shutdown) => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
    }
}

async fn serve_status(
    listener: TcpListener,
    state: Arc<GuardState>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = wait_shutdown(&mut shutdown) => break,
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        let permit = match state.connections.clone().try_acquire_owned() {
                            Ok(permit) => permit,
                            Err(_) => {
                                state.counters.connection_limit_rejections_total.fetch_add(1, Ordering::Relaxed);
                                debug!(%peer, "connection limit reached; dropping status connection");
                                continue;
                            }
                        };
                        let state = state.clone();
                        let rx = shutdown.clone();
                        tasks.spawn(async move {
                            let _permit = permit;
                            serve_status_http(stream, state, rx).await;
                        });
                    }
                    Err(e) => {
                        warn!(error = %e, "status accept failed");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
            Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                if let Err(e) = joined {
                    debug!(error = %e, "status task failed");
                }
            }
        }
    }
    let grace = Duration::from_millis(state.config.shutdown_grace_ms);
    let _ = tokio::time::timeout(grace, async { while tasks.join_next().await.is_some() {} }).await;
    tasks.abort_all();
}

async fn serve_status_http<I>(io: I, state: Arc<GuardState>, mut shutdown: watch::Receiver<bool>)
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .max_buf_size(state.config.max_header_bytes)
        .max_headers(state.config.max_headers)
        .timer(TokioTimer::default())
        .header_read_timeout(Duration::from_millis(state.config.header_read_timeout_ms));
    let service_state = state.clone();
    let service = service_fn(move |req: Request<Incoming>| {
        let state = service_state.clone();
        async move { Ok::<Response<ProxyBody>, Infallible>(handle_status(req, state)) }
    });
    let mut conn = pin!(builder.serve_connection(TokioIo::new(io), service));
    tokio::select! {
        res = &mut conn => {
            if let Err(e) = res {
                debug!(error = %e, "status connection closed with error");
            }
        }
        _ = wait_shutdown(&mut shutdown) => {
            conn.as_mut().graceful_shutdown();
            let _ = conn.await;
        }
    }
}

async fn watch_snapshot(state: Arc<GuardState>, mut shutdown: watch::Receiver<bool>) {
    let path = state.snapshot.path.clone();
    let interval = Duration::from_millis(state.config.snapshot_poll_ms);
    let mut last: Option<Vec<u8>> = None;
    loop {
        tokio::select! {
            _ = wait_shutdown(&mut shutdown) => break,
            _ = tokio::time::sleep(interval) => {}
        }
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(e) => {
                warn!(error = %e, "failed to read snapshot file; keeping active snapshot");
                continue;
            }
        };
        if last.as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        last = Some(bytes.clone());
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) => {
                warn!("snapshot file is not UTF-8; keeping active snapshot");
                continue;
            }
        };
        match ValidatedSnapshot::parse(text) {
            Ok(snapshot) if snapshot.is_expired(OffsetDateTime::now_utc()) => {
                warn!("snapshot file is expired; keeping active snapshot");
            }
            Ok(snapshot) => {
                let version = snapshot.version();
                state.snapshot.replace(snapshot);
                info!(version, "activated policy snapshot");
            }
            Err(e) => {
                warn!(error = %e, "invalid snapshot file; keeping active snapshot");
            }
        }
    }
}

async fn handle_proxy(
    req: Request<Incoming>,
    state: Arc<GuardState>,
    sni: Option<String>,
    peer: SocketAddr,
) -> Response<ProxyBody> {
    let started = std::time::Instant::now();
    state
        .counters
        .requests_total
        .fetch_add(1, Ordering::Relaxed);
    let _permit = match state.concurrency.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => {
            state
                .counters
                .concurrency_rejected_total
                .fetch_add(1, Ordering::Relaxed);
            return error_response(StatusCode::SERVICE_UNAVAILABLE, "Service unavailable");
        }
    };

    let snapshot = state.snapshot.current();
    if snapshot.is_expired(OffsetDateTime::now_utc()) {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "Policy unavailable");
    }
    if connection_tokens(req.headers()).contains(&HOST) {
        return error_response(StatusCode::BAD_REQUEST, "Host is connection-nominated");
    }
    let host = match single_host_header(req.headers())
        .and_then(|value| canonicalize_host_header(value).map_err(|_| ()))
    {
        Ok(host) => host,
        Err(()) => return error_response(StatusCode::BAD_REQUEST, "Invalid Host header"),
    };
    if let Some(expected_sni) = sni.as_deref() {
        if expected_sni != host {
            state
                .counters
                .host_sni_mismatch_total
                .fetch_add(1, Ordering::Relaxed);
            return error_response(
                StatusCode::MISDIRECTED_REQUEST,
                "Host does not match TLS server name",
            );
        }
    }
    if let Some(authority) = req.uri().authority() {
        let authority_host = match canonicalize_host_header(authority.as_str()) {
            Ok(host) => host,
            Err(_) => return error_response(StatusCode::BAD_REQUEST, "Invalid request authority"),
        };
        if authority_host != host {
            state
                .counters
                .authority_mismatch_total
                .fetch_add(1, Ordering::Relaxed);
            return error_response(
                StatusCode::MISDIRECTED_REQUEST,
                "Request authority does not match Host",
            );
        }
    }
    if let Some(scheme) = req.uri().scheme_str() {
        if !matches!(scheme, "http" | "https") {
            return error_response(StatusCode::BAD_REQUEST, "Unsupported request scheme");
        }
    }
    let upstream = match snapshot.upstream_for(&host) {
        Some(upstream) => upstream.to_owned(),
        None => {
            state
                .counters
                .unknown_host_total
                .fetch_add(1, Ordering::Relaxed);
            return error_response(StatusCode::MISDIRECTED_REQUEST, "Unknown host");
        }
    };

    let method = match *req.method() {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        _ => "OTHER",
    };
    let inspection_source = state.config.inspection.enabled.then(|| {
        let forwarded = single_forwarded_for(req.headers());
        resolve_source_ip(
            peer.ip(),
            forwarded,
            &state.config.inspection.trusted_proxies,
        )
        .ip
    });
    let inspection_geo = inspection_source.map(|ip| {
        let geo = state.geoip.lookup(ip, OffsetDateTime::now_utc());
        state.counters.record_geoip(geo.status);
        geo
    });
    if req.method() == Method::CONNECT {
        let response = error_response(StatusCode::NOT_IMPLEMENTED, "CONNECT is not supported");
        let risk_eval = evaluate_request_risk(&state, &snapshot, &host, "other", method, &req);
        record_telemetry(
            &state,
            &response,
            TelemetryMeta {
                host: &host,
                method,
                snapshot_version: snapshot.version(),
                started,
                outcome: "rejected",
                route_label: "other",
                action: "observe",
                risk: &risk_eval,
                source_ip: inspection_source,
                geo: inspection_geo.as_ref(),
            },
        );
        return response;
    }
    let path = match canonicalize_request_path(req.uri().path()) {
        Ok(path) => path,
        Err(_) => {
            let response = error_response(StatusCode::BAD_REQUEST, "Invalid request path");
            let risk_eval = evaluate_request_risk(&state, &snapshot, &host, "other", method, &req);
            record_telemetry(
                &state,
                &response,
                TelemetryMeta {
                    host: &host,
                    method,
                    snapshot_version: snapshot.version(),
                    started,
                    outcome: "rejected",
                    route_label: "other",
                    action: "observe",
                    risk: &risk_eval,
                    source_ip: inspection_source,
                    geo: inspection_geo.as_ref(),
                },
            );
            return response;
        }
    };
    if requests_upgrade(req.headers()) {
        let response = error_response(
            StatusCode::NOT_IMPLEMENTED,
            "Protocol upgrade is not supported",
        );
        if !is_challenge_api_path(&path) && !path.starts_with("/internal/") && path != "/internal" {
            let risk_eval = evaluate_request_risk(&state, &snapshot, &host, "other", method, &req);
            record_telemetry(
                &state,
                &response,
                TelemetryMeta {
                    host: &host,
                    method,
                    snapshot_version: snapshot.version(),
                    started,
                    outcome: "rejected",
                    route_label: "other",
                    action: "observe",
                    risk: &risk_eval,
                    source_ip: inspection_source,
                    geo: inspection_geo.as_ref(),
                },
            );
        }
        return response;
    }
    if is_challenge_api_path(&path) {
        state
            .counters
            .challenge_api_requests_total
            .fetch_add(1, Ordering::Relaxed);
        let Some(backend_origin) = state.config.challenge_backend_url.clone() else {
            state
                .counters
                .challenge_api_errors_total
                .fetch_add(1, Ordering::Relaxed);
            return challenge_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "challenge_unavailable",
                "challenge backend is not configured",
            );
        };
        let timeout = Duration::from_millis(state.config.upstream_timeout_ms);
        return match tokio::time::timeout(
            timeout,
            forward_challenge_api(req, &backend_origin, &state, &host, peer, &path),
        )
        .await
        {
            Err(_) => {
                state
                    .counters
                    .challenge_api_errors_total
                    .fetch_add(1, Ordering::Relaxed);
                challenge_error(
                    StatusCode::GATEWAY_TIMEOUT,
                    "challenge_unavailable",
                    "challenge backend timed out",
                )
            }
            Ok(Err(ProxyError::BodyTooLarge)) => {
                state
                    .counters
                    .challenge_api_errors_total
                    .fetch_add(1, Ordering::Relaxed);
                error_response(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large")
            }
            Ok(Err(ProxyError::BadRequest)) => {
                error_response(StatusCode::BAD_REQUEST, "Bad request")
            }
            Ok(Err(ProxyError::Upstream(_error))) => {
                state
                    .counters
                    .challenge_api_errors_total
                    .fetch_add(1, Ordering::Relaxed);
                warn!(host = %host, "challenge backend request failed");
                challenge_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "challenge_unavailable",
                    "challenge backend is unavailable",
                )
            }
            Ok(Ok(response)) => response,
        };
    }

    let matched_scope = snapshot
        .challenge_for(&host)
        .and_then(|rule| rule.matched_scope(&path))
        .map(str::to_owned);
    let route_label = matched_scope
        .as_deref()
        .map(route_label_for_scope)
        .unwrap_or_else(|| "other".to_owned());
    let risk_eval = evaluate_request_risk(&state, &snapshot, &host, &route_label, method, &req);
    let mut action = if snapshot.challenge_for(&host).is_some() && matched_scope.is_some() {
        "allow"
    } else {
        "observe"
    };
    if let Some(rule) = snapshot.challenge_for(&host) {
        if matched_scope.is_some() {
            if snapshot.challenge_exemptions().matches_canonical(&path) {
                state
                    .counters
                    .challenge_exempted_total
                    .fetch_add(1, Ordering::Relaxed);
            } else {
                let triggered = match rule.trigger {
                    ChallengeTrigger::Always => true,
                    ChallengeTrigger::Managed => match rule.risk_threshold {
                        Some(threshold) => {
                            risk_eval.state == RiskState::Evaluated
                                && risk_eval.score.unwrap_or(0.0) >= threshold
                        }
                        None => true,
                    },
                };
                if triggered {
                    let secure = state.config.tls.is_some();
                    let clearance_token =
                        request_cookie(req.headers(), clearance_cookie_name(secure));
                    let binding = request_cookie(req.headers(), challenge_cookie_name(secure));
                    let mut cleared = false;
                    let now = OffsetDateTime::now_utc().unix_timestamp();
                    match (clearance_token, binding) {
                        (Some(token), Some(binding)) => {
                            match verify_clearance(
                                &token,
                                snapshot.clearance_keys(),
                                &host,
                                &path,
                                Some(&binding),
                                now,
                            ) {
                                Ok(claims) => {
                                    if state.replay_cache.accept(
                                        &claims.nonce,
                                        &claims.binding_hash,
                                        claims.exp,
                                        now,
                                    ) {
                                        state
                                            .counters
                                            .clearance_accepted_total
                                            .fetch_add(1, Ordering::Relaxed);
                                        cleared = true;
                                    } else {
                                        state
                                            .counters
                                            .clearance_replay_rejected_total
                                            .fetch_add(1, Ordering::Relaxed);
                                        state
                                            .counters
                                            .clearance_rejected_total
                                            .fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                                Err(_) => {
                                    state
                                        .counters
                                        .clearance_rejected_total
                                        .fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                        (Some(_), None) | (None, Some(_)) | (None, None) => {
                            if req.headers().get_all(COOKIE).iter().next().is_some() {
                                state
                                    .counters
                                    .clearance_rejected_total
                                    .fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                    if !cleared {
                        state
                            .counters
                            .challenges_served_total
                            .fetch_add(1, Ordering::Relaxed);
                        let response = challenge_page_response(&state, StatusCode::FORBIDDEN);
                        action = "challenge";
                        if !path.starts_with("/internal/") && path != "/internal" {
                            record_telemetry(
                                &state,
                                &response,
                                TelemetryMeta {
                                    host: &host,
                                    method,
                                    snapshot_version: snapshot.version(),
                                    started,
                                    outcome: "challenge",
                                    route_label: &route_label,
                                    action,
                                    risk: &risk_eval,
                                    source_ip: inspection_source,
                                    geo: inspection_geo.as_ref(),
                                },
                            );
                        }
                        return response;
                    }
                }
            }
        }
    }

    let timeout = Duration::from_millis(state.config.upstream_timeout_ms);
    let (outcome, response) =
        match tokio::time::timeout(timeout, forward_request(req, &upstream, &state, &path)).await {
            Err(_) => {
                state
                    .counters
                    .timeouts_total
                    .fetch_add(1, Ordering::Relaxed);
                (
                    "upstream_error",
                    error_response(StatusCode::GATEWAY_TIMEOUT, "Upstream timeout"),
                )
            }
            Ok(Err(ProxyError::BodyTooLarge)) => {
                state
                    .counters
                    .body_too_large_total
                    .fetch_add(1, Ordering::Relaxed);
                (
                    "rejected",
                    error_response(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large"),
                )
            }
            Ok(Err(ProxyError::BadRequest)) => (
                "rejected",
                error_response(StatusCode::BAD_REQUEST, "Bad request"),
            ),
            Ok(Err(ProxyError::Upstream(_e))) => {
                state
                    .counters
                    .upstream_errors_total
                    .fetch_add(1, Ordering::Relaxed);
                warn!(host = %host, "upstream request failed");
                (
                    "upstream_error",
                    error_response(StatusCode::BAD_GATEWAY, "Bad gateway"),
                )
            }
            Ok(Ok(response)) => ("upstream", response),
        };
    if !path.starts_with("/internal/") && path != "/internal" {
        record_telemetry(
            &state,
            &response,
            TelemetryMeta {
                host: &host,
                method,
                snapshot_version: snapshot.version(),
                started,
                outcome,
                route_label: &route_label,
                action,
                risk: &risk_eval,
                source_ip: inspection_source,
                geo: inspection_geo.as_ref(),
            },
        );
    }
    response
}

fn evaluate_request_risk(
    state: &GuardState,
    snapshot: &ValidatedSnapshot,
    host: &str,
    route_label: &str,
    method: &str,
    req: &Request<Incoming>,
) -> RiskEvaluation {
    let rule = snapshot.scoring_for(host).cloned().unwrap_or_default();
    let accept_missing = !req.headers().contains_key(ACCEPT);
    let user_agent_missing = !req.headers().contains_key(USER_AGENT);
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0);
    let signals = RequestSignals {
        method,
        route_label,
        accept_missing,
        user_agent_missing,
        now_ms,
    };
    let mut engine = state.risk_engine.lock().unwrap_or_else(|e| e.into_inner());
    engine.evaluate(&rule, host, &signals)
}

struct TelemetryMeta<'a> {
    host: &'a str,
    method: &'static str,
    snapshot_version: u64,
    started: std::time::Instant,
    outcome: &'static str,
    route_label: &'a str,
    action: &'static str,
    risk: &'a RiskEvaluation,
    source_ip: Option<std::net::IpAddr>,
    geo: Option<&'a lieshees_core::inspection::GeoContext>,
}

fn load_inspection_secret(config: &GuardConfig) -> Result<Option<Vec<u8>>, GuardError> {
    if !config.inspection.enabled {
        return Ok(None);
    }
    let path = config
        .inspection_pseudonym_key_path
        .as_ref()
        .ok_or_else(|| {
            GuardError::Config(ConfigError::Invalid(
                "inspection_pseudonym_key_path is required".into(),
            ))
        })?;
    let bytes = std::fs::read(path).map_err(|e| {
        GuardError::Config(ConfigError::Invalid(format!(
            "failed to read inspection pseudonym key: {e}"
        )))
    })?;
    if bytes.len() == 32 {
        return Ok(Some(bytes));
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        GuardError::Config(ConfigError::Invalid(
            "inspection pseudonym key must be 32 raw bytes or 64 hex characters".into(),
        ))
    })?;
    let trimmed = text.trim();
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes = trimmed.as_bytes();
        let mut key = Vec::with_capacity(32);
        for index in (0..bytes.len()).step_by(2) {
            let Some(hi) = hex_value(bytes[index]) else {
                return Err(GuardError::Config(ConfigError::Invalid(
                    "inspection pseudonym key contains invalid hex".into(),
                )));
            };
            let Some(lo) = hex_value(bytes[index + 1]) else {
                return Err(GuardError::Config(ConfigError::Invalid(
                    "inspection pseudonym key contains invalid hex".into(),
                )));
            };
            key.push((hi << 4) | lo);
        }
        return Ok(Some(key));
    }
    Err(GuardError::Config(ConfigError::Invalid(
        "inspection pseudonym key must be 32 raw bytes or 64 hex characters".into(),
    )))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn single_forwarded_for(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all("x-forwarded-for").iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn inspection_risk(risk: &RiskEvaluation) -> RiskContext {
    let (state, score, reason_ids) = match (risk.state, risk.score) {
        (RiskState::Evaluated, Some(score)) => (
            InspectionRiskState::Evaluated,
            Some((score.clamp(0.0, 1.0) * 1000.0).round() as u16),
            risk.reason_ids
                .iter()
                .filter_map(|id| ReasonId::parse(id).ok())
                .collect(),
        ),
        (RiskState::Unknown, _) => (InspectionRiskState::Unknown, None, Vec::new()),
        _ => (InspectionRiskState::NotEvaluated, None, Vec::new()),
    };
    RiskContext {
        state,
        score,
        reason_ids,
    }
}

fn build_inspection_observation(
    state: &GuardState,
    event_id: &str,
    meta: &TelemetryMeta<'_>,
) -> Option<InspectionObservation> {
    if !state.config.inspection.enabled {
        return None;
    }
    let key_id = state.config.inspection.pseudonym_key_id.as_deref();
    let (source_status, pseudonym_key_id, source_key) = match meta.source_ip {
        Some(ip) if is_private_or_reserved(ip) => (SourceStatus::PrivateOrReserved, None, None),
        Some(ip) => match (&state.inspection_secret, key_id) {
            (Some(secret), Some(key_id)) => match pseudonymous_source_key(secret, key_id, ip) {
                Ok(key) => (SourceStatus::Resolved, Some(key_id.to_owned()), Some(key)),
                Err(_) => (SourceStatus::Unknown, None, None),
            },
            _ => (SourceStatus::Missing, None, None),
        },
        None => (SourceStatus::Missing, None, None),
    };
    let route_label = RouteLabel::parse(meta.route_label).unwrap_or_else(|_| RouteLabel::other());
    let retain_until = state
        .config
        .inspection
        .retention
        .days
        .map(|days| OffsetDateTime::now_utc() + time::Duration::days(i64::from(days)));
    let observation = InspectionObservation {
        schema_version: INSPECTION_SCHEMA_VERSION,
        event_id: event_id.to_owned(),
        source_mode: state.config.inspection.source_mode,
        source_status,
        pseudonym_key_id,
        source_key,
        client_class: Some(ClientClass::Unknown),
        route_label,
        risk: Some(inspection_risk(meta.risk)),
        geo: meta.geo.cloned(),
        retain_until,
    };
    match observation.validate() {
        Ok(()) => Some(observation),
        Err(error) => {
            warn!(%error, "inspection observation invalid; dropping");
            None
        }
    }
}

fn record_telemetry(state: &GuardState, response: &Response<ProxyBody>, meta: TelemetryMeta<'_>) {
    let Some(telemetry) = &state.telemetry else {
        return;
    };
    telemetry.metrics.matched.fetch_add(1, Ordering::Relaxed);
    let Ok(occurred_at) = OffsetDateTime::now_utc().format(&Rfc3339) else {
        telemetry.metrics.lost.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let event_id = uuid::Uuid::new_v4().to_string();
    let inspection = build_inspection_observation(state, &event_id, &meta);
    if inspection.is_some() {
        state
            .counters
            .inspection_observations_total
            .fetch_add(1, Ordering::Relaxed);
    }
    let payload_version = inspection.as_ref().map(|_| 2);
    telemetry.enqueue(Event {
        id: event_id,
        occurred_at,
        hostname: meta.host.to_owned(),
        method: meta.method,
        route_label: meta.route_label.to_owned(),
        status_class: Some(response.status().as_u16() / 100),
        duration_ms: Some(meta.started.elapsed().as_millis().min(u64::MAX as u128) as u64),
        outcome: meta.outcome,
        snapshot_version: meta.snapshot_version,
        action: meta.action,
        risk: meta.risk.score,
        risk_state: meta.risk.state.as_str(),
        rule_ids: meta.risk.reason_ids.clone(),
        payload_version,
        inspection,
    });
}

fn request_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for header in headers.get_all(COOKIE) {
        let Ok(raw) = header.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            if let Some((key, value)) = part.trim().split_once('=') {
                if key.trim() == name && !value.trim().is_empty() {
                    return Some(value.trim().to_owned());
                }
            }
        }
    }
    None
}

fn challenge_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-lieshees_challenge"
    } else {
        "lieshees_challenge"
    }
}

fn clearance_cookie_name(secure: bool) -> &'static str {
    if secure {
        "__Host-lieshees_clearance"
    } else {
        "lieshees_clearance"
    }
}

fn challenge_error(
    status: StatusCode,
    code: &'static str,
    message: &'static str,
) -> Response<ProxyBody> {
    let mut response = json_response(
        status,
        json!({
            "error": {
                "code": code,
                "message": message,
                "details": null,
                "request_id": ""
            }
        }),
    );
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn baseline_security_headers(
    tls: bool,
    config: &SecurityHeadersConfig,
) -> Vec<(HeaderName, HeaderValue)> {
    if !config.enabled {
        return Vec::new();
    }
    let mut headers = vec![
        (
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ),
        (
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ),
    ];
    if let Some(policy) = &config.permissions_policy {
        if let Ok(value) = HeaderValue::from_str(policy) {
            headers.push((HeaderName::from_static("permissions-policy"), value));
        }
    }
    if tls && config.hsts_max_age_secs > 0 {
        let value = if config.hsts_include_subdomains {
            format!("max-age={}; includeSubDomains", config.hsts_max_age_secs)
        } else {
            format!("max-age={}", config.hsts_max_age_secs)
        };
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.push((HeaderName::from_static("strict-transport-security"), value));
        }
    }
    headers
}

fn apply_baseline_security_headers(
    headers: &mut HeaderMap,
    tls: bool,
    config: &SecurityHeadersConfig,
) {
    for (name, value) in baseline_security_headers(tls, config) {
        if !headers.contains_key(&name) {
            headers.insert(name, value);
        }
    }
}

fn challenge_page_response(state: &GuardState, status: StatusCode) -> Response<ProxyBody> {
    let ancestors = state.config.challenge_frame_ancestors.join(",");
    let html =
        include_str!("challenge_page.html").replace("__LIESHEES_ALLOWED_ANCESTORS__", &ancestors);
    let frame_ancestors = if state.config.challenge_frame_ancestors.is_empty() {
        "frame-ancestors 'self'".to_owned()
    } else {
        format!(
            "frame-ancestors 'self' {}",
            state.config.challenge_frame_ancestors.join(" ")
        )
    };
    let csp = format!(
        "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; {frame_ancestors}"
    );
    let bytes = Bytes::from(html);
    let len = bytes.len();
    let mut response = Response::new(full_body(bytes));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_str(&csp).expect("valid CSP header"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    if state.config.tls.is_some() {
        let hsts = if state.config.security_headers.enabled
            && state.config.security_headers.hsts_max_age_secs > 0
        {
            baseline_security_headers(true, &state.config.security_headers)
                .into_iter()
                .find(|(name, _)| name.as_str() == "strict-transport-security")
                .map(|(_, value)| value)
                .unwrap_or_else(|| HeaderValue::from_static("max-age=15552000"))
        } else {
            HeaderValue::from_static("max-age=15552000")
        };
        headers.insert("strict-transport-security", hsts);
    }
    headers.insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&len.to_string()).expect("valid content length"),
    );
    response
}

fn strip_internal_cookies(raw: &str) -> String {
    raw.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter(|part| {
            let name = part
                .split_once('=')
                .map(|(name, _)| name.trim())
                .unwrap_or("");
            !matches!(
                name,
                "lieshees_challenge"
                    | "__Host-lieshees_challenge"
                    | "lieshees_clearance"
                    | "__Host-lieshees_clearance"
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

async fn forward_challenge_api(
    req: Request<Incoming>,
    backend_origin: &str,
    state: &GuardState,
    host: &str,
    peer: SocketAddr,
    path: &str,
) -> Result<Response<ProxyBody>, ProxyError> {
    let (parts, body) = req.into_parts();
    let body_bytes = match read_body_limited(body, state.config.max_body_bytes).await {
        Ok(bytes) => bytes,
        Err(ReadBodyError::TooLarge) => return Err(ProxyError::BodyTooLarge),
        Err(ReadBodyError::Read) => return Err(ProxyError::BadRequest),
    };
    let path_and_query = match parts.uri.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    if !path_and_query.starts_with('/') {
        return Err(ProxyError::BadRequest);
    }
    let uri = format!("{backend_origin}{path_and_query}")
        .parse::<Uri>()
        .map_err(|e| ProxyError::Upstream(format!("invalid challenge backend URI: {e}")))?;
    let authority = uri
        .authority()
        .ok_or_else(|| ProxyError::Upstream("missing challenge backend authority".into()))?
        .as_str()
        .to_owned();
    let mut out_headers = HeaderMap::new();
    let conn_tokens = connection_tokens(&parts.headers);
    for (name, value) in parts.headers.iter() {
        if is_request_stripped(name) || is_hop_by_hop(name, &conn_tokens) {
            continue;
        }
        out_headers.append(name.clone(), value.clone());
    }
    out_headers.insert(
        HOST,
        HeaderValue::from_str(&authority)
            .map_err(|e| ProxyError::Upstream(format!("invalid challenge Host header: {e}")))?,
    );
    out_headers.insert(
        HeaderName::from_static("x-lieshees-challenge-host"),
        HeaderValue::from_str(host)
            .map_err(|e| ProxyError::Upstream(format!("invalid challenge host header: {e}")))?,
    );
    out_headers.insert(
        HeaderName::from_static("x-lieshees-client-ip"),
        HeaderValue::from_str(&peer.ip().to_string())
            .map_err(|e| ProxyError::Upstream(format!("invalid client IP header: {e}")))?,
    );
    let mut out_req = Request::new(Full::new(body_bytes));
    *out_req.method_mut() = parts.method;
    *out_req.uri_mut() = uri;
    *out_req.version_mut() = Version::HTTP_11;
    *out_req.headers_mut() = out_headers;
    let upstream_resp = state
        .client
        .request(out_req)
        .await
        .map_err(|e| ProxyError::Upstream(e.to_string()))?;
    let (rparts, rbody) = upstream_resp.into_parts();
    let rconn = connection_tokens(&rparts.headers);
    let mut resp_headers = HeaderMap::new();
    for (name, value) in rparts.headers.iter() {
        if is_hop_by_hop(name, &rconn) {
            continue;
        }
        resp_headers.append(name.clone(), value.clone());
    }
    let mut response = Response::new(rbody.map_err(std::io::Error::other).boxed_unsync());
    *response.status_mut() = rparts.status;
    *response.version_mut() = Version::HTTP_11;
    apply_baseline_security_headers(
        &mut resp_headers,
        state.config.tls.is_some(),
        &state.config.security_headers,
    );
    *response.headers_mut() = resp_headers;
    Ok(response)
}

enum ProxyError {
    BodyTooLarge,
    BadRequest,
    Upstream(String),
}

enum ReadBodyError {
    TooLarge,
    Read,
}

async fn forward_request(
    req: Request<Incoming>,
    upstream_origin: &str,
    state: &GuardState,
    path: &str,
) -> Result<Response<ProxyBody>, ProxyError> {
    let (parts, body) = req.into_parts();
    let body_bytes = match read_body_limited(body, state.config.max_body_bytes).await {
        Ok(bytes) => bytes,
        Err(ReadBodyError::TooLarge) => return Err(ProxyError::BodyTooLarge),
        Err(ReadBodyError::Read) => return Err(ProxyError::BadRequest),
    };
    let path_and_query = match parts.uri.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    if !path_and_query.starts_with('/') {
        return Err(ProxyError::BadRequest);
    }
    let uri = format!("{upstream_origin}{path_and_query}")
        .parse::<Uri>()
        .map_err(|e| ProxyError::Upstream(format!("invalid upstream URI: {e}")))?;
    let authority = uri
        .authority()
        .ok_or_else(|| ProxyError::Upstream("missing upstream authority".into()))?
        .as_str()
        .to_owned();

    let mut out_headers = HeaderMap::new();
    let conn_tokens = connection_tokens(&parts.headers);
    for (name, value) in parts.headers.iter() {
        if is_request_stripped(name) || is_hop_by_hop(name, &conn_tokens) {
            continue;
        }
        if name == COOKIE {
            if let Ok(text) = value.to_str() {
                let filtered = strip_internal_cookies(text);
                if !filtered.is_empty() {
                    if let Ok(value) = HeaderValue::from_str(&filtered) {
                        out_headers.append(COOKIE, value);
                    }
                }
            }
            continue;
        }
        out_headers.append(name.clone(), value.clone());
    }
    let host_value = HeaderValue::from_str(&authority)
        .map_err(|e| ProxyError::Upstream(format!("invalid upstream host header: {e}")))?;
    out_headers.insert(HOST, host_value);

    let mut out_req = Request::new(Full::new(body_bytes));
    *out_req.method_mut() = parts.method;
    *out_req.uri_mut() = uri;
    *out_req.version_mut() = Version::HTTP_11;
    *out_req.headers_mut() = out_headers;

    let upstream_resp = state
        .client
        .request(out_req)
        .await
        .map_err(|e| ProxyError::Upstream(e.to_string()))?;
    let (rparts, rbody) = upstream_resp.into_parts();
    let rconn = connection_tokens(&rparts.headers);
    let mut resp_headers = HeaderMap::new();
    for (name, value) in rparts.headers.iter() {
        if is_hop_by_hop(name, &rconn) {
            continue;
        }
        resp_headers.append(name.clone(), value.clone());
    }

    let mut response = Response::new(rbody.map_err(std::io::Error::other).boxed_unsync());
    *response.status_mut() = rparts.status;
    *response.version_mut() = Version::HTTP_11;
    apply_baseline_security_headers(
        &mut resp_headers,
        state.config.tls.is_some(),
        &state.config.security_headers,
    );
    *response.headers_mut() = resp_headers;
    Ok(response)
}

async fn read_body_limited(mut body: Incoming, limit: usize) -> Result<Bytes, ReadBodyError> {
    let mut buf = BytesMut::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| ReadBodyError::Read)?;
        if let Ok(data) = frame.into_data() {
            if buf.len().saturating_add(data.len()) > limit {
                return Err(ReadBodyError::TooLarge);
            }
            buf.extend_from_slice(&data);
        }
    }
    Ok(buf.freeze())
}

const HOP_BY_HOP_NAMES: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

fn connection_tokens(headers: &HeaderMap) -> std::collections::HashSet<HeaderName> {
    let mut tokens = std::collections::HashSet::new();
    for value in headers.get_all(CONNECTION).iter() {
        let Ok(text) = value.to_str() else { continue };
        for token in text.split(',') {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            if let Ok(name) = HeaderName::from_bytes(token.to_ascii_lowercase().as_bytes()) {
                tokens.insert(name);
            }
        }
    }
    tokens
}

fn is_hop_by_hop(
    name: &HeaderName,
    connection_nominated: &std::collections::HashSet<HeaderName>,
) -> bool {
    connection_nominated.contains(name)
        || HOP_BY_HOP_NAMES
            .iter()
            .any(|candidate| name.as_str().eq_ignore_ascii_case(candidate))
}

fn is_request_stripped(name: &HeaderName) -> bool {
    name == HOST
        || name == CONTENT_LENGTH
        || name == EXPECT
        || name.as_str().starts_with("x-lieshees-")
        || matches!(
            name.as_str(),
            "forwarded"
                | "x-forwarded-for"
                | "x-forwarded-host"
                | "x-forwarded-proto"
                | "x-forwarded-port"
                | "x-real-ip"
        )
}

fn requests_upgrade(headers: &HeaderMap) -> bool {
    headers.contains_key(UPGRADE)
        || connection_tokens(headers).contains(&HeaderName::from_static("upgrade"))
}

fn single_host_header(headers: &HeaderMap) -> Result<&str, ()> {
    let mut values = headers.get_all(HOST).iter();
    let first = values.next().ok_or(())?;
    if values.next().is_some() {
        return Err(());
    }
    first.to_str().map_err(|_| ())
}

fn handle_status(req: Request<Incoming>, state: Arc<GuardState>) -> Response<ProxyBody> {
    if req.method() != Method::GET {
        return error_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
    }
    match req.uri().path() {
        "/health/live" => json_response(StatusCode::OK, json!({"status": "live"})),
        "/health/ready" => {
            let snapshot = state.snapshot.current();
            let now = OffsetDateTime::now_utc();
            if snapshot.is_expired(now) {
                json_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({
                        "status": "not_ready",
                        "reason": "snapshot_expired",
                        "snapshot_version": snapshot.version(),
                    }),
                )
            } else {
                json_response(
                    StatusCode::OK,
                    json!({
                        "status": "ready",
                        "snapshot_version": snapshot.version(),
                        "snapshot_expires_at": snapshot
                            .expires_at()
                            .format(&Rfc3339)
                            .unwrap_or_default(),
                        "domains": snapshot.domain_count(),
                    }),
                )
            }
        }
        "/metrics" => metrics_response(&state),
        _ => error_response(StatusCode::NOT_FOUND, "Not found"),
    }
}

fn metrics_response(state: &GuardState) -> Response<ProxyBody> {
    let snapshot = state.snapshot.current();
    let expired = u8::from(snapshot.is_expired(OffsetDateTime::now_utc()));
    let c = &state.counters;
    let body = format!(
        "lieshees_snapshot_version {}\n\
         lieshees_snapshot_expired {}\n\
         lieshees_domains {}\n\
         lieshees_requests_total {}\n\
         lieshees_unknown_host_total {}\n\
         lieshees_host_sni_mismatch_total {}\n\
         lieshees_authority_mismatch_total {}\n\
         lieshees_concurrency_rejected_total {}\n\
         lieshees_body_too_large_total {}\n\
         lieshees_upstream_errors_total {}\n\
         lieshees_timeouts_total {}\n\
         lieshees_connection_limit_rejections_total {}\n\
         lieshees_tls_handshake_failures_total {}\n\
         lieshees_challenges_served_total {}\n\
         lieshees_challenge_exempted_total {}\n\
         lieshees_challenge_api_requests_total {}\n\
         lieshees_challenge_api_errors_total {}\n\
         lieshees_clearance_accepted_total {}\n\
         lieshees_clearance_rejected_total {}\n\
         lieshees_clearance_replay_rejected_total {}\n\
         lieshees_inspection_enabled {}\n\
         lieshees_inspection_observations_total {}\n\
         lieshees_geoip_ok_total {}\n\
         lieshees_geoip_private_or_reserved_total {}\n\
         lieshees_geoip_missing_db_total {}\n\
         lieshees_geoip_stale_db_total {}\n\
         lieshees_geoip_lookup_failed_total {}\n\
         lieshees_geoip_not_attempted_total {}\n\
         lieshees_geoip_unknown_total {}\n",
        snapshot.version(),
        expired,
        snapshot.domain_count(),
        c.requests_total.load(Ordering::Relaxed),
        c.unknown_host_total.load(Ordering::Relaxed),
        c.host_sni_mismatch_total.load(Ordering::Relaxed),
        c.authority_mismatch_total.load(Ordering::Relaxed),
        c.concurrency_rejected_total.load(Ordering::Relaxed),
        c.body_too_large_total.load(Ordering::Relaxed),
        c.upstream_errors_total.load(Ordering::Relaxed),
        c.timeouts_total.load(Ordering::Relaxed),
        c.connection_limit_rejections_total.load(Ordering::Relaxed),
        c.tls_handshake_failures_total.load(Ordering::Relaxed),
        c.challenges_served_total.load(Ordering::Relaxed),
        c.challenge_exempted_total.load(Ordering::Relaxed),
        c.challenge_api_requests_total.load(Ordering::Relaxed),
        c.challenge_api_errors_total.load(Ordering::Relaxed),
        c.clearance_accepted_total.load(Ordering::Relaxed),
        c.clearance_rejected_total.load(Ordering::Relaxed),
        c.clearance_replay_rejected_total.load(Ordering::Relaxed),
        u8::from(state.config.inspection.enabled),
        c.inspection_observations_total.load(Ordering::Relaxed),
        c.geoip_ok_total.load(Ordering::Relaxed),
        c.geoip_private_or_reserved_total.load(Ordering::Relaxed),
        c.geoip_missing_db_total.load(Ordering::Relaxed),
        c.geoip_stale_db_total.load(Ordering::Relaxed),
        c.geoip_lookup_failed_total.load(Ordering::Relaxed),
        c.geoip_not_attempted_total.load(Ordering::Relaxed),
        c.geoip_unknown_total.load(Ordering::Relaxed),
    );
    let body = if let Some(telemetry) = &state.telemetry {
        format!("{body}lieshees_telemetry_matched_total {}\nlieshees_telemetry_queued {}\nlieshees_telemetry_accepted_total {}\nlieshees_telemetry_lost_total {}\nlieshees_telemetry_unknown_total {}\n",
            telemetry.metrics.matched.load(Ordering::Relaxed),
            telemetry.queued(),
            telemetry.metrics.accepted.load(Ordering::Relaxed),
            telemetry.metrics.lost.load(Ordering::Relaxed),
            telemetry.metrics.unknown.load(Ordering::Relaxed))
    } else {
        format!("{body}lieshees_telemetry_matched_total 0\nlieshees_telemetry_queued 0\nlieshees_telemetry_accepted_total 0\nlieshees_telemetry_lost_total 0\nlieshees_telemetry_unknown_total 0\n")
    };
    let m = state.telemetry.as_ref().map(|t| &t.metrics);
    let metric = |f: fn(&crate::telemetry::Metrics) -> &AtomicU64| {
        m.map_or(0, |m| f(m).load(Ordering::Relaxed))
    };
    let body = format!("{body}lieshees_telemetry_enabled {}\nlieshees_telemetry_spool_enabled {}\nlieshees_telemetry_spool_depth {}\nlieshees_telemetry_spool_committed_total {}\nlieshees_telemetry_spool_replayed_total {}\nlieshees_telemetry_spool_failures_total {}\nlieshees_telemetry_spool_full_total {}\nlieshees_telemetry_spool_invalid_total {}\nlieshees_telemetry_ingress_full_total {}\nlieshees_telemetry_delivery_failures_total {}\nlieshees_telemetry_delivery_uncertain_total {}\n",
        u8::from(state.telemetry.is_some()), u8::from(state.telemetry.is_some() && state.config.telemetry_spool_path.is_some()),
        metric(|m| &m.spool_depth), metric(|m| &m.spool_committed),
        metric(|m| &m.spool_replayed), metric(|m| &m.spool_failures),
        metric(|m| &m.spool_full), metric(|m| &m.spool_invalid),
        metric(|m| &m.ingress_full), metric(|m| &m.delivery_failures),
        metric(|m| &m.delivery_uncertain));
    let mut response = Response::new(full_body(Bytes::from(body)));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4"),
    );
    response
}

fn json_response(status: StatusCode, value: serde_json::Value) -> Response<ProxyBody> {
    let bytes = Bytes::from(value.to_string());
    let len = bytes.len();
    let mut response = Response::new(full_body(bytes));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response.headers_mut().insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&len.to_string()).expect("valid content length"),
    );
    response
}

fn error_response(status: StatusCode, message: &'static str) -> Response<ProxyBody> {
    let bytes = Bytes::from_static(message.as_bytes());
    let len = bytes.len();
    let mut response = Response::new(full_body(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response.headers_mut().insert(
        CONTENT_LENGTH,
        HeaderValue::from_str(&len.to_string()).expect("valid content length"),
    );
    response
}

fn full_body(bytes: Bytes) -> ProxyBody {
    Full::new(bytes)
        .map_err(|never: Infallible| -> std::io::Error { match never {} })
        .boxed_unsync()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_security_headers_preserve_upstream_and_gate_hsts_on_tls() {
        let config = SecurityHeadersConfig {
            enabled: true,
            hsts_max_age_secs: 31_536_000,
            hsts_include_subdomains: true,
            permissions_policy: Some("camera=(), microphone=()".into()),
        };
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-content-type-options",
            HeaderValue::from_static("application-value"),
        );
        headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
        apply_baseline_security_headers(&mut headers, false, &config);
        assert_eq!(
            headers.get("x-content-type-options").unwrap(),
            "application-value"
        );
        assert_eq!(headers.get("referrer-policy").unwrap(), "no-referrer");
        assert_eq!(
            headers.get("permissions-policy").unwrap(),
            "camera=(), microphone=()"
        );
        assert!(!headers.contains_key("strict-transport-security"));
        assert_eq!(headers.get_all("x-content-type-options").iter().count(), 1);

        apply_baseline_security_headers(&mut headers, true, &config);
        assert_eq!(
            headers.get("strict-transport-security").unwrap(),
            "max-age=31536000; includeSubDomains"
        );
        assert_eq!(
            headers.get_all("strict-transport-security").iter().count(),
            1
        );
    }

    #[test]
    fn baseline_security_headers_are_disabled_by_default() {
        let mut headers = HeaderMap::new();
        apply_baseline_security_headers(&mut headers, true, &SecurityHeadersConfig::default());
        assert!(headers.is_empty());
    }

    #[tokio::test]
    async fn connection_timeout_still_drains_telemetry_after_abort() {
        let mut connections = JoinSet::new();
        let mut background = JoinSet::new();
        let (dropped, mut observed_drop) = tokio::sync::oneshot::channel::<()>();
        connections.spawn(async move {
            let _drop_signal = dropped;
            std::future::pending::<()>().await;
        });
        let (shutdown, mut rx) = watch::channel(false);
        let (completed, result) = tokio::sync::oneshot::channel();
        background.spawn(async move {
            rx.changed().await.unwrap();
            assert!(matches!(
                observed_drop.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Closed)
            ));
            let _ = completed.send(());
        });
        drain_tasks(
            &mut connections,
            &mut background,
            &shutdown,
            Duration::from_millis(20),
        )
        .await;
        result.await.unwrap();
    }

    #[test]
    fn replay_cache_pins_nonce_to_binding_and_stays_bounded() {
        let cache = ReplayCache::default();
        let nonce = uuid::Uuid::new_v4().to_string();
        let binding_a = uuid::Uuid::new_v4().to_string();
        let binding_b = uuid::Uuid::new_v4().to_string();
        assert!(cache.accept(&nonce, &binding_a, 200, 100));
        assert!(cache.accept(&nonce, &binding_a, 200, 101));
        assert!(!cache.accept(&nonce, &binding_b, 200, 102));
        for index in 0..(REPLAY_CACHE_MAX + 32) {
            let nonce = format!("nonce-{index}");
            assert!(cache.accept(&nonce, "binding", 10_000, 100));
        }
        let inner = cache.inner.lock().unwrap();
        assert!(inner.entries.len() <= REPLAY_CACHE_MAX);
        assert!(inner.order.len() <= REPLAY_CACHE_MAX);
    }

    #[test]
    fn strips_only_internal_cookies() {
        let stripped = strip_internal_cookies(
            "session=keep; lieshees_challenge=secret; __Host-lieshees_clearance=tok; other=1",
        );
        assert_eq!(stripped, "session=keep; other=1");
    }
}
