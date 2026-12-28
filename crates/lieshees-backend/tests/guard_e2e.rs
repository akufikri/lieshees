mod common;

use std::time::{Duration, UNIX_EPOCH};

use common::*;
use lieshees_core::ValidatedSnapshot;
use mmdb_writer::{ipnet::IpNet, IpVersion, Writer};
use serde_json::{json, Value};
use tempfile::TempDir;

#[derive(serde::Serialize)]
struct TestAsn {
    autonomous_system_number: u32,
    autonomous_system_organization: &'static str,
}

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
    config.inspection.enabled = true;
    config.inspection.source_mode = lieshees_core::inspection::InspectionSourceMode::Pseudonymous;
    config.inspection.pseudonym_key_id = Some("insp-v1".into());
    config.inspection.retention.days = Some(30);
    config.validate().unwrap();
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
    let inspection_key_path = dir.path().join("inspection.key");
    std::fs::write(&inspection_key_path, [9u8; 32]).unwrap();
    let geoip_dir = dir.path().join("geoip");
    std::fs::create_dir_all(&geoip_dir).unwrap();
    let city_db_path = geoip_dir.join("city.mmdb");
    let asn_db_path = geoip_dir.join("asn.mmdb");
    let build_epoch = UNIX_EPOCH + Duration::from_secs(1_799_000_000);
    let mut city_writer = Writer::builder("Test-City")
        .ip_version(IpVersion::V4)
        .build_epoch(build_epoch)
        .build();
    city_writer
        .insert(
            "1.1.1.0/24".parse::<IpNet>().unwrap(),
            &json!({
                "country": {"iso_code": "US"},
                "subdivisions": [{"iso_code": "CA", "names": {"en": "California"}}],
                "city": {"names": {"en": "Example City"}}
            }),
        )
        .unwrap();
    std::fs::write(&city_db_path, city_writer.to_bytes().unwrap()).unwrap();
    let mut asn_writer = Writer::builder("Test-ASN")
        .ip_version(IpVersion::V4)
        .build_epoch(build_epoch)
        .build();
    asn_writer
        .insert(
            "1.1.1.0/24".parse::<IpNet>().unwrap(),
            &TestAsn {
                autonomous_system_number: 64_500,
                autonomous_system_organization: "Example Network",
            },
        )
        .unwrap();
    std::fs::write(&asn_db_path, asn_writer.to_bytes().unwrap()).unwrap();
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
        "inspection_pseudonym_key_path": inspection_key_path,
        "inspection": {
            "enabled": true,
            "source_mode": "pseudonymous",
            "pseudonym_key_id": "insp-v1",
            "trusted_proxies": ["127.0.0.1"],
            "retention": {"days": 30},
            "geoip": {
                "city_db_path": city_db_path,
                "asn_db_path": asn_db_path,
                "max_age_days": 45,
                "source_label": "test-lite"
            }
        }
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
        .header("x-forwarded-for", "1.1.1.1")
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
    let conn = raw_conn(&config);
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM inspection_observations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 2);
    let resolved: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM inspection_observations
             WHERE source_mode = 'pseudonymous' AND source_status = 'resolved'
               AND pseudonym_key_id = 'insp-v1' AND length(source_key) = 64
               AND client_class = 'unknown' AND risk_state = 'evaluated'
               AND retain_until IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(resolved, 1);
    let reserved: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM inspection_observations
             WHERE source_status = 'private_or_reserved' AND source_key IS NULL",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(reserved, 1);
    let geo: (String, String, String, String, i64, String, String) = conn
        .query_row(
            "SELECT geo_status, country_code, region, city, asn, asn_org, enrichment_source
             FROM inspection_observations WHERE source_status = 'resolved'",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        geo,
        (
            "ok".into(),
            "US".into(),
            "California".into(),
            "Example City".into(),
            64_500,
            "Example Network".into(),
            "test-lite".into()
        )
    );
    let db_build: Option<String> = conn
        .query_row(
            "SELECT db_build FROM inspection_observations WHERE source_status = 'resolved'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(db_build
        .as_deref()
        .is_some_and(|value| value.starts_with("city=") && value.contains(";asn=")));
    let rows: String = conn
        .query_row(
            "SELECT group_concat(event_id || '|' || source_mode || '|' || source_status || '|' ||
                    COALESCE(source_key, '') || '|' || COALESCE(pseudonym_key_id, '') || '|' ||
                    COALESCE(client_class, '') || '|' || route_label || '|' ||
                    COALESCE(risk_state, '') || '|' || COALESCE(risk_score, -1) || '|' ||
                    COALESCE(retain_until, '') || '|' || COALESCE(geo_status, ''), ';')
             FROM inspection_observations",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(rows.contains("private_or_reserved"));
    assert!(rows.contains("resolved"));
    for marker in [
        "private-path-marker",
        "query-marker",
        "header-marker",
        "1.1.1.1",
    ] {
        assert!(
            !rows.contains(marker),
            "private marker in inspection rows: {marker}"
        );
    }
    drop(conn);
    let events: Value = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!events.to_string().contains("1.1.1.1"));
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
