mod common;

use std::sync::Arc;

use common::*;
use lieshees_backend::{purge_expired_challenge_sessions, BackendConfig, RunningBackend};
use lieshees_core::challenge::{
    sha256_hex, verify_clearance, ChallengeState, Direction, Layout, Point, Twist,
};
use lieshees_core::ValidatedSnapshot;
use serde_json::{json, Value};
use tempfile::TempDir;

fn set_cookie_header(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .next()
        .map(str::to_owned)
}

fn cookie_pair(raw: &str) -> String {
    raw.split(';').next().unwrap().trim().to_owned()
}

fn cookie_value(pair: &str) -> String {
    pair.split_once('=').unwrap().1.to_owned()
}

async fn issue(
    client: &reqwest::Client,
    base: &str,
    cookie: Option<&str>,
    path: &str,
) -> reqwest::Response {
    let mut request = client
        .post(format!("{base}/api/v1/challenge/sessions"))
        .json(&json!({"host": "app.example.test", "path": path}));
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie);
    }
    request.send().await.unwrap()
}

async fn setup_challenge(
    dir: &TempDir,
    adjust: impl FnOnce(&mut BackendConfig),
    variant: u8,
) -> (RunningBackend, BackendConfig, String, String) {
    let mut config = base_config(dir.path());
    adjust(&mut config);
    let _admin = setup_admin(&config).await;
    let resolver = Arc::new(MockResolver::new());
    let bearer = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), resolver.clone()).await;
    let client = client();
    let domain = create_and_verify_domain(
        &client,
        &base,
        &bearer,
        &resolver,
        "app.example.test",
        "http://127.0.0.1:9001",
    )
    .await;
    let policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&bearer)
        .json(&json!({
            "domain_id": domain["id"],
            "document": {
                "mode": "challenge",
                "challenge": {
                    "trigger": "always",
                    "paths": ["/protected/*"],
                    "difficulty": "easy",
                    "variant": variant,
                    "risk_threshold": 0.5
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
    (backend, config, base, bearer)
}

fn load_state(config: &BackendConfig, id: &str) -> ChallengeState {
    let conn = raw_conn(config);
    let id_hash = sha256_hex(id.as_bytes());
    let text: String = conn
        .query_row(
            "SELECT state FROM challenge_sessions WHERE id_hash = ?1",
            [id_hash],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn layout_path(layout: &Layout, start: Point, goal: Point) -> Option<Vec<Point>> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let (mut queue, mut seen, mut previous) = (VecDeque::new(), HashSet::new(), HashMap::new());
    seen.insert(start);
    queue.push_back(start);
    while let Some(point) = queue.pop_front() {
        if point == goal {
            let mut path = vec![point];
            let mut current = point;
            while current != start {
                current = *previous.get(&current)?;
                path.push(current);
            }
            path.reverse();
            return Some(path);
        }
        for (dx, dy) in [(0i32, -1i32), (0, 1), (1, 0), (-1, 0)] {
            let nx = point.x as i32 + dx;
            let ny = point.y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= layout.width as i32 || ny >= layout.height as i32 {
                continue;
            }
            let next = Point {
                x: nx as u16,
                y: ny as u16,
            };
            if layout.cell(next) == '#' || seen.contains(&next) {
                continue;
            }
            seen.insert(next);
            previous.insert(next, point);
            queue.push_back(next);
        }
    }
    None
}

fn next_move(state: &ChallengeState) -> Option<Direction> {
    let layout = &state.layout;
    let goal = if layout.twist == Twist::RuneGate && !state.rune_collected {
        layout.rune?
    } else {
        layout.exit
    };
    let path = layout_path(layout, state.player, goal)?;
    if path.len() < 2 {
        return None;
    }
    Direction::from_points(path[0], path[1])
}

async fn send_move(
    client: &reqwest::Client,
    base: &str,
    id: &str,
    cookie: &str,
    seq: u64,
    direction: Direction,
) -> reqwest::Response {
    send_move_with_fallback(client, base, id, cookie, seq, direction, false).await
}

async fn send_move_with_fallback(
    client: &reqwest::Client,
    base: &str,
    id: &str,
    cookie: &str,
    seq: u64,
    direction: Direction,
    fallback: bool,
) -> reqwest::Response {
    client
        .post(format!("{base}/api/v1/challenge/sessions/{id}/moves"))
        .header("cookie", cookie)
        .json(&json!({"seq": seq, "direction": direction, "fallback": fallback}))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn challenge_issue_move_completion_and_clearance_contract() {
    let dir = TempDir::new().unwrap();
    let (backend, config, base, bearer) =
        setup_challenge(&dir, |cfg| cfg.secure_cookies = false, 7).await;
    let client = client();

    let initial_metrics = client
        .get(format!("{base}/api/v1/challenge/metrics"))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(initial_metrics.status(), 200);
    let initial_metrics: Value = initial_metrics.json().await.unwrap();
    assert_eq!(initial_metrics["outcomes"]["issued"], 0);
    assert!(initial_metrics["outcomes"]["completion_rate"].is_null());
    assert!(initial_metrics["outcomes"]["metrics_since"].is_string());

    let snapshot_text = std::fs::read_to_string(&config.snapshot_path).unwrap();
    let snapshot: Value = serde_json::from_str(&snapshot_text).unwrap();
    assert_eq!(snapshot["clearance_keys"][0]["algorithm"], "Ed25519");
    assert_eq!(snapshot["clearance_keys"][0]["kid"], "clearance-v1");
    assert_eq!(
        snapshot["domains"][0]["challenge"]["paths"][0],
        "/protected/*"
    );

    let issued = issue(&client, &base, None, "/protected").await;
    assert_eq!(issued.status(), 201);
    let raw_cookie = set_cookie_header(&issued).expect("binding cookie");
    assert!(
        raw_cookie.starts_with("lieshees_challenge="),
        "{raw_cookie}"
    );
    assert!(raw_cookie.contains("Path=/"));
    assert!(raw_cookie.contains("HttpOnly"));
    assert!(raw_cookie.contains("SameSite=Lax"));
    assert!(raw_cookie.contains("Max-Age=300"));
    assert!(!raw_cookie.contains("Secure"));
    let binding_pair = cookie_pair(&raw_cookie);
    let binding_value = cookie_value(&binding_pair);
    let issued_body: Value = issued.json().await.unwrap();
    let id = issued_body["id"].as_str().unwrap().to_owned();
    assert!(uuid::Uuid::parse_str(&id).is_ok());
    assert_eq!(issued_body["moves_left"], 60);
    assert_eq!(issued_body["attempts_left"], 5);
    assert_eq!(issued_body["observation"]["exit_visible"], false);
    assert_eq!(issued_body["observation"]["gate_locked"], true);
    assert_eq!(issued_body["observation"]["rune_visible"], false);
    let serialized = issued_body.to_string();
    for forbidden in [
        "seed", "cells", "rows", "answer", "proof", "exit_x", "exit_y",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "leaked {forbidden}: {serialized}"
        );
    }
    let state = load_state(&config, &id);
    assert!(
        issued_body["observation"]["known"]
            .as_array()
            .unwrap()
            .len()
            < state.layout.cells.len()
    );
    assert!(state.layout.cells.contains('R'));
    assert!(state.layout.cells.contains('E'));

    assert_eq!(
        issue(&client, &base, Some(&binding_pair), "/not-protected")
            .await
            .status(),
        404
    );
    assert_eq!(
        issue(&client, &base, Some(&binding_pair), "/protected/app.js")
            .await
            .status(),
        404
    );
    let body = json!({"host": "other.example.test", "path": "/protected/page"});
    let unknown_host = client
        .post(format!("{base}/api/v1/challenge/sessions"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_host.status(), 404);
    assert_eq!(
        client
            .get(format!("{base}/api/v1/challenge/sessions/not-a-real-id"))
            .header("cookie", &binding_pair)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let wrong_binding = client
        .get(format!("{base}/api/v1/challenge/sessions/{id}"))
        .header("cookie", "lieshees_challenge=wrong")
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_binding.status(), 403);
    let wrong_body: Value = wrong_binding.json().await.unwrap();
    assert_eq!(
        wrong_body["error"]["message"],
        "challenge binding cookie is missing or invalid"
    );
    assert_eq!(
        client
            .get(format!("{base}/api/v1/challenge/sessions/{id}"))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let resumed = client
        .get(format!("{base}/api/v1/challenge/sessions/{id}"))
        .header("cookie", &binding_pair)
        .send()
        .await
        .unwrap();
    assert_eq!(resumed.status(), 200);
    let resumed_body: Value = resumed.json().await.unwrap();
    assert_eq!(resumed_body["id"], id);
    assert_eq!(resumed_body["observation"], issued_body["observation"]);

    let forged = client
        .post(format!("{base}/api/v1/challenge/sessions/{id}/moves"))
        .header("cookie", &binding_pair)
        .json(&json!({"seq": 1, "direction": "N", "solved": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(forged.status(), 422);
    assert_eq!(
        send_move(
            &client,
            &base,
            &id,
            "lieshees_challenge=wrong",
            1,
            Direction::N
        )
        .await
        .status(),
        403
    );
    assert_eq!(
        send_move(&client, &base, &id, &binding_pair, 2, Direction::N)
            .await
            .status(),
        409
    );

    // North from entry is a border wall: invalid attempt, no position/move change.
    let blocked = send_move(&client, &base, &id, &binding_pair, 1, Direction::N).await;
    assert_eq!(blocked.status(), 200);
    let blocked_body: Value = blocked.json().await.unwrap();
    assert_eq!(blocked_body["outcome"], "blocked");
    assert_eq!(blocked_body["attempts_left"], 4);
    assert_eq!(blocked_body["moves_left"], 60);
    assert_eq!(
        blocked_body["observation"]["position"],
        issued_body["observation"]["position"]
    );

    let mut seq = 1u64;
    let mut outcomes = Vec::new();
    let mut clearance_cookie: Option<String> = None;
    for _ in 0..100 {
        let current = load_state(&config, &id);
        let Some(direction) = next_move(&current) else {
            break;
        };
        seq += 1;
        let response =
            send_move_with_fallback(&client, &base, &id, &binding_pair, seq, direction, true).await;
        let status = response.status();
        let cookie = set_cookie_header(&response);
        let body: Value = response.json().await.unwrap();
        assert_eq!(status, 200, "move failed: {body}");
        let outcome = body["outcome"].as_str().unwrap().to_owned();
        outcomes.push(outcome.clone());
        assert!(
            matches!(outcome.as_str(), "moved" | "rune_collected" | "completed"),
            "{body}"
        );
        if outcome == "completed" {
            let raw = cookie.expect("clearance cookie on completion");
            assert!(raw.starts_with("lieshees_clearance="), "{raw}");
            assert!(raw.contains("Path=/"));
            assert!(raw.contains("HttpOnly"));
            assert!(raw.contains("SameSite=Lax"));
            assert!(raw.contains("Max-Age=90"));
            assert!(!raw.contains("Secure"));
            assert!(body.get("token").is_none());
            assert!(body.get("clearance").is_none());
            clearance_cookie = Some(raw);
            break;
        }
        assert!(cookie.is_none(), "clearance issued before completion");
    }
    assert!(outcomes.contains(&"rune_collected".into()), "{outcomes:?}");
    assert_eq!(outcomes.last().map(String::as_str), Some("completed"));
    let clearance_raw = clearance_cookie.expect("completion issued clearance");
    let clearance_token = cookie_value(&cookie_pair(&clearance_raw));
    assert_eq!(clearance_token.matches('.').count(), 1);

    let validated = ValidatedSnapshot::parse(&snapshot_text).unwrap();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = verify_clearance(
        &clearance_token,
        validated.clearance_keys(),
        "app.example.test",
        "/protected/page",
        Some(&binding_value),
        now,
    )
    .unwrap();
    assert_eq!(claims.scope, "/protected/*");
    assert_eq!(claims.challenge_id_hash, sha256_hex(id.as_bytes()));
    assert!(verify_clearance(
        &clearance_token,
        validated.clearance_keys(),
        "other.example.test",
        "/protected/page",
        Some(&binding_value),
        now,
    )
    .is_err());
    assert!(verify_clearance(
        &clearance_token,
        validated.clearance_keys(),
        "app.example.test",
        "/public/page",
        Some(&binding_value),
        now,
    )
    .is_err());
    assert!(verify_clearance(
        &clearance_token,
        validated.clearance_keys(),
        "app.example.test",
        "/protected/page",
        Some("other-binding"),
        now,
    )
    .is_err());
    assert!(verify_clearance(
        &clearance_token,
        validated.clearance_keys(),
        "app.example.test",
        "/protected/page",
        Some(&binding_value),
        now + 91,
    )
    .is_err());

    let replay = send_move(&client, &base, &id, &binding_pair, seq, Direction::N).await;
    assert_eq!(replay.status(), 409);
    let after_consumed = client
        .get(format!("{base}/api/v1/challenge/sessions/{id}"))
        .header("cookie", &binding_pair)
        .send()
        .await
        .unwrap();
    assert_eq!(after_consumed.status(), 409);

    let metrics = client
        .get(format!("{base}/api/v1/challenge/metrics"))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(metrics.status(), 200);
    let metrics_body: Value = metrics.json().await.unwrap();
    assert_eq!(metrics_body["server_authority"], true);
    assert_eq!(metrics_body["completed_24h"], 1);
    assert_eq!(metrics_body["max_moves"], 60);
    assert_eq!(metrics_body["outcomes"]["issued"], 1);
    assert_eq!(metrics_body["outcomes"]["completed"], 1);
    assert_eq!(metrics_body["outcomes"]["invalid_attempts"], 1);
    assert_eq!(metrics_body["outcomes"]["fallback_sessions"], 1);
    assert_eq!(metrics_body["outcomes"]["completion_rate"], 1.0);
    assert!(metrics_body["outcomes"]["metrics_since"].is_string());
    assert!(!metrics_body.to_string().contains(&binding_value));
    assert_eq!(
        client
            .get(format!("{base}/api/v1/challenge/metrics"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn challenge_issue_rate_limits_and_invalid_attempt_cap() {
    let dir = TempDir::new().unwrap();
    let (backend, _config, base, bearer) = setup_challenge(
        &dir,
        |cfg| {
            cfg.secure_cookies = true;
            cfg.challenge_issue_per_session = 2;
            cfg.challenge_issue_per_ip = 10;
        },
        0,
    )
    .await;
    let client = client();
    let first = issue(&client, &base, None, "/protected/page").await;
    assert_eq!(first.status(), 201);
    let raw = set_cookie_header(&first).unwrap();
    assert!(raw.starts_with("__Host-lieshees_challenge="), "{raw}");
    assert!(raw.contains("Secure"));
    let cookie = cookie_pair(&raw);
    assert_eq!(
        issue(&client, &base, Some(&cookie), "/protected/page")
            .await
            .status(),
        201
    );
    assert_eq!(
        issue(&client, &base, Some(&cookie), "/protected/page")
            .await
            .status(),
        201
    );
    let limited = issue(&client, &base, Some(&cookie), "/protected/page").await;
    assert_eq!(limited.status(), 429);
    assert!(limited.headers().get("retry-after").is_some());
    let limited_body: Value = limited.json().await.unwrap();
    assert_eq!(limited_body["error"]["code"], "rate_limited");
    let metrics = client
        .get(format!("{base}/api/v1/challenge/metrics"))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(metrics.status(), 200);
    let metrics_body: Value = metrics.json().await.unwrap();
    assert_eq!(metrics_body["outcomes"]["issued"], 3);
    assert_eq!(metrics_body["outcomes"]["superseded"], 2);

    // Separate backend with per-IP issuance limit and invalid attempt cap.
    let dir2 = TempDir::new().unwrap();
    let (backend2, _config2, base2, _bearer2) = setup_challenge(
        &dir2,
        |cfg| {
            cfg.secure_cookies = false;
            cfg.challenge_issue_per_session = 10;
            cfg.challenge_issue_per_ip = 2;
            cfg.challenge_max_invalid_attempts = 2;
        },
        0,
    )
    .await;
    let client2 = common::client();
    assert_eq!(
        issue(&client2, &base2, None, "/protected/page")
            .await
            .status(),
        201
    );
    assert_eq!(
        issue(&client2, &base2, None, "/protected/page")
            .await
            .status(),
        201
    );
    let ip_limited = issue(&client2, &base2, None, "/protected/page").await;
    assert_eq!(ip_limited.status(), 429);
    assert!(ip_limited.headers().get("retry-after").is_some());

    // A session issued before the per-IP limit is reached can still test the
    // invalid-attempt cap; issue under a new backend to isolate limits.
    let dir3 = TempDir::new().unwrap();
    let (backend3, _config3, base3, _bearer3) =
        setup_challenge(&dir3, |cfg| cfg.secure_cookies = false, 0).await;
    let issued = issue(&client, &base3, None, "/protected/page").await;
    let binding = cookie_pair(&set_cookie_header(&issued).unwrap());
    let issued_body: Value = issued.json().await.unwrap();
    let id = issued_body["id"].as_str().unwrap().to_owned();
    let body_too_large = vec![b'a'; 2048];
    let too_large = client
        .post(format!("{base3}/api/v1/challenge/sessions/{id}/moves"))
        .header("cookie", &binding)
        .body(body_too_large)
        .send()
        .await
        .unwrap();
    assert_eq!(too_large.status(), 413);

    for attempts_left in [4, 3, 2, 1, 0] {
        let seq = 5 - attempts_left;
        let response = send_move(&client, &base3, &id, &binding, seq as u64, Direction::N).await;
        assert_eq!(response.status(), 200);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["outcome"], "blocked");
        assert_eq!(body["attempts_left"], attempts_left);
        assert_eq!(body["moves_left"], 60);
    }
    let capped = send_move(&client, &base3, &id, &binding, 6, Direction::N).await;
    assert_eq!(capped.status(), 429);
    assert!(capped.headers().get("retry-after").is_some());
    assert_eq!(
        capped.json::<Value>().await.unwrap()["error"]["code"],
        "rate_limited"
    );

    backend.shutdown().await.unwrap();
    backend2.shutdown().await.unwrap();
    backend3.shutdown().await.unwrap();
}

#[tokio::test]
async fn challenge_parallel_completion_issues_one_clearance_and_expiry_purges() {
    let dir = TempDir::new().unwrap();
    let (backend, config, base, _bearer) =
        setup_challenge(&dir, |cfg| cfg.secure_cookies = false, 0).await;
    let client = client();
    let issued = issue(&client, &base, None, "/protected/page").await;
    let binding = cookie_pair(&set_cookie_header(&issued).unwrap());
    let issued_body: Value = issued.json().await.unwrap();
    let id = issued_body["id"].as_str().unwrap().to_owned();
    let state = load_state(&config, &id);
    let solution = state.layout.solution_directions();
    assert!(solution.len() > 1);

    for (index, direction) in solution[..solution.len() - 1].iter().enumerate() {
        let response = send_move(&client, &base, &id, &binding, index as u64 + 1, *direction).await;
        assert_eq!(response.status(), 200);
    }
    let final_seq = solution.len() as u64;
    let final_direction = *solution.last().unwrap();
    let client_a = client.clone();
    let client_b = client.clone();
    let base_a = base.clone();
    let base_b = base.clone();
    let id_a = id.clone();
    let id_b = id.clone();
    let cookie_a = binding.clone();
    let cookie_b = binding.clone();
    let (a, b) = tokio::join!(
        send_move(
            &client_a,
            &base_a,
            &id_a,
            &cookie_a,
            final_seq,
            final_direction
        ),
        send_move(
            &client_b,
            &base_b,
            &id_b,
            &cookie_b,
            final_seq,
            final_direction
        )
    );
    let mut results = [
        (a.status(), set_cookie_header(&a)),
        (b.status(), set_cookie_header(&b)),
    ];
    results.sort_by_key(|(status, _)| *status);
    assert_eq!(results[0].0, 200, "{results:?}");
    assert_eq!(results[1].0, 409, "{results:?}");
    let clearance_count = results
        .iter()
        .filter(|(_, cookie)| {
            cookie
                .as_deref()
                .is_some_and(|value| value.starts_with("lieshees_clearance="))
        })
        .count();
    assert_eq!(clearance_count, 1);
    let conn = raw_conn(&config);
    let consumed: Option<String> = conn
        .query_row(
            "SELECT consumed_at FROM challenge_sessions WHERE id_hash = ?1",
            [sha256_hex(id.as_bytes())],
            |row| row.get(0),
        )
        .unwrap();
    assert!(consumed.is_some());

    // Expiry returns 410 for both resume and moves, then purge removes the row.
    let issued2 = issue(&client, &base, None, "/protected/page").await;
    let binding2 = cookie_pair(&set_cookie_header(&issued2).unwrap());
    let issued2_body: Value = issued2.json().await.unwrap();
    let id2 = issued2_body["id"].as_str().unwrap().to_owned();
    conn.execute(
        "UPDATE challenge_sessions SET expires_at = ?1 WHERE id_hash = ?2",
        rusqlite::params!["1999-01-01T00:00:00.000000000Z", sha256_hex(id2.as_bytes())],
    )
    .unwrap();
    let expired_get = client
        .get(format!("{base}/api/v1/challenge/sessions/{id2}"))
        .header("cookie", &binding2)
        .send()
        .await
        .unwrap();
    assert_eq!(expired_get.status(), 410);
    let expired_move = send_move(&client, &base, &id2, &binding2, 1, Direction::N).await;
    assert_eq!(expired_move.status(), 410);

    // Oversized persisted state fails closed.
    let issued3 = issue(&client, &base, None, "/protected/page").await;
    let binding3 = cookie_pair(&set_cookie_header(&issued3).unwrap());
    let id3 = issued3.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    conn.execute(
        "UPDATE challenge_sessions SET state = ?1 WHERE id_hash = ?2",
        rusqlite::params![
            "x".repeat(lieshees_core::challenge::MAX_STATE_BYTES + 1),
            sha256_hex(id3.as_bytes())
        ],
    )
    .unwrap();
    let oversized_get = client
        .get(format!("{base}/api/v1/challenge/sessions/{id3}"))
        .header("cookie", &binding3)
        .send()
        .await
        .unwrap();
    assert_eq!(oversized_get.status(), 500);
    conn.execute(
        "UPDATE challenge_sessions SET expires_at = ?1 WHERE id_hash = ?2",
        rusqlite::params!["1999-01-01T00:00:00.000000000Z", sha256_hex(id3.as_bytes())],
    )
    .unwrap();

    backend.shutdown().await.unwrap();
    let purged = purge_expired_challenge_sessions(&config).unwrap();
    assert!(purged >= 2, "purged {purged}");
    let expired_abandoned: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(expired_abandoned), 0) FROM challenge_daily_metrics",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        expired_abandoned >= 2,
        "expired_abandoned={expired_abandoned}"
    );
    let remaining: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM challenge_sessions WHERE id_hash IN (?1, ?2)",
            rusqlite::params![sha256_hex(id2.as_bytes()), sha256_hex(id3.as_bytes())],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
}

#[tokio::test]
async fn challenge_policy_validation_and_observe_snapshot() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let _admin = setup_admin(&config).await;
    let resolver = Arc::new(MockResolver::new());
    let bearer = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), resolver.clone()).await;
    let client = client();
    let domain = create_and_verify_domain(
        &client,
        &base,
        &bearer,
        &resolver,
        "observe.example.test",
        "http://127.0.0.1:9001",
    )
    .await;
    let domain_id = domain["id"].as_str().unwrap();

    for bad_document in [
        json!({"mode": "challenge"}),
        json!({"mode": "challenge", "challenge": {"trigger": "sometimes", "paths": ["/x"]}}),
        json!({"mode": "challenge", "challenge": {"trigger": "always", "paths": ["relative"]}}),
        json!({"mode": "challenge", "challenge": {"trigger": "always", "paths": []}}),
        json!({"mode": "challenge", "challenge": {"trigger": "always", "paths": ["/x"], "variant": 8}}),
        json!({"mode": "challenge", "challenge": {"trigger": "always", "paths": ["/x"], "risk_threshold": 2}}),
        json!({"mode": "challenge", "challenge": {"trigger": "always", "paths": ["/x"], "extra": 1}}),
        json!({"mode": "observe", "extra": 1}),
        json!({"mode": "observe", "scoring": {"ttl_secs": 0}}),
    ] {
        let response = client
            .post(format!("{base}/api/v1/policies"))
            .bearer_auth(&bearer)
            .json(&json!({"domain_id": domain_id, "document": bad_document}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 422, "accepted {bad_document}");
    }

    let observe = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&bearer)
        .json(&json!({
            "domain_id": domain_id,
            "document": {"mode": "observe"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(observe.status(), 201);
    let observe_body: Value = observe.json().await.unwrap();
    assert_eq!(observe_body["document"], json!({"mode": "observe"}));
    let publish = client
        .post(format!(
            "{base}/api/v1/policies/{}/publish",
            observe_body["id"].as_str().unwrap()
        ))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(publish.status(), 200);
    let snapshot: Value =
        serde_json::from_str(&std::fs::read_to_string(&config.snapshot_path).unwrap()).unwrap();
    assert!(snapshot["domains"][0].get("challenge").is_none());
    assert_eq!(snapshot["clearance_keys"][0]["algorithm"], "Ed25519");
    let scored = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&bearer)
        .json(&json!({
            "domain_id": domain_id,
            "document": {"mode": "observe", "scoring": {"ttl_secs": 120}}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(scored.status(), 201);
    let scored: Value = scored.json().await.unwrap();
    let scored_publish = client
        .post(format!(
            "{base}/api/v1/policies/{}/publish",
            scored["id"].as_str().unwrap()
        ))
        .bearer_auth(&bearer)
        .send()
        .await
        .unwrap();
    assert_eq!(scored_publish.status(), 200);
    let snapshot: Value =
        serde_json::from_str(&std::fs::read_to_string(&config.snapshot_path).unwrap()).unwrap();
    assert_eq!(snapshot["domains"][0]["scoring"]["ttl_secs"], 120);
    assert_eq!(snapshot["domains"][0]["scoring"]["repeat_threshold"], 0.5);
    assert_eq!(
        issue(&client, &base, None, "/protected/page")
            .await
            .status(),
        404
    );

    let malformed = client
        .post(format!("{base}/api/v1/challenge/sessions"))
        .header("content-type", "application/json")
        .body("{bad")
        .send()
        .await
        .unwrap();
    assert_eq!(malformed.status(), 400);
    backend.shutdown().await.unwrap();
}
