mod common;

use std::time::Duration;

use common::*;
use lieshees_core::ValidatedSnapshot;
use serde_json::{json, Value};
use tempfile::TempDir;

async fn wait_for_snapshot_version(path: &std::path::Path, version: u64) -> ValidatedSnapshot {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(snapshot) = ValidatedSnapshot::parse(&text) {
                if snapshot.version() == version {
                    return snapshot;
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("snapshot did not reach version {version}");
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn backend_publish_guard_routing_rollback_and_upstream_patch() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    let telemetry_token_path = dir.path().join("telemetry.token");
    std::fs::write(&telemetry_token_path, "01234567890123456789012345678901").unwrap();
    config.telemetry_token_path = Some(telemetry_token_path.clone());
    config.snapshot_ttl_secs = 30;
    config.snapshot_refresh_secs = 1;
    setup_admin(&config).await;
    let token = create_api_token(&config).await;

    let (upstream_a_port, upstream_a_task) =
        spawn_echo_upstream("hello-from-upstream-a".into()).await;
    let (upstream_b_port, upstream_b_task) =
        spawn_echo_upstream("hello-from-upstream-b".into()).await;
    let upstream_a = format!("http://127.0.0.1:{upstream_a_port}");
    let upstream_b = format!("http://127.0.0.1:{upstream_b_port}");

    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    // Provision domain, verify via mock DNS, publish policy v1.
    let domain = create_domain(&client, &base, &token, "app.example.test", &upstream_a).await;
    let domain_id = domain["id"].as_str().unwrap().to_owned();
    let verification_token = domain["verification"]["value"].as_str().unwrap().to_owned();
    resolver.set_for_host("app.example.test", &verification_token);
    let verified: Value = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(verified["status"], "verified");

    let create_policy = |document: Value| {
        let client = client.clone();
        let base = base.clone();
        let token = token.clone();
        let domain_id = domain_id.clone();
        async move {
            let response = client
                .post(format!("{base}/api/v1/policies"))
                .bearer_auth(&token)
                .json(&json!({"domain_id": domain_id, "document": document}))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), 201);
            response.json::<Value>().await.unwrap()
        }
    };
    let v1 = create_policy(json!({"mode": "observe"})).await;
    let v1_id = v1["id"].as_str().unwrap().to_owned();
    let publish = client
        .post(format!("{base}/api/v1/policies/{v1_id}/publish"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(publish.status(), 200);
    let published: Value = publish.json().await.unwrap();
    assert_eq!(published["snapshot_version"], 1);
    let first = wait_for_snapshot_version(&config.snapshot_path, 1).await;
    assert_eq!(
        first.upstream_for("app.example.test"),
        Some(upstream_a.as_str())
    );

    // Start Guard on free ports pointed at the backend snapshot.
    let guard_bind: std::net::SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let guard_status: std::net::SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
    let guard_config: lieshees_guard::GuardConfig = serde_json::from_value(json!({
        "bind": guard_bind,
        "status_bind": guard_status,
        "snapshot_path": config.snapshot_path,
        "snapshot_poll_ms": 50,
        "shutdown_grace_ms": 2000,
        "telemetry_url": format!("{base}/internal/telemetry/events"),
        "telemetry_token_path": telemetry_token_path,
    }))
    .unwrap();
    let guard = lieshees_guard::start(guard_config).await.unwrap();
    let guard_port = guard.public_addr().port();

    // Valid host reaches upstream A; unknown host fails closed with 421.
    let (status, body) = raw_http_get(guard_port, "app.example.test").await;
    assert_eq!(status, 200);
    assert_eq!(body, "hello-from-upstream-a");
    let response = client
        .get(format!(
            "http://127.0.0.1:{guard_port}/private-path-marker?query-marker=1"
        ))
        .header("host", "app.example.test")
        .header("x-test-marker", "header-marker")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let events: Value = client
            .get(format!("{base}/api/v1/events"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let items = events["items"].as_array().unwrap();
        if items.len() >= 2 && items.iter().all(|event| event["route_label"] == "other") {
            let text = events.to_string();
            for marker in ["private-path-marker", "query-marker", "header-marker"] {
                assert!(!text.contains(marker), "private marker in telemetry");
            }
            for event in items {
                assert_eq!(event["action"], "observe");
                assert_eq!(event["risk_state"], "evaluated");
                assert!(event["risk"].is_number(), "risk missing: {event}");
                assert!(event["rule_ids"].is_array(), "rule ids missing: {event}");
            }
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "Guard event not stored"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (status, _) = raw_http_get(guard_port, "unknown.example.test").await;
    assert_eq!(status, 421);

    // Publish v2 then rollback to v1: snapshot version advances and Guard reloads.
    let v2 = create_policy(json!({"mode": "observe"})).await;
    let v2_id = v2["id"].as_str().unwrap().to_owned();
    let publish_v2 = client
        .post(format!("{base}/api/v1/policies/{v2_id}/publish"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(publish_v2.status(), 200);
    assert_eq!(
        publish_v2.json::<Value>().await.unwrap()["snapshot_version"],
        2
    );
    wait_for_snapshot_version(&config.snapshot_path, 2).await;

    let rollback = client
        .post(format!("{base}/api/v1/policies/{v1_id}/rollback"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rollback.status(), 200);
    let rollback: Value = rollback.json().await.unwrap();
    assert_eq!(rollback["state"], "published");
    assert_eq!(rollback["snapshot_version"], 3);
    let snapshot = wait_for_snapshot_version(&config.snapshot_path, 3).await;
    assert_eq!(
        snapshot.upstream_for("app.example.test"),
        Some(upstream_a.as_str())
    );
    let (status, body) = raw_http_get(guard_port, "app.example.test").await;
    assert_eq!(status, 200);
    assert_eq!(body, "hello-from-upstream-a");

    // Patch the active domain upstream; Guard must pick up the rewritten snapshot.
    let patch = client
        .patch(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .json(&json!({"upstream": upstream_b}))
        .send()
        .await
        .unwrap();
    assert_eq!(patch.status(), 200);
    let patched: Value = patch.json().await.unwrap();
    assert_eq!(patched["upstream"], upstream_b);
    let snapshot = wait_for_snapshot_version(&config.snapshot_path, 3).await;
    assert_eq!(
        snapshot.upstream_for("app.example.test"),
        Some(upstream_b.as_str())
    );

    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    let mut routed_to_b = false;
    while tokio::time::Instant::now() < deadline {
        let (status, body) = raw_http_get(guard_port, "app.example.test").await;
        if status == 200 && body == "hello-from-upstream-b" {
            routed_to_b = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(routed_to_b, "guard did not reload patched upstream");

    // Unknown host still fails closed after reloads.
    let (status, _) = raw_http_get(guard_port, "unknown.example.test").await;
    assert_eq!(status, 421);

    backend.shutdown().await.unwrap();
    let (status, body) = raw_http_get(guard_port, "app.example.test").await;
    assert_eq!(status, 200);
    assert_eq!(body, "hello-from-upstream-b");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        let metrics = client
            .get(format!("http://{}/metrics", guard.status_addr()))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        if metrics.lines().any(|line| {
            line.strip_prefix("lieshees_telemetry_unknown_total ")
                .and_then(|value| value.parse::<u64>().ok())
                .is_some_and(|value| value > 0)
        }) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "telemetry outage not reported"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    guard.shutdown().await.unwrap();
    upstream_a_task.abort();
    upstream_b_task.abort();
}
