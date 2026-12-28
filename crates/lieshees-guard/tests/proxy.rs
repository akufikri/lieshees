use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Request, Response};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use lieshees_guard::{start, GuardConfig, GuardError, SecurityHeadersConfig, TlsFiles};
use time::format_description::well_known::Rfc3339;
use time::{Duration as TimeDuration, OffsetDateTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::TlsConnector;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lieshees-guard-test-{}-{nanos}-{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct RawResponse {
    status: u16,
    head: String,
    body: String,
}

fn parse_raw_response(bytes: &[u8]) -> RawResponse {
    let text = String::from_utf8_lossy(bytes);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("no header separator in response: {text:?}"));
    let status = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    RawResponse {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

async fn raw_http(addr: SocketAddr, request: &str) -> RawResponse {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    parse_raw_response(&buf)
}

fn get_request(host: &str, path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
}

fn snapshot_json(version: u64, domains: &[(&str, SocketAddr)]) -> String {
    let expires = (OffsetDateTime::now_utc() + TimeDuration::hours(1))
        .format(&Rfc3339)
        .unwrap();
    let routes: Vec<String> = domains
        .iter()
        .map(|(host, upstream)| {
            format!(r#"{{"hostname":"{host}","upstream":"http://{upstream}"}}"#)
        })
        .collect();
    format!(
        r#"{{"version":{version},"expires_at":"{expires}","domains":[{}]}}"#,
        routes.join(",")
    )
}

fn write_snapshot(path: &Path, version: u64, domains: &[(&str, SocketAddr)]) {
    std::fs::write(path, snapshot_json(version, domains)).unwrap();
}

fn config(snapshot_path: PathBuf, tls: Option<TlsFiles>) -> GuardConfig {
    GuardConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        status_bind: "127.0.0.1:0".parse().unwrap(),
        snapshot_path,
        tls,
        max_body_bytes: 1024,
        max_header_bytes: 16 * 1024,
        max_headers: 100,
        max_concurrent_requests: 64,
        max_connections: 128,
        header_read_timeout_ms: 2_000,
        upstream_timeout_ms: 1_000,
        snapshot_poll_ms: 50,
        shutdown_grace_ms: 1_000,
        challenge_backend_url: None,
        challenge_frame_ancestors: Vec::new(),
        telemetry_url: None,
        telemetry_token_path: None,
        telemetry_spool_path: None,
        security_headers: SecurityHeadersConfig::default(),
        inspection: lieshees_core::inspection::InspectionConfig::default(),
        inspection_pseudonym_key_path: None,
    }
}

struct EchoUpstream {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Drop for EchoUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn header_or(headers: &HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string()
}

async fn spawn_echo_upstream(label: &'static str) -> EchoUpstream {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_for_loop = hits.clone();
    let task = tokio::spawn(async move {
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(value) => value,
                Err(_) => break,
            };
            let hits = hits_for_loop.clone();
            tokio::spawn(async move {
                let service = service_fn(move |req: Request<Incoming>| {
                    let hits = hits.clone();
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        let (parts, body) = req.into_parts();
                        let body = body
                            .collect()
                            .await
                            .map(|collected| collected.to_bytes())
                            .unwrap_or_default();
                        let text = format!(
                            "{label}|host={}|path={}|xff={}|xhop={}|body={}",
                            header_or(&parts.headers, "host"),
                            parts
                                .uri
                                .path_and_query()
                                .map(|value| value.as_str())
                                .unwrap_or(""),
                            header_or(&parts.headers, "x-forwarded-for"),
                            header_or(&parts.headers, "x-secret-hop"),
                            String::from_utf8_lossy(&body),
                        );
                        let len = text.len();
                        let mut response = Response::new(Full::new(Bytes::from(text)));
                        response.headers_mut().insert(
                            "content-length",
                            HeaderValue::from_str(&len.to_string()).unwrap(),
                        );
                        Ok::<_, std::convert::Infallible>(response)
                    }
                });
                let builder = hyper::server::conn::http1::Builder::new();
                let _ = builder
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    EchoUpstream { addr, hits, task }
}

async fn spawn_slow_upstream(delay: Duration) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                drop(stream);
            });
        }
    });
    (addr, task)
}

#[tokio::test]
async fn routes_domains_and_rejects_unknown_host() {
    let tmp = TempDir::new();
    let upstream_a = spawn_echo_upstream("upstream-a").await;
    let upstream_b = spawn_echo_upstream("upstream-b").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(
        &snapshot_path,
        1,
        &[("a.test", upstream_a.addr), ("b.test", upstream_b.addr)],
    );
    let guard = start(config(snapshot_path, None)).await.unwrap();

    let response = raw_http(
        guard.public_addr(),
        "GET /hello?x=1 HTTP/1.1\r\n\
         Host: a.test\r\n\
         Connection: close, x-secret-hop\r\n\
         X-Secret-Hop: leak\r\n\
         X-Forwarded-For: 1.2.3.4\r\n\r\n",
    )
    .await;
    assert_eq!(response.status, 200, "headers: {}", response.head);
    assert!(
        response.body.starts_with("upstream-a|"),
        "{}",
        response.body
    );
    assert!(
        response.body.contains("path=/hello?x=1"),
        "{}",
        response.body
    );
    assert!(response.body.contains("xff=|"), "{}", response.body);
    assert!(response.body.contains("xhop=|"), "{}", response.body);
    assert!(!response.body.contains("leak"), "{}", response.body);

    let response_b = raw_http(guard.public_addr(), &get_request("b.test", "/other")).await;
    assert_eq!(response_b.status, 200, "headers: {}", response_b.head);
    assert!(
        response_b.body.starts_with("upstream-b|"),
        "{}",
        response_b.body
    );

    let absolute_ok = raw_http(
        guard.public_addr(),
        "GET http://a.test/abs HTTP/1.1\r\nHost: a.test\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(absolute_ok.status, 200, "headers: {}", absolute_ok.head);
    assert!(
        absolute_ok.body.starts_with("upstream-a|"),
        "{}",
        absolute_ok.body
    );
    assert!(
        absolute_ok.body.contains("path=/abs"),
        "{}",
        absolute_ok.body
    );

    let hits_a = upstream_a.hits.load(Ordering::SeqCst);
    let hits_b = upstream_b.hits.load(Ordering::SeqCst);
    let unknown = raw_http(guard.public_addr(), &get_request("unknown.test", "/")).await;
    assert_eq!(unknown.status, 421);
    assert_eq!(upstream_a.hits.load(Ordering::SeqCst), hits_a);
    assert_eq!(upstream_b.hits.load(Ordering::SeqCst), hits_b);

    let absolute_conflict = raw_http(
        guard.public_addr(),
        "GET http://b.test/conflict HTTP/1.1\r\nHost: a.test\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(absolute_conflict.status, 421);
    assert_eq!(upstream_a.hits.load(Ordering::SeqCst), hits_a);
    assert_eq!(upstream_b.hits.load(Ordering::SeqCst), hits_b);

    let duplicate_host = raw_http(
        guard.public_addr(),
        "GET / HTTP/1.1\r\nHost: a.test\r\nHost: b.test\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(duplicate_host.status, 400);
    assert_eq!(upstream_a.hits.load(Ordering::SeqCst), hits_a);
    assert_eq!(upstream_b.hits.load(Ordering::SeqCst), hits_b);

    let bad_host = raw_http(guard.public_addr(), &get_request("bad_host", "/")).await;
    assert_eq!(bad_host.status, 400);

    let connect = raw_http(
        guard.public_addr(),
        "CONNECT a.test:443 HTTP/1.1\r\nHost: a.test\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(connect.status, 501);

    let upgrade = raw_http(
        guard.public_addr(),
        "GET / HTTP/1.1\r\nHost: a.test\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n",
    )
    .await;
    assert_eq!(upgrade.status, 501);

    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn enforces_body_limit_before_contacting_upstream() {
    let tmp = TempDir::new();
    let upstream = spawn_echo_upstream("upstream-a").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 1, &[("a.test", upstream.addr)]);
    let mut cfg = config(snapshot_path, None);
    cfg.max_body_bytes = 32;
    let guard = start(cfg).await.unwrap();

    let big = "x".repeat(64);
    let request = format!(
        "POST /upload HTTP/1.1\r\nHost: a.test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        big.len(),
        big
    );
    let response = raw_http(guard.public_addr(), &request).await;
    assert_eq!(response.status, 413);
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 0);

    let small = "hello";
    let request = format!(
        "POST /upload HTTP/1.1\r\nHost: a.test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        small.len(),
        small
    );
    let response = raw_http(guard.public_addr(), &request).await;
    assert_eq!(response.status, 200, "headers: {}", response.head);
    assert!(response.body.contains("body=hello"), "{}", response.body);

    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn upstream_timeout_returns_504() {
    let tmp = TempDir::new();
    let (slow_addr, slow_task) = spawn_slow_upstream(Duration::from_secs(5)).await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 1, &[("a.test", slow_addr)]);
    let mut cfg = config(snapshot_path, None);
    cfg.upstream_timeout_ms = 100;
    let guard = start(cfg).await.unwrap();

    let response = raw_http(guard.public_addr(), &get_request("a.test", "/")).await;
    assert_eq!(response.status, 504);
    slow_task.abort();
    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn hot_reloads_valid_snapshot_and_keeps_active_on_invalid() {
    let tmp = TempDir::new();
    let upstream_a = spawn_echo_upstream("upstream-a").await;
    let upstream_b = spawn_echo_upstream("upstream-b").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 1, &[("a.test", upstream_a.addr)]);
    let guard = start(config(snapshot_path.clone(), None)).await.unwrap();

    std::fs::write(&snapshot_path, "{ invalid json").unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let response = raw_http(guard.public_addr(), &get_request("a.test", "/")).await;
    assert_eq!(
        response.status, 200,
        "invalid reload must keep old snapshot"
    );

    write_snapshot(&snapshot_path, 2, &[("b.test", upstream_b.addr)]);
    let mut reloaded = false;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let response = raw_http(guard.public_addr(), &get_request("b.test", "/")).await;
        if response.status == 200 && response.body.starts_with("upstream-b|") {
            reloaded = true;
            break;
        }
    }
    assert!(reloaded, "valid snapshot should activate");

    let old_domain = raw_http(guard.public_addr(), &get_request("a.test", "/")).await;
    assert_eq!(old_domain.status, 421);

    let metrics = raw_http(
        guard.status_addr(),
        "GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(metrics.status, 200);
    assert!(
        metrics.body.contains("lieshees_snapshot_version 2"),
        "{}",
        metrics.body
    );

    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn status_endpoints_report_health_readiness_and_metrics() {
    let tmp = TempDir::new();
    let upstream = spawn_echo_upstream("upstream-a").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 7, &[("a.test", upstream.addr)]);
    let guard = start(config(snapshot_path, None)).await.unwrap();
    let status_addr = guard.status_addr();

    let live = raw_http(status_addr, &get_request("localhost", "/health/live")).await;
    assert_eq!(live.status, 200);
    assert!(live.body.contains("\"live\""), "{}", live.body);

    let ready = raw_http(status_addr, &get_request("localhost", "/health/ready")).await;
    assert_eq!(ready.status, 200);
    assert!(
        ready.body.contains("\"snapshot_version\":7"),
        "{}",
        ready.body
    );
    assert!(ready.body.contains("\"domains\":1"), "{}", ready.body);

    let metrics = raw_http(status_addr, &get_request("localhost", "/metrics")).await;
    assert_eq!(metrics.status, 200);
    assert!(metrics.body.contains("lieshees_snapshot_version 7"));

    let missing = raw_http(status_addr, &get_request("localhost", "/nope")).await;
    assert_eq!(missing.status, 404);

    let post = raw_http(
        status_addr,
        "POST /health/live HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
    )
    .await;
    assert_eq!(post.status, 405);

    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_expired_snapshot_at_startup() {
    let tmp = TempDir::new();
    let snapshot_path = tmp.path().join("snapshot.json");
    let expired = r#"{"version":1,"expires_at":"2020-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9"}]}"#;
    std::fs::write(&snapshot_path, expired).unwrap();
    let result = start(config(snapshot_path, None)).await;
    assert!(
        matches!(result, Err(GuardError::SnapshotExpired(_))),
        "expected SnapshotExpired"
    );
}

fn test_ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[allow(deprecated)]
    {
        Arc::new(rustls::crypto::ring::default_provider())
    }
}

async fn tls_connect(
    connector: &TlsConnector,
    addr: SocketAddr,
    name: &str,
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let tcp = TcpStream::connect(addr).await?;
    let server_name = rustls::pki_types::ServerName::try_from(name.to_string()).unwrap();
    connector.connect(server_name, tcp).await
}

async fn tls_request(
    connector: &TlsConnector,
    addr: SocketAddr,
    sni: &str,
    host: &str,
    path: &str,
) -> std::io::Result<RawResponse> {
    let mut stream = tls_connect(connector, addr, sni).await?;
    let request = get_request(host, path);
    stream.write_all(request.as_bytes()).await?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await?;
    Ok(parse_raw_response(&buf))
}

#[tokio::test]
async fn terminates_tls_and_binds_sni_to_host() {
    let tmp = TempDir::new();
    let upstream_a = spawn_echo_upstream("upstream-a").await;
    let upstream_b = spawn_echo_upstream("upstream-b").await;
    let certified = rcgen::generate_simple_self_signed(vec![
        "a.test".to_string(),
        "b.test".to_string(),
        "evil.test".to_string(),
    ])
    .unwrap();
    let cert_der = certified.cert.der().clone();
    let cert_path = tmp.path().join("cert.pem");
    let key_path = tmp.path().join("key.pem");
    std::fs::write(&cert_path, certified.cert.pem()).unwrap();
    std::fs::write(&key_path, certified.signing_key.serialize_pem()).unwrap();

    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(
        &snapshot_path,
        1,
        &[("a.test", upstream_a.addr), ("b.test", upstream_b.addr)],
    );
    let mut guard_config = config(
        snapshot_path,
        Some(TlsFiles {
            cert_path,
            key_path,
        }),
    );
    guard_config.security_headers = SecurityHeadersConfig {
        enabled: true,
        hsts_max_age_secs: 31_536_000,
        hsts_include_subdomains: true,
        permissions_policy: None,
    };
    let guard = start(guard_config).await.unwrap();

    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert_der).unwrap();
    let client_config = rustls::ClientConfig::builder_with_provider(test_ring_provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(client_config));
    let addr = guard.public_addr();

    let response_a = tls_request(&connector, addr, "a.test", "a.test", "/secure")
        .await
        .unwrap();
    assert_eq!(response_a.status, 200, "headers: {}", response_a.head);
    let lower_head = response_a.head.to_ascii_lowercase();
    assert!(lower_head.contains("strict-transport-security: max-age=31536000; includesubdomains"));
    assert!(lower_head.contains("x-content-type-options: nosniff"));
    assert!(lower_head.contains("referrer-policy: strict-origin-when-cross-origin"));
    assert!(
        response_a.body.starts_with("upstream-a|"),
        "{}",
        response_a.body
    );
    let response_b = tls_request(&connector, addr, "b.test", "b.test", "/secure")
        .await
        .unwrap();
    assert_eq!(response_b.status, 200, "headers: {}", response_b.head);
    assert!(
        response_b.body.starts_with("upstream-b|"),
        "{}",
        response_b.body
    );

    let hits_a = upstream_a.hits.load(Ordering::SeqCst);
    let hits_b = upstream_b.hits.load(Ordering::SeqCst);
    let mismatch = tls_request(&connector, addr, "a.test", "b.test", "/mismatch")
        .await
        .unwrap();
    assert_eq!(mismatch.status, 421);
    assert_eq!(upstream_a.hits.load(Ordering::SeqCst), hits_a);
    assert_eq!(upstream_b.hits.load(Ordering::SeqCst), hits_b);

    let reverse_mismatch = tls_request(&connector, addr, "b.test", "a.test", "/mismatch")
        .await
        .unwrap();
    assert_eq!(reverse_mismatch.status, 421);
    assert_eq!(upstream_a.hits.load(Ordering::SeqCst), hits_a);
    assert_eq!(upstream_b.hits.load(Ordering::SeqCst), hits_b);

    let unknown_sni = tls_connect(&connector, addr, "evil.test").await;
    assert!(
        unknown_sni.is_err(),
        "unknown SNI must fail handshake despite cert SAN"
    );
    assert_eq!(upstream_a.hits.load(Ordering::SeqCst), hits_a);
    assert_eq!(upstream_b.hits.load(Ordering::SeqCst), hits_b);

    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn baseline_security_headers_apply_but_never_hsts_on_plain_http() {
    let tmp = TempDir::new();
    let upstream = spawn_echo_upstream("upstream-a").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 1, &[("a.test", upstream.addr)]);
    let mut guard_config = config(snapshot_path, None);
    guard_config.security_headers = SecurityHeadersConfig {
        enabled: true,
        hsts_max_age_secs: 31_536_000,
        hsts_include_subdomains: true,
        permissions_policy: Some("camera=(), microphone=()".into()),
    };
    let guard = start(guard_config).await.unwrap();

    let response = raw_http(guard.public_addr(), &get_request("a.test", "/")).await;
    assert_eq!(response.status, 200, "headers: {}", response.head);
    let lower_head = response.head.to_ascii_lowercase();
    assert!(lower_head.contains("x-content-type-options: nosniff"));
    assert!(lower_head.contains("referrer-policy: strict-origin-when-cross-origin"));
    assert!(lower_head.contains("permissions-policy: camera=(), microphone=()"));
    assert!(!lower_head.contains("strict-transport-security"));
    assert_eq!(lower_head.matches("x-content-type-options:").count(), 1);

    guard.shutdown().await.unwrap();
}

#[tokio::test]
async fn graceful_shutdown_closes_public_listener() {
    let tmp = TempDir::new();
    let upstream = spawn_echo_upstream("upstream-a").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 1, &[("a.test", upstream.addr)]);
    let guard = start(config(snapshot_path, None)).await.unwrap();
    let public_addr = guard.public_addr();

    let response = raw_http(public_addr, &get_request("a.test", "/")).await;
    assert_eq!(response.status, 200);
    guard.shutdown().await.unwrap();

    assert!(
        TcpStream::connect(public_addr).await.is_err(),
        "listener should be closed after shutdown"
    );
}

fn inspection_config(trusted: bool) -> lieshees_core::inspection::InspectionConfig {
    let mut inspection = lieshees_core::inspection::InspectionConfig {
        enabled: true,
        source_mode: lieshees_core::inspection::InspectionSourceMode::Pseudonymous,
        trusted_proxies: if trusted {
            vec!["127.0.0.1".parse().unwrap()]
        } else {
            Vec::new()
        },
        pseudonym_key_id: Some("insp-v1".into()),
        ..lieshees_core::inspection::InspectionConfig::default()
    };
    inspection.retention.days = Some(30);
    inspection
}

#[tokio::test]
async fn geoip_missing_corrupt_and_spoofed_headers_keep_proxying() {
    let tmp = TempDir::new();
    let upstream = spawn_echo_upstream("upstream-a").await;
    let snapshot_path = tmp.path().join("snapshot.json");
    write_snapshot(&snapshot_path, 1, &[("a.test", upstream.addr)]);
    let inspection_key_path = tmp.path().join("inspection.key");
    std::fs::write(&inspection_key_path, [7u8; 32]).unwrap();

    let mut missing_config = config(snapshot_path.clone(), None);
    missing_config.inspection = inspection_config(true);
    missing_config.inspection_pseudonym_key_path = Some(inspection_key_path.clone());
    missing_config.inspection.geoip.city_db_path = Some(tmp.path().join("missing-city.mmdb"));
    missing_config.inspection.geoip.asn_db_path = Some(tmp.path().join("missing-asn.mmdb"));
    let guard = start(missing_config).await.unwrap();
    let response = raw_http(
        guard.public_addr(),
        "GET /geo HTTP/1.1\r\nHost: a.test\r\nX-Forwarded-For: 1.1.1.1\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(response.status, 200, "headers: {}", response.head);
    let metrics = raw_http(guard.status_addr(), &get_request("localhost", "/metrics")).await;
    assert!(
        metrics.body.contains("lieshees_geoip_missing_db_total 1"),
        "{}",
        metrics.body
    );
    guard.shutdown().await.unwrap();

    let corrupt_city = tmp.path().join("corrupt-city.mmdb");
    let corrupt_asn = tmp.path().join("corrupt-asn.mmdb");
    std::fs::write(&corrupt_city, b"not mmdb").unwrap();
    std::fs::write(&corrupt_asn, b"not mmdb").unwrap();
    let mut corrupt_config = config(snapshot_path.clone(), None);
    corrupt_config.inspection = inspection_config(true);
    corrupt_config.inspection_pseudonym_key_path = Some(inspection_key_path.clone());
    corrupt_config.inspection.geoip.city_db_path = Some(corrupt_city);
    corrupt_config.inspection.geoip.asn_db_path = Some(corrupt_asn);
    let guard = start(corrupt_config).await.unwrap();
    let response = raw_http(
        guard.public_addr(),
        "GET /geo HTTP/1.1\r\nHost: a.test\r\nX-Forwarded-For: 1.1.1.1\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(response.status, 200, "headers: {}", response.head);
    let metrics = raw_http(guard.status_addr(), &get_request("localhost", "/metrics")).await;
    assert!(
        metrics
            .body
            .contains("lieshees_geoip_lookup_failed_total 1"),
        "{}",
        metrics.body
    );
    guard.shutdown().await.unwrap();

    let mut untrusted_config = config(snapshot_path, None);
    untrusted_config.inspection = inspection_config(false);
    untrusted_config.inspection_pseudonym_key_path = Some(inspection_key_path);
    untrusted_config.inspection.geoip.city_db_path = Some(tmp.path().join("missing-city.mmdb"));
    untrusted_config.inspection.geoip.asn_db_path = Some(tmp.path().join("missing-asn.mmdb"));
    let guard = start(untrusted_config).await.unwrap();
    let response = raw_http(
        guard.public_addr(),
        "GET /geo HTTP/1.1\r\nHost: a.test\r\nX-Forwarded-For: 1.1.1.1\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(response.status, 200, "headers: {}", response.head);
    let metrics = raw_http(guard.status_addr(), &get_request("localhost", "/metrics")).await;
    assert!(
        metrics
            .body
            .contains("lieshees_geoip_private_or_reserved_total 1"),
        "{}",
        metrics.body
    );
    assert!(
        metrics.body.contains("lieshees_geoip_missing_db_total 0"),
        "{}",
        metrics.body
    );
    guard.shutdown().await.unwrap();
}
