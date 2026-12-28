mod common;

use common::{base_config, create_api_token, raw_conn, start_with_mock, MockResolver};
use serde_json::{json, Value};
use std::sync::Arc;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn event(id: &str) -> Value {
    json!({"id":id,"occurred_at":"2026-01-01T00:00:00Z","hostname":"example.com",
        "method":"GET","route_label":"other","status_class":null,"duration_ms":0,
        "outcome":"upstream","snapshot_version":0})
}

#[tokio::test]
async fn receiver_auth_atomic_validation_and_idempotence() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = base_config(dir.path());
    let token_path = dir.path().join("telemetry.token");
    std::fs::write(&token_path, format!("{TOKEN}\n")).unwrap();
    config.telemetry_token_path = Some(token_path);
    common::setup_admin(&config).await;
    let admin_token = create_api_token(&config).await;
    let (backend, base, _) =
        start_with_mock(config.clone(), Arc::new(MockResolver::default())).await;
    raw_conn(&config).execute(
        "INSERT INTO domains (id, hostname, status, verification_state, created_at, updated_at) VALUES ('d', 'example.com', 'active', 'verified', 'x', 'x')", []
    ).unwrap();
    let client = common::client();
    let url = format!("{base}/internal/telemetry/events");
    let first = event("a1a2a3a4-1111-4111-8111-111111111111");
    let body = json!({"events":[first]});
    assert_eq!(
        client.post(&url).json(&body).send().await.unwrap().status(),
        401
    );
    assert_eq!(
        client
            .post(&url)
            .bearer_auth(&admin_token)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let post = |v: Value| {
        client
            .post(&url)
            .header("x-lieshees-telemetry-token", TOKEN)
            .json(&v)
    };
    let mut bad = event("a1a2a3a4-2222-4222-8222-222222222222");
    bad["raw_path"] = json!("PRIVATE_MARKER");
    let response = post(json!({"events":[first,bad]})).send().await.unwrap();
    assert_eq!(response.status(), 400);
    assert!(!response.text().await.unwrap().contains("PRIVATE_MARKER"));
    let conn = raw_conn(&config);
    assert_eq!(
        conn.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(conn);
    let mut bad_domain = event("a1a2a3a4-2222-4222-8222-222222222222");
    bad_domain["hostname"] = json!("unknown.example");
    assert_eq!(
        post(json!({"events":[first,bad_domain]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let mut invalid = first.clone();
    invalid["occurred_at"] = json!("2026-02-30T00:00:00Z");
    assert_eq!(
        post(json!({"events":[invalid]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let mut invalid = first.clone();
    invalid["hostname"] = json!("EXAMPLE.COM");
    assert_eq!(
        post(json!({"events":[invalid]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let mut invalid = first.clone();
    invalid["duration_ms"] = json!(-1);
    assert_eq!(
        post(json!({"events":[invalid]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    assert_eq!(
        post(json!({"events":[]})).send().await.unwrap().status(),
        422
    );
    assert_eq!(
        post(json!({"events":vec![first.clone(); 129]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let response = client
        .post(&url)
        .header("x-lieshees-telemetry-token", TOKEN)
        .body(vec![b'x'; 65537])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 413);
    let mut second = event("a1a2a3a4-3333-4333-8333-333333333333");
    second.as_object_mut().unwrap().remove("duration_ms");
    second["status_class"] = json!(5);
    let response = post(json!({"events":[first,second]})).send().await.unwrap();
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"accepted":2})
    );
    for _ in 0..2 {
        let response = post(body.clone()).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"accepted":1})
        );
    }
    let response = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let value: Value = response.json().await.unwrap();
    let items = value["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(items[0]["duration_ms"].is_null());
    assert_eq!(items[0]["status_class"], 5);
    assert_eq!(items[1]["duration_ms"], 0);
    assert!(items[1]["status_class"].is_null());
    assert_eq!(items[1]["snapshot_version"], 0);
    assert!(items[1]["action"].is_null());
    assert!(!value.to_string().contains("PRIVATE_MARKER"));
    let decision = json!({
        "id": "a1a2a3a4-5555-4555-8555-555555555555",
        "occurred_at": "2026-01-01T00:00:00Z",
        "hostname": "example.com",
        "method": "POST",
        "route_label": "protected.wildcard",
        "status_class": 4,
        "duration_ms": 5,
        "outcome": "challenge",
        "snapshot_version": 3,
        "action": "challenge",
        "risk": 0.7,
        "risk_state": "evaluated",
        "rule_ids": ["method-non-read", "missing-accept"]
    });
    let response = post(json!({"events": [decision]})).send().await.unwrap();
    assert_eq!(response.status(), 200);
    let events: Value = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let stored = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "a1a2a3a4-5555-4555-8555-555555555555")
        .unwrap();
    assert_eq!(stored["action"], "challenge");
    assert_eq!(stored["risk"], 0.7);
    assert_eq!(stored["risk_state"], "evaluated");
    assert_eq!(stored["route_label"], "protected.wildcard");
    assert_eq!(
        stored["rule_ids"],
        json!(["method-non-read", "missing-accept"])
    );
    let mut bad_action = decision.clone();
    bad_action["id"] = json!("a1a2a3a4-6666-4666-8666-666666666666");
    bad_action["action"] = json!("launch_missiles");
    assert_eq!(
        post(json!({"events": [bad_action]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let mut bad_reason = decision.clone();
    bad_reason["id"] = json!("a1a2a3a4-7777-4777-8777-777777777777");
    bad_reason["rule_ids"] = json!(["Bad Reason"]);
    assert_eq!(
        post(json!({"events": [bad_reason]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let mut bad_risk_state = decision;
    bad_risk_state["id"] = json!("a1a2a3a4-8888-4888-8888-888888888888");
    bad_risk_state["risk_state"] = json!("unknown");
    assert_eq!(
        post(json!({"events": [bad_risk_state]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let decoy = json!({
        "id": "a1a2a3a4-4444-4444-8444-444444444444",
        "occurred_at": "2026-01-01T00:00:00Z",
        "hostname": "example.com",
        "method": "OTHER",
        "route_label": "other",
        "status_class": null,
        "duration_ms": null,
        "outcome": "decoy_page",
        "snapshot_version": 0
    });
    let response = post(json!({"events": [decoy]})).send().await.unwrap();
    assert_eq!(response.status(), 200);
    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn capacity_rejects_new_events_atomically_but_accepts_retries() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = base_config(dir.path());
    let token_path = dir.path().join("telemetry.token");
    std::fs::write(&token_path, TOKEN).unwrap();
    config.telemetry_token_path = Some(token_path);
    let (backend, base, _) =
        start_with_mock(config.clone(), Arc::new(MockResolver::default())).await;
    let conn = raw_conn(&config);
    conn.execute(
        "INSERT INTO domains (id, hostname, status, verification_state, created_at, updated_at) VALUES ('d', 'example.com', 'active', 'verified', 'x', 'x')",
        [],
    ).unwrap();
    conn.execute_batch(
        "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x + 1 FROM n WHERE x < 99999)
         INSERT INTO events (id, domain_id, occurred_at, metadata)
         SELECT printf('legacy-%d', x), 'd', 'x', 'preserve me' FROM n;",
    )
    .unwrap();
    drop(conn);

    let client = common::client();
    let url = format!("{base}/internal/telemetry/events");
    let post = |events: Vec<Value>| {
        client
            .post(&url)
            .header("x-lieshees-telemetry-token", TOKEN)
            .json(&json!({"events": events}))
    };
    let first = event("a1a2a3a4-1111-4111-8111-111111111111");
    let second = event("a1a2a3a4-2222-4222-8222-222222222222");

    let response = post(vec![first.clone(), second.clone()])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 409);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "telemetry_capacity_reached"
    );
    let conn = raw_conn(&config);
    assert_eq!(
        conn.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        99999
    );
    drop(conn);

    let response = post(vec![first.clone(), first.clone()])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"accepted": 2})
    );
    let response = post(vec![first.clone()]).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"accepted": 1})
    );

    let response = post(vec![first.clone(), second]).send().await.unwrap();
    assert_eq!(response.status(), 409);
    let conn = raw_conn(&config);
    assert_eq!(
        conn.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        100000
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM events WHERE metadata = 'preserve me'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        99999
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM events WHERE id = ?1",
            [first["id"].as_str().unwrap()],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    drop(conn);
    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn disabled_receiver_and_non_loopback_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = base_config(dir.path());
    let (backend, base, _) =
        start_with_mock(config.clone(), Arc::new(MockResolver::default())).await;
    assert_eq!(
        common::client()
            .post(format!("{base}/internal/telemetry/events"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    backend.shutdown().await.unwrap();
    config.bind = "192.168.1.2:8081".parse().unwrap();
    config.telemetry_token_path = Some(dir.path().join("token"));
    assert!(config.validate().is_err());
}

#[tokio::test]
async fn inspection_observations_store_idempotently_and_reject_markers() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = base_config(dir.path());
    config.inspection.enabled = true;
    config.inspection.source_mode = lieshees_core::inspection::InspectionSourceMode::Pseudonymous;
    config.inspection.pseudonym_key_id = Some("insp-v1".into());
    config.inspection.retention.days = Some(30);
    config.validate().unwrap();
    let token_path = dir.path().join("telemetry.token");
    std::fs::write(&token_path, format!("{TOKEN}\n")).unwrap();
    config.telemetry_token_path = Some(token_path);
    common::setup_admin(&config).await;
    let admin_token = create_api_token(&config).await;
    let (backend, base, _) =
        start_with_mock(config.clone(), Arc::new(MockResolver::default())).await;
    let conn = raw_conn(&config);
    conn.execute(
        "INSERT INTO domains (id, hostname, status, verification_state, created_at, updated_at) VALUES ('d', 'example.com', 'active', 'verified', 'x', 'x')",
        [],
    )
    .unwrap();
    drop(conn);
    let client = common::client();
    let url = format!("{base}/internal/telemetry/events");
    let old = event("a1a2a3a4-1111-4111-8111-111111111111");
    let inspection_id = "a1a2a3a4-2222-4222-8222-222222222222";
    let inspection = json!({
        "id": inspection_id,
        "occurred_at": "2026-01-01T00:00:00Z",
        "hostname": "example.com",
        "method": "GET",
        "route_label": "protected.wildcard",
        "status_class": 2,
        "duration_ms": 5,
        "outcome": "upstream",
        "snapshot_version": 1,
        "action": "allow",
        "risk": 0.0,
        "risk_state": "evaluated",
        "rule_ids": [],
        "payload_version": 2,
        "inspection": {
            "schema_version": 1,
            "event_id": inspection_id,
            "source_mode": "pseudonymous",
            "source_status": "resolved",
            "pseudonym_key_id": "insp-v1",
            "source_key": "a".repeat(64),
            "client_class": "unknown",
            "route_label": "protected.wildcard",
            "risk": {"state": "evaluated", "score": 0, "reason_ids": []},
            "geo": {
                "status": "ok",
                "country_code": "ID",
                "region": "JK",
                "city": "Jakarta",
                "asn": 64500,
                "asn_org": "Example Network",
                "enrichment_source": "ip2location-lite",
                "db_build": "city=2026-12-15T00:00:00Z;asn=2026-12-15T00:00:00Z",
                "looked_up_at": "2026-12-28T00:00:00Z"
            },
            "retain_until": "2099-01-01T00:00:00Z"
        }
    });
    let post = |v: Value| {
        client
            .post(&url)
            .header("x-lieshees-telemetry-token", TOKEN)
            .json(&v)
    };
    let response = post(json!({"events": [old, inspection.clone()]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"accepted": 2})
    );
    let conn = raw_conn(&config);
    let row: (
        String,
        String,
        String,
        String,
        i64,
        String,
        i64,
        String,
        String,
        String,
        i64,
        String,
    ) = conn
        .query_row(
            "SELECT source_mode, source_status, pseudonym_key_id, route_label, risk_score,
                    risk_reason_ids, asn, geo_status, country_code, city, length(source_key),
                    client_class
             FROM inspection_observations WHERE event_id = ?1",
            [inspection_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                    row.get(11)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "pseudonymous".into(),
            "resolved".into(),
            "insp-v1".into(),
            "protected.wildcard".into(),
            0,
            "[]".into(),
            64500,
            "ok".into(),
            "ID".into(),
            "Jakarta".into(),
            64,
            "unknown".into()
        )
    );
    let retain_set: i64 = conn
        .query_row(
            "SELECT retain_until IS NOT NULL FROM inspection_observations WHERE event_id = ?1",
            [inspection_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(retain_set, 1);
    let row_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM inspection_observations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(row_count, 1);
    drop(conn);
    assert_eq!(
        post(json!({"events": [inspection.clone()]}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let conn = raw_conn(&config);
    let row_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM inspection_observations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(row_count, 1);
    drop(conn);

    let mut malformed = inspection.clone();
    malformed["inspection"]["raw_path"] = json!("PRIVATE_MARKER");
    let response = post(json!({"events": [malformed]})).send().await.unwrap();
    assert_eq!(response.status(), 400);
    assert!(!response.text().await.unwrap().contains("PRIVATE_MARKER"));
    let mut mismatched = inspection.clone();
    mismatched["inspection"]["event_id"] = json!("a1a2a3a4-3333-4333-8333-333333333333");
    assert_eq!(
        post(json!({"events": [mismatched]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let mut raw_ip = inspection.clone();
    raw_ip["inspection"]["source_key"] = json!("1.1.1.1");
    let response = post(json!({"events": [raw_ip]})).send().await.unwrap();
    assert_eq!(response.status(), 422);
    assert!(!response.text().await.unwrap().contains("1.1.1.1"));
    let mut unversioned = inspection;
    unversioned
        .as_object_mut()
        .unwrap()
        .remove("payload_version");
    assert_eq!(
        post(json!({"events": [unversioned]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let events: Value = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let text = events.to_string();
    for marker in ["PRIVATE_MARKER", "1.1.1.1", "aaaaaaaa"] {
        assert!(!text.contains(marker), "marker leaked to API: {marker}");
    }
    backend.shutdown().await.unwrap();
}
