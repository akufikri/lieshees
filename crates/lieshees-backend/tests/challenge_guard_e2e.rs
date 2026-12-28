mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use lieshees_backend::BackendConfig;
use lieshees_core::challenge::{
    derive_clearance_seed, hash_binding_token, sha256_hex, sign_clearance, ChallengeExemptions,
    ClearanceClaims, CLEARANCE_KEY_ID,
};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct RecordingUpstream {
    addr: String,
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for RecordingUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn recording_upstream() -> RecordingUpstream {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let hits_task = Arc::clone(&hits);
    let requests_task = Arc::clone(&requests);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&hits_task);
            let requests = Arc::clone(&requests_task);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    match stream.read(&mut tmp).await {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                hits.fetch_add(1, Ordering::SeqCst);
                requests
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_string());
                let body = "upstream-ok";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    RecordingUpstream {
        addr,
        hits,
        requests,
        task,
    }
}

fn set_cookies(response: &reqwest::Response) -> Vec<String> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_owned)
        .collect()
}

async fn raw_guard_get(addr: std::net::SocketAddr, host: &str, path: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

fn cookie_pair(raw: &str) -> String {
    raw.split(';').next().unwrap().trim().to_owned()
}

fn cookie_value(pair: &str) -> String {
    pair.split_once('=').unwrap().1.to_owned()
}

async fn start_guard(
    config: &BackendConfig,
    backend_url: Option<String>,
    ancestors: Vec<String>,
) -> lieshees_guard::RunningGuard {
    let mut value = json!({
        "bind": format!("127.0.0.1:{}", free_port()),
        "status_bind": format!("127.0.0.1:{}", free_port()),
        "snapshot_path": config.snapshot_path,
        "snapshot_poll_ms": 50,
        "shutdown_grace_ms": 2000,
        "upstream_timeout_ms": 2000,
        "challenge_backend_url": backend_url,
        "challenge_frame_ancestors": ancestors,
    });
    if let (Some(base), Some(token_path)) = (&backend_url, &config.telemetry_token_path) {
        value["telemetry_url"] = json!(format!("{base}/internal/telemetry/events"));
        value["telemetry_token_path"] = json!(token_path);
    }
    let guard_config: lieshees_guard::GuardConfig = serde_json::from_value(value).unwrap();
    lieshees_guard::start(guard_config).await.unwrap()
}

fn next_move_from_db(
    config: &BackendConfig,
    id: &str,
    seq: u64,
) -> Option<lieshees_core::challenge::Direction> {
    let conn = raw_conn(config);
    let id_hash = sha256_hex(id.as_bytes());
    let text: String = conn
        .query_row(
            "SELECT state FROM challenge_sessions WHERE id_hash = ?1",
            [id_hash],
            |row| row.get(0),
        )
        .ok()?;
    let state: lieshees_core::challenge::ChallengeState = serde_json::from_str(&text).ok()?;
    let directions = state.layout.solution_directions();
    let index = seq as usize - 1;
    if index < directions.len() {
        Some(directions[index])
    } else {
        None
    }
}

#[tokio::test]
async fn guard_trigger_clearance_interstitial_and_backend_failure_modes() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    config.secure_cookies = false;
    let telemetry_token_path = dir.path().join("telemetry.token");
    std::fs::write(&telemetry_token_path, "01234567890123456789012345678901").unwrap();
    config.telemetry_token_path = Some(telemetry_token_path);
    setup_admin(&config).await;
    let bearer = create_api_token(&config).await;

    let upstream = recording_upstream().await;
    let (backend, base, resolver) =
        start_with_mock(config.clone(), Arc::new(MockResolver::new())).await;
    let client = client();

    let domain = create_domain(&client, &base, &bearer, "app.example.test", &upstream.addr).await;
    let domain_id = domain["id"].as_str().unwrap().to_owned();
    let token = domain["verification"]["value"].as_str().unwrap().to_owned();
    resolver.set_for_host("app.example.test", &token);
    let verified = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(verified.status(), 200);

    let policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&bearer)
        .json(&json!({
            "domain_id": domain_id,
            "document": {
                "mode": "challenge",
                "challenge": {
                    "trigger": "managed",
                    "paths": ["/protected/*"],
                    "risk_threshold": 0.3,
                    "difficulty": "easy",
                    "variant": 0
                }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(policy.status(), 201);
    let policy: Value = policy.json().await.unwrap();
    let publish = client
        .post(format!(
            "{base}/api/v1/policies/{}/publish",
            policy["id"].as_str().unwrap()
        ))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(publish.status(), 200);

    let ancestors = vec!["http://127.0.0.1:18999".to_owned()];
    let guard = start_guard(&config, Some(base.clone()), ancestors.clone()).await;
    let guard_public = guard.public_addr();
    let guard_base = format!("http://app.example.test:{}", guard_public.port());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .resolve("app.example.test", guard_public)
        .build()
        .unwrap();

    // Clean path, static asset exemption, and clean managed GET pass to upstream.
    let response = client
        .get(format!("{guard_base}/public"))
        .header("accept", "text/html")
        .header("user-agent", "clean-browser")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), "upstream-ok");
    let response = client
        .get(format!("{guard_base}/protected/app.js"))
        .header("accept", "*/*")
        .header("user-agent", "clean-browser")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 2);
    let response = client
        .get(format!("{guard_base}/protected/page"))
        .header("accept", "text/html")
        .header("user-agent", "clean-browser")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 3);

    // Managed request without browser headers triggers the interstitial; no upstream.
    let triggered = client
        .post(format!("{guard_base}/protected/action"))
        .header("content-type", "application/json")
        .body("{\"x\":1}")
        .send()
        .await
        .unwrap();
    assert_eq!(triggered.status(), 403);
    let csp = triggered
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        csp.contains("frame-ancestors 'self' http://127.0.0.1:18999"),
        "{csp}"
    );
    let cache_control = triggered
        .headers()
        .get("cache-control")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(cache_control, "no-store");
    assert_eq!(
        triggered
            .headers()
            .get("permissions-policy")
            .unwrap()
            .to_str()
            .unwrap(),
        "camera=(), microphone=(), geolocation=()"
    );
    assert!(triggered
        .headers()
        .get("strict-transport-security")
        .is_none());
    let html = triggered.text().await.unwrap();
    assert!(html.contains("Verify to continue"), "{html}");
    assert!(html.contains("Text-only mode"));
    assert!(html.contains("Move north"));
    for forbidden in ["seed", "solution", "answer", "proof", "LiesheesDungeon"] {
        assert!(!html.contains(forbidden), "leaked {forbidden}");
    }
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 3);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let events: Value = client
            .get(format!("{base}/api/v1/events"))
            .bearer_auth(&bearer)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let items = events["items"].as_array().unwrap();
        let clean = items.iter().find(|event| {
            event["action"] == "allow"
                && event["route_label"] == "protected.wildcard"
                && event["risk"] == 0.0
        });
        let challenged = items.iter().find(|event| {
            event["action"] == "challenge"
                && event["outcome"] == "challenge"
                && event["risk"] == 0.7
                && event["risk_state"] == "evaluated"
                && event["rule_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == "method-non-read"))
        });
        if let (Some(clean), Some(challenged)) = (clean, challenged) {
            assert!(clean["rule_ids"].as_array().unwrap().is_empty());
            assert_eq!(challenged["route_label"], "protected.wildcard");
            assert_eq!(challenged["snapshot_version"], 1);
            let reasons = challenged["rule_ids"].as_array().unwrap();
            assert!(reasons.iter().any(|id| id == "missing-user-agent"));
            let text = events.to_string();
            for marker in ["/protected/action", "content-type", "{\"x\":1}"] {
                assert!(
                    !text.contains(marker),
                    "private marker in telemetry: {marker}"
                );
            }
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "scored guard events not stored: {events}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Non-canonical paths must resolve to the same protected scope, never
    // bypass it and reach the upstream.
    let host_header = format!("app.example.test:{}", guard_public.port());
    for variant in [
        "/./protected/action",
        "/foo/../protected/action",
        "/protected\\action",
        "/%2e/protected/action",
        "/../protected/action",
        "/static/../protected/action",
        "//protected//action",
        "/protected%2faction",
        "/protected%5caction",
        "/./protected/action?x=1",
        "/PROTECTED/action",
        "/protected",
        "/protected/",
        "/protected/dashboard",
        "/protected?x=1",
        "/./protected",
        "/PROTECTED",
    ] {
        let raw = raw_guard_get(guard_public, &host_header, variant).await;
        assert!(
            raw.starts_with("HTTP/1.1 403"),
            "variant {variant}: {}",
            &raw[..raw.len().min(160)]
        );
        assert!(raw.contains("Verify to continue"), "variant {variant}");
    }
    let absolute_target = format!("http://{host_header}/./protected/action");
    let raw = raw_guard_get(guard_public, &host_header, &absolute_target).await;
    assert!(
        raw.starts_with("HTTP/1.1 403"),
        "absolute-form: {}",
        &raw[..raw.len().min(160)]
    );
    assert!(raw.contains("Verify to continue"), "absolute-form");
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 3);

    // Public challenge API is proxied to the backend without admin auth.
    let issued = client
        .post(format!("{guard_base}/api/v1/challenge/sessions"))
        .header("accept", "application/json")
        .header("user-agent", "clean-browser")
        .json(&json!({"host": "app.example.test", "path": "/./protected/action"}))
        .send()
        .await
        .unwrap();
    assert_eq!(issued.status(), 201);
    let issue_cookies = set_cookies(&issued);
    let binding_raw = issue_cookies
        .iter()
        .find(|value| value.starts_with("lieshees_challenge="))
        .expect("binding cookie");
    let binding_pair = cookie_pair(binding_raw);
    let binding_value = cookie_value(&binding_pair);
    let issued_body: Value = issued.json().await.unwrap();
    let id = issued_body["id"].as_str().unwrap().to_owned();
    assert_eq!(issued_body["moves_left"], 60);
    assert!(issued_body.get("seed").is_none());

    // Solve through the Guard-proxied move endpoint, obtaining the HttpOnly clearance.
    let mut seq = 0u64;
    let mut clearance_raw: Option<String> = None;
    for _ in 0..100 {
        seq += 1;
        let Some(direction) = next_move_from_db(&config, &id, seq) else {
            break;
        };
        let move_response = client
            .post(format!("{guard_base}/api/v1/challenge/sessions/{id}/moves"))
            .header("cookie", &binding_pair)
            .json(&json!({"seq": seq, "direction": direction}))
            .send()
            .await
            .unwrap();
        assert_eq!(move_response.status(), 200);
        let cookies = set_cookies(&move_response);
        let body: Value = move_response.json().await.unwrap();
        if body["outcome"] == "completed" {
            clearance_raw = cookies
                .into_iter()
                .find(|value| value.starts_with("lieshees_clearance="));
            break;
        }
    }
    let clearance_raw = clearance_raw.expect("clearance issued on completion");
    let clearance_pair = cookie_pair(&clearance_raw);
    let clearance_token = cookie_value(&clearance_pair);
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 3);

    // Valid clearance passes to upstream, internal cookies are stripped, app cookies kept.
    let passed = client
        .post(format!("{guard_base}/protected/action"))
        .header(
            "cookie",
            format!("app_session=keep; {binding_pair}; {clearance_pair}"),
        )
        .json(&json!({"hello": "world"}))
        .send()
        .await
        .unwrap();
    assert_eq!(passed.status(), 200);
    assert_eq!(passed.text().await.unwrap(), "upstream-ok");
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 4);
    let last_request = upstream.requests.lock().unwrap().last().cloned().unwrap();
    assert!(
        last_request
            .to_ascii_lowercase()
            .contains("cookie: app_session=keep"),
        "{last_request}"
    );
    assert!(
        !last_request.contains("lieshees_challenge"),
        "{last_request}"
    );
    assert!(
        !last_request.contains("_lieshees_clearance"),
        "{last_request}"
    );

    // Same scoped clearance is reusable during the short TTL.
    let reuse = client
        .get(format!("{guard_base}/protected/second"))
        .header("cookie", format!("{binding_pair}; {clearance_pair}"))
        .send()
        .await
        .unwrap();
    assert_eq!(reuse.status(), 200);
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 5);

    // Wrong binding, tampered token, expired token, and wrong-host token reject offline.
    let wrong_binding = client
        .post(format!("{guard_base}/protected/action"))
        .header(
            "cookie",
            format!("lieshees_challenge=wrong; {clearance_pair}"),
        )
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_binding.status(), 403);
    let mut tampered_token = clearance_token.clone().into_bytes();
    let last = tampered_token.len() - 2;
    tampered_token[last] = if tampered_token[last] == b'A' {
        b'B'
    } else {
        b'A'
    };
    let tampered_cookie = format!(
        "lieshees_clearance={}",
        String::from_utf8(tampered_token).unwrap()
    );
    let tampered = client
        .post(format!("{guard_base}/protected/action"))
        .header("cookie", format!("{binding_pair}; {tampered_cookie}"))
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(tampered.status(), 403);

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let seed = derive_clearance_seed(&[7u8; 32]);
    let expired_claims = ClearanceClaims {
        v: 1,
        kid: CLEARANCE_KEY_ID.into(),
        host: "app.example.test".into(),
        scope: "/protected/*".into(),
        binding_hash: hash_binding_token(&binding_value),
        challenge_id_hash: sha256_hex(id.as_bytes()),
        iat: now - 200,
        exp: now - 100,
        nonce: "expired-nonce".into(),
    };
    let expired_token = sign_clearance(&seed, &expired_claims).unwrap();
    let expired = client
        .post(format!("{guard_base}/protected/action"))
        .header(
            "cookie",
            format!("{binding_pair}; lieshees_clearance={expired_token}"),
        )
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(expired.status(), 403);

    let wrong_host_claims = ClearanceClaims {
        v: 1,
        kid: CLEARANCE_KEY_ID.into(),
        host: "other.example.test".into(),
        scope: "/protected/*".into(),
        binding_hash: hash_binding_token(&binding_value),
        challenge_id_hash: sha256_hex(id.as_bytes()),
        iat: now,
        exp: now + 60,
        nonce: "wrong-host".into(),
    };
    let wrong_host_token = sign_clearance(&seed, &wrong_host_claims).unwrap();
    let wrong_host = client
        .post(format!("{guard_base}/protected/action"))
        .header(
            "cookie",
            format!("{binding_pair}; lieshees_clearance={wrong_host_token}"),
        )
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_host.status(), 403);
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 5);

    // Guard accepts spoofed client-supplied internal headers stripped; runtime
    // challenge API can't accept a client-provided solved flag.
    let spoofed = client
        .post(format!("{guard_base}/api/v1/challenge/sessions/{id}/moves"))
        .header("cookie", &binding_pair)
        .json(&json!({"seq": seq + 1, "direction": "N"}))
        .send()
        .await
        .unwrap();
    assert_eq!(spoofed.status(), 409);

    let metrics = client
        .get(format!("http://{}/metrics", guard.status_addr()))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        metrics.contains("lieshees_challenges_served_total"),
        "{metrics}"
    );
    assert!(
        metrics.contains("lieshees_clearance_accepted_total 2"),
        "{metrics}"
    );
    assert!(
        metrics.contains("lieshees_clearance_rejected_total"),
        "{metrics}"
    );

    // Backend unavailable: snapshot still serves interstitial and challenge API
    // fails closed with 503; upstream is never reached for a triggered request.
    guard.shutdown().await.unwrap();
    backend.shutdown().await.unwrap();

    // Start a fresh Guard using the existing snapshot and an unreachable backend URL.
    let dead_url = format!("http://127.0.0.1:{}", free_port());
    let guard_broken = start_guard(&config, Some(dead_url), Vec::new()).await;
    let broken_public = guard_broken.public_addr();
    let broken_base = format!("http://app.example.test:{}", broken_public.port());
    let broken_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .resolve("app.example.test", broken_public)
        .build()
        .unwrap();
    let hits_before = upstream.hits.load(Ordering::SeqCst);
    let interstitial = broken_client
        .post(format!("{broken_base}/protected/action"))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(interstitial.status(), 403);
    assert!(interstitial
        .text()
        .await
        .unwrap()
        .contains("Verify to continue"));
    let unavailable = broken_client
        .post(format!("{broken_base}/api/v1/challenge/sessions"))
        .json(&json!({"host": "app.example.test", "path": "/protected/action"}))
        .send()
        .await
        .unwrap();
    assert_eq!(unavailable.status(), 503);
    let unavailable_body: Value = unavailable.json().await.unwrap();
    assert_eq!(unavailable_body["error"]["code"], "challenge_unavailable");
    assert_eq!(upstream.hits.load(Ordering::SeqCst), hits_before);

    guard_broken.shutdown().await.unwrap();
}

#[tokio::test]
async fn configured_challenge_exemptions_override_defaults_end_to_end() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    config.secure_cookies = false;
    config.challenge_exemptions = ChallengeExemptions {
        extensions: vec!["css".into()],
        paths: vec!["/health/*".into()],
    };
    setup_admin(&config).await;
    let bearer = create_api_token(&config).await;

    let upstream = recording_upstream().await;
    let (backend, base, resolver) =
        start_with_mock(config.clone(), Arc::new(MockResolver::new())).await;
    let client = client();
    let verified = create_and_verify_domain(
        &client,
        &base,
        &bearer,
        &resolver,
        "app.example.test",
        &upstream.addr,
    )
    .await;
    let domain_id = verified["id"].as_str().unwrap().to_owned();
    let policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&bearer)
        .json(&json!({
            "domain_id": domain_id,
            "document": {
                "mode": "challenge",
                "challenge": {
                    "trigger": "always",
                    "paths": ["/*"],
                    "difficulty": "easy",
                    "variant": 0
                }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(policy.status(), 201);
    let policy: Value = policy.json().await.unwrap();
    let publish = client
        .post(format!(
            "{base}/api/v1/policies/{}/publish",
            policy["id"].as_str().unwrap()
        ))
        .bearer_auth(&bearer)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(publish.status(), 200);

    let guard = start_guard(&config, Some(base.clone()), Vec::new()).await;
    let guard_public = guard.public_addr();
    let guard_base = format!("http://app.example.test:{}", guard_public.port());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .resolve("app.example.test", guard_public)
        .build()
        .unwrap();

    // Removing "js" from the configured extension allowlist must challenge a
    // formerly default-exempt static path instead of forwarding it.
    let response = client
        .get(format!("{guard_base}/protected/app.js"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
    assert!(response
        .text()
        .await
        .unwrap()
        .contains("Verify to continue"));
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 0);

    // Configured extension and path allowlists still bypass the challenge.
    for path in ["/protected/app.css", "/health/check"] {
        let response = client
            .get(format!("{guard_base}{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{path}");
        assert_eq!(response.text().await.unwrap(), "upstream-ok");
    }
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 2);

    // The custom path allowlist omits ACME, so a well-known path that the
    // default allowlist would exempt is challenged instead of hardcoded.
    let response = client
        .get(format!("{guard_base}/.well-known/acme-challenge/token"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
    assert!(response
        .text()
        .await
        .unwrap()
        .contains("Verify to continue"));
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 2);

    // Backend issuance applies the same configured exemptions as Guard.
    let issued = client
        .post(format!("{guard_base}/api/v1/challenge/sessions"))
        .json(&json!({
            "host": "app.example.test",
            "path": "/protected/app.js"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(issued.status(), 201);
    let exempt_issue = client
        .post(format!("{guard_base}/api/v1/challenge/sessions"))
        .json(&json!({
            "host": "app.example.test",
            "path": "/protected/app.css"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(exempt_issue.status(), 404);

    let metrics = client
        .get(format!("http://{}/metrics", guard.status_addr()))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        metrics.contains("lieshees_challenge_exempted_total 2"),
        "{metrics}"
    );

    guard.shutdown().await.unwrap();
    backend.shutdown().await.unwrap();
}
