use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use lieshees_decoy_lab::{start, DecoyLabConfig, TelemetryConfig};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn base_config() -> DecoyLabConfig {
    DecoyLabConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        hostname: "decoy.test".into(),
        enabled: true,
        session_ttl_secs: 60,
        max_sessions: 8,
        max_requests_per_session: 16,
        max_concurrent_requests: 4,
        max_body_bytes: 8192,
        request_timeout_ms: 2000,
        telemetry: None,
    }
}

async fn dummy_production() -> (SocketAddr, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = connections.clone();
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    (addr, connections, task)
}

async fn send_keepalive(stream: &mut TcpStream, path: &str) -> u16 {
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: decoy.test\r\nConnection: keep-alive\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    loop {
        let mut chunk = [0u8; 1024];
        let read = stream.read(&mut chunk).await.unwrap();
        assert!(read > 0, "connection closed before complete response");
        buf.extend_from_slice(&chunk[..read]);
        if let Some(head_end) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..head_end]);
            let content_length = head.lines().find_map(|line| {
                line.split_once(':').and_then(|(name, value)| {
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
            });
            if let Some(length) = content_length {
                if buf.len() >= head_end + 4 + length {
                    let status = head
                        .lines()
                        .next()
                        .unwrap()
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .parse()
                        .unwrap();
                    return status;
                }
            }
        }
    }
}

#[tokio::test]
async fn synthetic_service_never_reaches_or_falls_back_to_production() {
    let (production_addr, production_connections, production_task) = dummy_production().await;
    let config = base_config();
    let decoy = start(config).await.unwrap();
    let addr = decoy.local_addr();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let base = format!("http://127.0.0.1:{}", addr.port());

    let page = client
        .get(format!("{base}/"))
        .header("host", "decoy.test")
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.headers().get("set-cookie").is_none());
    assert!(page.text().await.unwrap().contains("Synthetic archive"));

    let api = client
        .get(format!("{base}/api/synthetic/records?marker=query-marker"))
        .header("host", "decoy.test")
        .header("x-test-marker", "header-marker")
        .header("cookie", "session=marker")
        .send()
        .await
        .unwrap();
    assert_eq!(api.status(), 200);
    let api_text = api.text().await.unwrap();
    assert!(api_text.contains("\"synthetic\":true"));
    for marker in ["query-marker", "header-marker", "session=marker"] {
        assert!(!api_text.contains(marker));
    }

    let missing = client
        .get(format!("{base}/secret-path-marker"))
        .header("host", "decoy.test")
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    let wrong_host = client
        .get(format!("{base}/"))
        .header("host", "production.test")
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_host.status(), 421);

    let mut proxy_attempt = TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "GET http://{production_addr}/ HTTP/1.1\r\nHost: decoy.test\r\nConnection: close\r\n\r\n"
    );
    proxy_attempt.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    proxy_attempt.read_to_end(&mut response).await.unwrap();
    assert!(String::from_utf8_lossy(&response).contains("Synthetic archive"));
    assert_eq!(production_connections.load(Ordering::SeqCst), 0);
    assert_ne!(production_addr.port(), 0);
    let unknown_field = serde_json::from_str::<DecoyLabConfig>(
        &serde_json::json!({
            "bind":"127.0.0.1:18090",
            "hostname":"decoy.test",
            "upstream":"http://127.0.0.1:18091"
        })
        .to_string(),
    );
    assert!(unknown_field.is_err());

    decoy.shutdown().await.unwrap();
    production_task.abort();
}

#[tokio::test]
async fn disable_config_stops_interactions_without_touching_production() {
    let (production_addr, production_connections, production_task) = dummy_production().await;
    let mut config = base_config();
    config.enabled = false;
    let decoy = start(config).await.unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = client
        .get(format!("http://127.0.0.1:{}/", decoy.local_addr().port()))
        .header("host", "decoy.test")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 404);
    assert_eq!(production_connections.load(Ordering::SeqCst), 0);
    assert_ne!(production_addr.port(), 0);
    decoy.shutdown().await.unwrap();
    production_task.abort();
}

#[tokio::test]
async fn session_lifetime_and_request_budget_are_enforced() {
    let mut config = base_config();
    config.session_ttl_secs = 1;
    config.max_sessions = 1;
    config.max_requests_per_session = 64;
    let decoy = start(config).await.unwrap();
    let mut stream = TcpStream::connect(decoy.local_addr()).await.unwrap();
    let addr = decoy.local_addr();
    assert_eq!(send_keepalive(&mut stream, "/").await, 200);
    assert_eq!(send_keepalive(&mut stream, "/").await, 200);
    let mut other = TcpStream::connect(addr).await.unwrap();
    assert_eq!(send_keepalive(&mut other, "/").await, 429);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(send_keepalive(&mut stream, "/").await, 200);
    assert_eq!(decoy.metrics().requests(), 4);
    assert!(decoy.metrics().limited() >= 1);
    decoy.shutdown().await.unwrap();
}

#[tokio::test]
async fn request_limit_and_large_body_are_bounded() {
    let mut config = base_config();
    config.max_sessions = 4;
    config.max_requests_per_session = 1;
    config.max_body_bytes = 8;
    let decoy = start(config).await.unwrap();
    let addr = decoy.local_addr();
    let mut stream = TcpStream::connect(addr).await.unwrap();
    assert_eq!(send_keepalive(&mut stream, "/").await, 200);
    assert_eq!(send_keepalive(&mut stream, "/").await, 429);

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = client
        .post(format!("http://127.0.0.1:{}/", addr.port()))
        .header("host", "decoy.test")
        .body("this-body-is-longer-than-eight-bytes")
        .send()
        .await
        .unwrap();
    assert!(matches!(response.status().as_u16(), 413 | 429));
    decoy.shutdown().await.unwrap();
}

#[derive(Clone)]
struct TelemetryCapture {
    token: Arc<Mutex<String>>,
    bodies: Arc<Mutex<Vec<Value>>>,
}

async fn start_telemetry_mock() -> (SocketAddr, TelemetryCapture, tokio::task::JoinHandle<()>) {
    async fn receive(
        State(seen): State<TelemetryCapture>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        if let Some(token) = headers
            .get("x-lieshees-telemetry-token")
            .and_then(|value| value.to_str().ok())
        {
            *seen.token.lock().unwrap() = token.to_owned();
        }
        seen.bodies.lock().unwrap().push(body.clone());
        let accepted = body["events"].as_array().map_or(0, |events| events.len());
        (StatusCode::OK, Json(json!({"accepted": accepted})))
    }
    let capture = TelemetryCapture {
        token: Arc::new(Mutex::new(String::new())),
        bodies: Arc::new(Mutex::new(Vec::new())),
    };
    let app = Router::new()
        .route("/internal/telemetry/events", post(receive))
        .with_state(capture.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (addr, capture, task)
}

#[tokio::test]
async fn telemetry_outage_does_not_block_the_decoy_response() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = listener.local_addr().unwrap();
    drop(listener);
    let dir = TempDir::new().unwrap();
    let token_path = dir.path().join("telemetry.token");
    std::fs::write(&token_path, "0123456789abcdef0123456789abcdef").unwrap();
    let mut config = base_config();
    config.telemetry = Some(TelemetryConfig {
        url: format!("http://{closed_addr}/internal/telemetry/events"),
        token_path,
    });
    let decoy = start(config).await.unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let response = client
        .get(format!("http://127.0.0.1:{}/", decoy.local_addr().port()))
        .header("host", "decoy.test")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while decoy.telemetry_dropped() == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "telemetry failure was not accounted for"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    decoy.shutdown().await.unwrap();
    drop(dir);
}

#[tokio::test]
async fn telemetry_contains_only_labels_and_timestamps_not_request_markers() {
    let (telemetry_addr, capture, telemetry_task) = start_telemetry_mock().await;
    let dir = TempDir::new().unwrap();
    let token_path = dir.path().join("telemetry.token");
    let token = "0123456789abcdef0123456789abcdef";
    std::fs::write(&token_path, token).unwrap();
    let mut config = base_config();
    config.telemetry = Some(TelemetryConfig {
        url: format!("http://{telemetry_addr}/internal/telemetry/events"),
        token_path,
    });
    let decoy = start(config).await.unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let base = format!("http://127.0.0.1:{}", decoy.local_addr().port());
    assert_eq!(
        client
            .get(format!("{base}/secret-path-marker?query-marker=secret"))
            .header("host", "decoy.test")
            .header("x-test-marker", "header-marker")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let has_event = capture.bodies.lock().unwrap().iter().any(|body| {
            body["events"]
                .as_array()
                .is_some_and(|events| !events.is_empty())
        });
        if has_event {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "telemetry event was not delivered"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(capture.token.lock().unwrap().as_str(), token);
    let bodies = capture.bodies.lock().unwrap().clone();
    let events: Vec<Value> = bodies
        .iter()
        .flat_map(|body| body["events"].as_array().unwrap().clone())
        .collect();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event["hostname"], "decoy.test");
    assert_eq!(event["outcome"], "decoy_not_found");
    assert_eq!(event["method"], "OTHER");
    assert_eq!(event["route_label"], "other");
    assert!(event["status_class"].is_null());
    assert!(event["duration_ms"].is_null());
    assert_eq!(event["snapshot_version"], 0);
    assert!(event["occurred_at"].as_str().unwrap().ends_with('Z'));
    let serialized = serde_json::to_string(&bodies).unwrap();
    for marker in ["secret-path-marker", "query-marker", "header-marker"] {
        assert!(!serialized.contains(marker));
    }
    decoy.shutdown().await.unwrap();
    telemetry_task.abort();
    drop(dir);
}
