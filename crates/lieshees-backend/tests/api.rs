mod common;

use std::time::Duration;

use common::*;
use lieshees_core::ValidatedSnapshot;
use serde_json::{json, Value};
use tempfile::TempDir;

async fn error_envelope(response: reqwest::Response) -> (u16, Value) {
    let status = response.status().as_u16();
    let body: Value = response.json().await.unwrap();
    (status, body)
}

#[tokio::test]
async fn admin_login_totp_recovery_cookie_and_logout() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let admin = setup_admin(&config).await;
    assert_eq!(admin.recovery_codes.len(), 10);
    assert!(admin.otpauth_url.contains("otpauth://totp/"));
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    // Wrong password returns 401 and is uniform.
    let bad = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": "wrong-password-123",
            "totp_code": current_code(&admin.totp_secret_base32),
        }))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(bad).await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], "unauthorized");

    // Valid TOTP login sets the hardened cookie and returns CSRF token.
    let code = current_code(&admin.totp_secret_base32);
    let response = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": code,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let raw_cookie = raw_set_cookie(&response);
    assert!(
        raw_cookie.starts_with("__Host-lieshees_admin="),
        "{raw_cookie}"
    );
    assert!(raw_cookie.contains("Path=/"));
    assert!(raw_cookie.contains("HttpOnly"));
    assert!(raw_cookie.contains("Secure"));
    assert!(raw_cookie.contains("SameSite=Strict"));
    let cookie = cookie_pair(&response);
    let login_body: Value = response.json().await.unwrap();
    assert_eq!(login_body["user"]["username"], "admin");
    assert_eq!(login_body["user"]["role"], "admin");
    assert!(!login_body["user"]["id"].as_str().unwrap().is_empty());
    assert!(!login_body["csrf_token"].as_str().unwrap().is_empty());
    assert!(login_body["expires_at"].as_str().unwrap().contains('T'));
    let csrf = login_body["csrf_token"].as_str().unwrap().to_owned();

    // Reusing the same TOTP code (same step) is rejected as replay.
    let replay = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": code,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), 401);

    // Recovery code login works once, then fails when consumed.
    let recovery = login_recovery(&client, &base, &admin, &admin.recovery_codes[0]).await;
    assert_eq!(recovery.status(), 200);
    let reused = login_recovery(&client, &base, &admin, &admin.recovery_codes[0]).await;
    assert_eq!(reused.status(), 401);

    // Cookie auth works for reads; logout requires CSRF and deletes the session.
    let list = client
        .get(format!("{base}/api/v1/domains"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), 200);

    let logout_no_csrf = client
        .post(format!("{base}/api/v1/auth/logout"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(logout_no_csrf.status(), 403);

    let logout = client
        .post(format!("{base}/api/v1/auth/logout"))
        .header("cookie", &cookie)
        .header("x-csrf-token", &csrf)
        .send()
        .await
        .unwrap();
    assert_eq!(logout.status(), 200);
    let clear_cookie = raw_set_cookie(&logout);
    assert!(clear_cookie.contains("Max-Age=0"));

    let after_logout = client
        .get(format!("{base}/api/v1/domains"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(after_logout.status(), 401);

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn insecure_cookie_used_for_local_http_when_configured() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    config.secure_cookies = false;
    let admin = setup_admin(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();
    let response = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": current_code(&admin.totp_secret_base32),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let raw = raw_set_cookie(&response);
    assert!(raw.starts_with("lieshees_admin="), "{raw}");
    assert!(!raw.contains("Secure"));
    assert!(raw.contains("HttpOnly"));
    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn login_rate_limit_returns_429_with_retry_after() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    config.login_max_failures = 5;
    config.login_window_secs = 900;
    let admin = setup_admin(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    for _ in 0..5 {
        let response = client
            .post(format!("{base}/api/v1/auth/login"))
            .json(&json!({
                "username": admin.username,
                "password": "wrong-password-123",
                "totp_code": "000000",
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 401);
    }

    let blocked = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": current_code(&admin.totp_secret_base32),
        }))
        .send()
        .await
        .unwrap();
    let retry_after = blocked
        .headers()
        .get("retry-after")
        .expect("Retry-After header")
        .to_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!((1..=900).contains(&retry_after), "{retry_after}");
    let (status, body) = error_envelope(blocked).await;
    assert_eq!(status, 429);
    assert_eq!(body["error"]["code"], "rate_limited");

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn cookie_csrf_bearer_and_role_enforcement() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let admin = setup_admin(&config).await;
    let token = create_api_token(&config).await;
    assert!(token.starts_with("lsh_"));
    // Tokens are stored only as SHA-256 hashes.
    {
        let conn = raw_conn(&config);
        let stored: String = conn
            .query_row("SELECT token_hash FROM api_tokens LIMIT 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_ne!(stored, token);
        assert_eq!(stored.len(), 64);
        assert!(stored.bytes().all(|b| b.is_ascii_hexdigit()));
        let audit_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'token.create'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audit_count, 1);
    }

    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();
    let session = login_totp(&client, &base, &admin).await;

    // No auth.
    let unauth = client
        .get(format!("{base}/api/v1/domains"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), 401);
    let bad_bearer = client
        .get(format!("{base}/api/v1/domains"))
        .bearer_auth("lsh_invalid")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_bearer.status(), 401);

    // Cookie mutation without CSRF is rejected.
    let no_csrf = client
        .post(format!("{base}/api/v1/domains"))
        .header("cookie", &session.cookie)
        .json(&json!({"hostname": "no-csrf.example.test", "upstream": "http://127.0.0.1:3001"}))
        .send()
        .await
        .unwrap();
    assert_eq!(no_csrf.status(), 403);
    let (status, body) = error_envelope(no_csrf).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "forbidden");

    let wrong_csrf = client
        .post(format!("{base}/api/v1/domains"))
        .header("cookie", &session.cookie)
        .header("x-csrf-token", "wrong-token")
        .json(&json!({"hostname": "no-csrf.example.test", "upstream": "http://127.0.0.1:3001"}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_csrf.status(), 403);

    let with_csrf = client
        .post(format!("{base}/api/v1/domains"))
        .header("cookie", &session.cookie)
        .header("x-csrf-token", &session.csrf)
        .json(&json!({"hostname": "cookie.example.test", "upstream": "http://127.0.0.1:3001"}))
        .send()
        .await
        .unwrap();
    assert_eq!(with_csrf.status(), 201);

    // Bearer auth needs no CSRF.
    let bearer_create = client
        .post(format!("{base}/api/v1/domains"))
        .bearer_auth(&token)
        .json(&json!({"hostname": "bearer.example.test", "upstream": "http://127.0.0.1:3002"}))
        .send()
        .await
        .unwrap();
    assert_eq!(bearer_create.status(), 201);

    let list = client
        .get(format!("{base}/api/v1/domains"))
        .header("cookie", &session.cookie)
        .send()
        .await
        .unwrap();
    let list_body: Value = list.json().await.unwrap();
    assert_eq!(list_body["items"].as_array().unwrap().len(), 2);
    assert!(list_body["next_cursor"].is_null());

    // Analyst role is read-only.
    {
        let conn = raw_conn(&config);
        conn.execute(
            "UPDATE users SET role = 'analyst' WHERE username = 'admin'",
            [],
        )
        .unwrap();
    }
    let analyst_mutate = client
        .post(format!("{base}/api/v1/domains"))
        .bearer_auth(&token)
        .json(&json!({"hostname": "analyst.example.test", "upstream": "http://127.0.0.1:3003"}))
        .send()
        .await
        .unwrap();
    assert_eq!(analyst_mutate.status(), 403);
    let analyst_read = client
        .get(format!("{base}/api/v1/domains"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(analyst_read.status(), 200);
    {
        let conn = raw_conn(&config);
        conn.execute(
            "UPDATE users SET role = 'admin' WHERE username = 'admin'",
            [],
        )
        .unwrap();
    }

    // Expired bearer token is rejected.
    let expiring = lieshees_backend::create_token(&config, "admin", "short", Some(1))
        .await
        .unwrap()
        .token;
    {
        let conn = raw_conn(&config);
        conn.execute(
            "UPDATE api_tokens SET expires_at = '2020-01-01T00:00:00.000000000Z' WHERE name = 'short'",
            [],
        )
        .unwrap();
    }
    let expired = client
        .get(format!("{base}/api/v1/domains"))
        .bearer_auth(&expiring)
        .send()
        .await
        .unwrap();
    assert_eq!(expired.status(), 401);

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn domain_create_validation_verification_and_patch() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    // Invalid hostnames and upstreams.
    for (host, upstream) in [
        ("127.0.0.1", "http://127.0.0.1:3000"),
        ("bad_host.example.test", "http://127.0.0.1:3000"),
        ("app.example.test", "ftp://127.0.0.1:3000"),
        ("app.example.test", "http://127.0.0.1:3000/path"),
    ] {
        let response = client
            .post(format!("{base}/api/v1/domains"))
            .bearer_auth(&token)
            .json(&json!({"hostname": host, "upstream": upstream}))
            .send()
            .await
            .unwrap();
        let (status, body) = error_envelope(response).await;
        assert_eq!(status, 422, "{host} {upstream}: {body}");
        assert_eq!(body["error"]["code"], "validation_failed");
    }

    let created = client
        .post(format!("{base}/api/v1/domains"))
        .bearer_auth(&token)
        .json(&json!({"hostname": "App.Example.TEST.", "upstream": "http://127.0.0.1:3100/"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let created: Value = created.json().await.unwrap();
    let domain_id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["hostname"], "app.example.test");
    assert_eq!(created["status"], "pending");
    assert_eq!(created["verification_state"], "pending");
    assert_eq!(created["upstream"], "http://127.0.0.1:3100");
    assert_eq!(created["verification"]["type"], "dns_txt");
    assert_eq!(
        created["verification"]["name"],
        "_lieshees-verify.app.example.test"
    );
    let raw_token = created["verification"]["value"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!raw_token.is_empty());
    assert!(created["verification"]["expires_at"].is_string());

    // Duplicate hostname conflicts.
    let duplicate = client
        .post(format!("{base}/api/v1/domains"))
        .bearer_auth(&token)
        .json(&json!({"hostname": "app.example.test", "upstream": "http://127.0.0.1:3101"}))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(duplicate).await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "conflict");

    // GET hides hashes/tokens.
    let get = client
        .get(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(get.status(), 200);
    let get_text = get.text().await.unwrap();
    assert!(!get_text.contains(&raw_token));
    assert!(!get_text.contains("verification_token_hash"));
    let get_json: Value = serde_json::from_str(&get_text).unwrap();
    assert!(get_json["verification"].get("value").is_none());
    assert!(get_json["verification"]["expires_at"].is_string());

    // Verification fails without DNS record and does not leak the token.
    let fail = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let fail_text = fail.text().await.unwrap();
    assert!(!fail_text.contains(&raw_token));
    let fail_json: Value = serde_json::from_str(&fail_text).unwrap();
    assert_eq!(fail_json["error"]["code"], "validation_failed");
    assert!(fail_json["error"]["details"].is_null());

    resolver.set_for_host("app.example.test", "wrong-value");
    let wrong = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 422);

    let reissued = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verification"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(reissued.status(), 200);
    let reissued: Value = reissued.json().await.unwrap();
    let new_token = reissued["verification"]["value"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!new_token.is_empty());
    assert_ne!(new_token, raw_token);
    assert_eq!(
        reissued["verification"]["name"],
        "_lieshees-verify.app.example.test"
    );
    resolver.set_for_host("app.example.test", &raw_token);
    let stale = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), 422);

    resolver.set_for_host("app.example.test", &new_token);
    let verify = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(verify.status(), 200);
    let verified: Value = verify.json().await.unwrap();
    assert_eq!(verified["status"], "verified");
    assert_eq!(verified["verification_state"], "verified");
    assert!(verified["verification"].is_null());

    let reissue_verified = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verification"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(reissue_verified.status(), 409);

    let verify_again = client
        .post(format!("{base}/api/v1/domains/{domain_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(verify_again.status(), 409);

    // Expired verification attempt is rejected even with the right token.
    let expiring = create_domain(
        &client,
        &base,
        &token,
        "expired.example.test",
        "http://127.0.0.1:3200",
    )
    .await;
    let expiring_id = expiring["id"].as_str().unwrap().to_owned();
    let expiring_token = expiring["verification"]["value"]
        .as_str()
        .unwrap()
        .to_owned();
    resolver.set_for_host("expired.example.test", &expiring_token);
    {
        let conn = raw_conn(&config);
        conn.execute(
            "UPDATE domains SET verification_expires_at = '2020-01-01T00:00:00.000000000Z' WHERE id = ?1",
            [&expiring_id],
        )
        .unwrap();
    }
    let expired = client
        .post(format!("{base}/api/v1/domains/{expiring_id}/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(expired.status(), 422);
    let expired_body: Value = expired.json().await.unwrap();
    assert!(!expired_body.to_string().contains(&expiring_token));
    let still_pending = client
        .get(format!("{base}/api/v1/domains/{expiring_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let still_pending: Value = still_pending.json().await.unwrap();
    assert_eq!(still_pending["verification_state"], "pending");

    // PATCH only allows upstream; hostname is immutable.
    let immutable = client
        .patch(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .json(&json!({"hostname": "other.example.test"}))
        .send()
        .await
        .unwrap();
    assert_eq!(immutable.status(), 422);

    let invalid_patch = client
        .patch(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .json(&json!({"upstream": "http://127.0.0.1:3100/path"}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid_patch.status(), 422);

    let patch = client
        .patch(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .json(&json!({"upstream": "http://127.0.0.1:3101"}))
        .send()
        .await
        .unwrap();
    assert_eq!(patch.status(), 200);
    let patched: Value = patch.json().await.unwrap();
    assert_eq!(patched["upstream"], "http://127.0.0.1:3101");
    assert_eq!(patched["hostname"], "app.example.test");

    let missing = client
        .get(format!("{base}/api/v1/domains/does-not-exist"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    let missing_verify = client
        .post(format!("{base}/api/v1/domains/does-not-exist/verify"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(missing_verify.status(), 404);

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn policy_draft_publish_rollback_snapshot_and_metrics() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let verified = create_and_verify_domain(
        &client,
        &base,
        &token,
        &resolver,
        "app.example.test",
        "http://127.0.0.1:4000",
    )
    .await;
    let domain_id = verified["id"].as_str().unwrap().to_owned();

    // Unverified domain cannot get a policy.
    let pending = create_domain(
        &client,
        &base,
        &token,
        "pending.example.test",
        "http://127.0.0.1:4001",
    )
    .await;
    let pending_policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&token)
        .json(&json!({
            "domain_id": pending["id"],
            "document": {"mode": "observe"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(pending_policy.status(), 409);

    // Unknown domain.
    let unknown_domain = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&token)
        .json(&json!({"domain_id": "does-not-exist", "document": {"mode": "observe"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_domain.status(), 404);

    // Invalid documents.
    for document in [
        json!({"mode": "block"}),
        json!({"mode": "observe", "rules": []}),
        json!({"mode": 1}),
        json!({}),
        json!("observe"),
    ] {
        let response = client
            .post(format!("{base}/api/v1/policies"))
            .bearer_auth(&token)
            .json(&json!({"domain_id": domain_id, "document": document}))
            .send()
            .await
            .unwrap();
        let (status, body) = error_envelope(response).await;
        assert_eq!(status, 422, "{document}: {body}");
        assert_eq!(body["error"]["code"], "validation_failed");
    }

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
            let status = response.status();
            let body: Value = response.json().await.unwrap();
            (status, body)
        }
    };

    let (status, v1) = create_policy(json!({"mode": "observe"})).await;
    assert_eq!(status, 201);
    assert_eq!(v1["version"], 1);
    assert_eq!(v1["state"], "draft");
    assert_eq!(v1["document"]["mode"], "observe");
    let v1_id = v1["id"].as_str().unwrap().to_owned();

    let (status, v2) = create_policy(json!({"mode": "observe"})).await;
    assert_eq!(status, 201);
    assert_eq!(v2["version"], 2);
    let v2_id = v2["id"].as_str().unwrap().to_owned();

    // Publish v1.
    let publish_v1 = client
        .post(format!("{base}/api/v1/policies/{v1_id}/publish"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(publish_v1.status(), 200);
    let publish_v1: Value = publish_v1.json().await.unwrap();
    assert_eq!(publish_v1["state"], "published");
    assert_eq!(publish_v1["snapshot_version"], 1);
    assert!(publish_v1["snapshot_expires_at"].is_string());

    let snapshot_text = std::fs::read_to_string(&config.snapshot_path).unwrap();
    let snapshot = ValidatedSnapshot::parse(&snapshot_text).unwrap();
    assert_eq!(snapshot.version(), 1);
    assert_eq!(
        snapshot.upstream_for("app.example.test"),
        Some("http://127.0.0.1:4000")
    );
    assert!(!snapshot.is_expired(time::OffsetDateTime::now_utc()));

    let domain_after = client
        .get(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let domain_after: Value = domain_after.json().await.unwrap();
    assert_eq!(domain_after["status"], "active");

    // Publishing a non-draft conflicts.
    let republish = client
        .post(format!("{base}/api/v1/policies/{v1_id}/publish"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(republish.status(), 409);

    // Publish v2 supersedes v1 and bumps snapshot version.
    let publish_v2 = client
        .post(format!("{base}/api/v1/policies/{v2_id}/publish"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(publish_v2.status(), 200);
    let publish_v2: Value = publish_v2.json().await.unwrap();
    assert_eq!(publish_v2["snapshot_version"], 2);
    let snapshot_text = std::fs::read_to_string(&config.snapshot_path).unwrap();
    assert_eq!(
        ValidatedSnapshot::parse(&snapshot_text).unwrap().version(),
        2
    );

    // Rollback swaps published/superseded and bumps snapshot version.
    let rollback_v1 = client
        .post(format!("{base}/api/v1/policies/{v1_id}/rollback"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rollback_v1.status(), 200);
    let rollback_v1: Value = rollback_v1.json().await.unwrap();
    assert_eq!(rollback_v1["state"], "published");
    assert_eq!(rollback_v1["snapshot_version"], 3);
    let snapshot_text = std::fs::read_to_string(&config.snapshot_path).unwrap();
    let snapshot = ValidatedSnapshot::parse(&snapshot_text).unwrap();
    assert_eq!(snapshot.version(), 3);
    assert_eq!(
        snapshot.upstream_for("app.example.test"),
        Some("http://127.0.0.1:4000")
    );

    let get_v2 = client
        .get(format!("{base}/api/v1/policies/{v2_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let get_v2: Value = get_v2.json().await.unwrap();
    assert_eq!(get_v2["state"], "superseded");

    // Rolling back to an already published version or a draft conflicts.
    let rollback_v2 = client
        .post(format!("{base}/api/v1/policies/{v2_id}/rollback"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rollback_v2.status(), 200);
    assert_eq!(
        rollback_v2.json::<Value>().await.unwrap()["snapshot_version"],
        4
    );

    let rollback_same = client
        .post(format!("{base}/api/v1/policies/{v2_id}/rollback"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rollback_same.status(), 409);

    let (status, v3) = create_policy(json!({"mode": "observe"})).await;
    assert_eq!(status, 201);
    assert_eq!(v3["version"], 3);
    let v3_id = v3["id"].as_str().unwrap().to_owned();
    let rollback_draft = client
        .post(format!("{base}/api/v1/policies/{v3_id}/rollback"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rollback_draft.status(), 409);
    let rollback_missing = client
        .post(format!("{base}/api/v1/policies/nope/rollback"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rollback_missing.status(), 404);

    // Policy list pagination and detail.
    let page1 = client
        .get(format!("{base}/api/v1/policies?limit=2"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let page1: Value = page1.json().await.unwrap();
    assert_eq!(page1["items"].as_array().unwrap().len(), 2);
    let cursor = page1["next_cursor"].as_str().unwrap().to_owned();
    let page2 = client
        .get(format!("{base}/api/v1/policies?limit=2&cursor={cursor}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let page2: Value = page2.json().await.unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert!(page2["next_cursor"].is_null());

    // Metrics and empty event/incident list shapes.
    let metrics = client
        .get(format!("{base}/api/v1/metrics"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(metrics.status(), 200);
    let metrics: Value = metrics.json().await.unwrap();
    assert_eq!(metrics["domains"]["total"], 2);
    assert_eq!(metrics["domains"]["active"], 1);
    assert_eq!(metrics["policies"]["total"], 3);
    assert_eq!(metrics["policies"]["published"], 1);
    assert_eq!(metrics["policies"]["superseded"], 1);
    assert_eq!(metrics["policies"]["draft"], 1);
    assert_eq!(metrics["snapshot_version"], 4);
    assert!(metrics["last_snapshot_at"].is_string());
    assert_eq!(metrics["audit_logs"], metrics["audit_count"]);
    assert!(metrics["audit_count"].as_i64().unwrap() >= 6);

    let events = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let events: Value = events.json().await.unwrap();
    assert_eq!(events["items"], json!([]));
    assert!(events["next_cursor"].is_null());
    let incidents = client
        .get(format!("{base}/api/v1/incidents"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let incidents: Value = incidents.json().await.unwrap();
    assert_eq!(incidents["items"], json!([]));
    assert!(incidents["next_cursor"].is_null());

    // Audit rows recorded for policy lifecycle.
    {
        let conn = raw_conn(&config);
        for action in [
            "domain.create",
            "domain.verify",
            "policy.create",
            "policy.publish",
            "policy.rollback",
        ] {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM audit_logs WHERE action = ?1",
                    [action],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(count >= 1, "missing audit action {action}");
        }
        let snapshot_version: String = conn
            .query_row(
                "SELECT value FROM system_state WHERE key = 'snapshot_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(snapshot_version, "4");
    }

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn pagination_auth_error_envelope_request_id_and_limits() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let admin = setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    for i in 0..3 {
        create_domain(
            &client,
            &base,
            &token,
            &format!("site{i}.example.test"),
            "http://127.0.0.1:5000",
        )
        .await;
    }

    let page1 = client
        .get(format!("{base}/api/v1/domains?limit=2"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let page1: Value = page1.json().await.unwrap();
    assert_eq!(page1["items"].as_array().unwrap().len(), 2);
    let cursor = page1["next_cursor"].as_str().unwrap().to_owned();
    let page2 = client
        .get(format!("{base}/api/v1/domains?limit=2&cursor={cursor}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let page2: Value = page2.json().await.unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert!(page2["next_cursor"].is_null());

    for query in [
        "limit=0",
        "limit=201",
        "limit=abc",
        "cursor=@@@",
        "unknown=1",
    ] {
        let response = client
            .get(format!("{base}/api/v1/domains?{query}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        let (status, body) = error_envelope(response).await;
        assert_eq!(status, 400, "{query}: {body}");
        assert_eq!(body["error"]["code"], "invalid_request");
    }

    // Auth error envelope with custom request id echoed in header and body.
    let unauth = client
        .get(format!("{base}/api/v1/domains"))
        .header("x-request-id", "req-unauth-1")
        .send()
        .await
        .unwrap();
    let echoed = unauth
        .headers()
        .get("x-request-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(echoed, "req-unauth-1");
    let (status, body) = error_envelope(unauth).await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], "unauthorized");
    assert_eq!(body["error"]["request_id"], "req-unauth-1");
    assert!(body["error"]["message"].is_string());
    assert!(body["error"].get("details").is_some());

    // Generated request id is always present and echoed.
    let generated = client
        .get(format!("{base}/api/v1/domains"))
        .send()
        .await
        .unwrap();
    let header_rid = generated
        .headers()
        .get("x-request-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(!header_rid.is_empty());
    let (status, body) = error_envelope(generated).await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["request_id"], header_rid);

    let not_found = client
        .get(format!("{base}/api/v1/domains/does-not-exist"))
        .bearer_auth(&token)
        .header("x-request-id", "req-404")
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(not_found).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "not_found");
    assert_eq!(body["error"]["request_id"], "req-404");

    let fallback = client
        .get(format!("{base}/api/v1/unknown-route"))
        .bearer_auth(&token)
        .header("x-request-id", "req-fallback")
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(fallback).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "not_found");
    assert_eq!(body["error"]["request_id"], "req-fallback");

    // Login validation: malformed JSON, unknown field, both MFA factors absent/both present.
    let malformed = client
        .post(format!("{base}/api/v1/auth/login"))
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(malformed).await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_request");

    let unknown_field = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": "admin",
            "password": PASSWORD.as_str(),
            "totp_code": "123456",
            "extra": true,
        }))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(unknown_field).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "validation_failed");

    let both_factors = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": "admin",
            "password": PASSWORD.as_str(),
            "totp_code": "123456",
            "recovery_code": "abcdef",
        }))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(both_factors).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "validation_failed");

    let no_factor = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": "admin", "password": PASSWORD.as_str()}))
        .send()
        .await
        .unwrap();
    assert_eq!(no_factor.status(), 422);

    // Oversized body is rejected with a JSON error envelope.
    let huge = "a".repeat(1_100_000);
    let oversized = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": huge, "password": PASSWORD.as_str()}))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(oversized).await;
    assert_eq!(status, 413);
    assert_eq!(body["error"]["code"], "invalid_request");

    // Login + audit rows exist.
    let _session = login_totp(&client, &base, &admin).await;
    {
        let conn = raw_conn(&config);
        let logins: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'auth.login' AND outcome = 'success'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logins, 1);
        let creates: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'domain.create'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(creates, 3);
    }

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn audit_failure_rolls_back_admin_mutation_and_login() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let admin = setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let domain = create_domain(
        &client,
        &base,
        &token,
        "rollback.example.test",
        "http://127.0.0.1:6000",
    )
    .await;
    let domain_id = domain["id"].as_str().unwrap().to_owned();

    // Trigger an audit failure for domain.update.
    {
        let conn = raw_conn(&config);
        conn.execute_batch(
            "CREATE TRIGGER fail_domain_update_audit
             BEFORE INSERT ON audit_logs
             WHEN NEW.action = 'domain.update'
             BEGIN SELECT RAISE(ABORT, 'injected audit failure'); END;",
        )
        .unwrap();
    }
    let failed_patch = client
        .patch(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .json(&json!({"upstream": "http://127.0.0.1:6999"}))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(failed_patch).await;
    assert_eq!(status, 500, "{body}");
    assert_eq!(body["error"]["code"], "internal_error");

    let after_failed = client
        .get(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let after_failed: Value = after_failed.json().await.unwrap();
    assert_eq!(after_failed["upstream"], "http://127.0.0.1:6000");
    {
        let conn = raw_conn(&config);
        let updates: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_logs WHERE action = 'domain.update'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(updates, 0);
        conn.execute_batch("DROP TRIGGER fail_domain_update_audit;")
            .unwrap();
    }
    let ok_patch = client
        .patch(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .json(&json!({"upstream": "http://127.0.0.1:6001"}))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_patch.status(), 200);

    // Trigger an audit failure for successful logins.
    {
        let conn = raw_conn(&config);
        conn.execute(
            "UPDATE users SET last_totp_step = NULL WHERE username = 'admin'",
            [],
        )
        .unwrap();
        conn.execute_batch(
            "CREATE TRIGGER fail_login_audit
             BEFORE INSERT ON audit_logs
             WHEN NEW.action = 'auth.login' AND NEW.outcome = 'success'
             BEGIN SELECT RAISE(ABORT, 'injected login audit failure'); END;",
        )
        .unwrap();
    }
    let failed_login = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": current_code(&admin.totp_secret_base32),
        }))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(failed_login).await;
    assert_eq!(status, 500, "{body}");
    assert_eq!(body["error"]["code"], "internal_error");
    {
        let conn = raw_conn(&config);
        let sessions: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sessions, 0);
        let step: Option<i64> = conn
            .query_row(
                "SELECT last_totp_step FROM users WHERE username = 'admin'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(step.is_none());
        conn.execute_batch("DROP TRIGGER fail_login_audit;")
            .unwrap();
    }
    let login_ok = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": current_code(&admin.totp_secret_base32),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(login_ok.status(), 200);

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn snapshot_write_failure_returns_503_and_recovers_via_refresher() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"not a directory").unwrap();
    config.snapshot_path = blocker.join("snapshot.json");
    config.snapshot_ttl_secs = 5;
    config.snapshot_refresh_secs = 1;
    setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let live = client
        .get(format!("{base}/health/live"))
        .send()
        .await
        .unwrap();
    assert_eq!(live.status(), 200);
    let ready = client
        .get(format!("{base}/health/ready"))
        .send()
        .await
        .unwrap();
    assert_eq!(ready.status(), 200);
    let ready_body: Value = ready.json().await.unwrap();
    assert_eq!(ready_body["status"], "ready");
    assert_eq!(ready_body["checks"]["snapshot_writer"], true);

    let verified = create_and_verify_domain(
        &client,
        &base,
        &token,
        &resolver,
        "failing.example.test",
        "http://127.0.0.1:7000",
    )
    .await;
    let domain_id = verified["id"].as_str().unwrap().to_owned();
    let policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&token)
        .json(&json!({"domain_id": domain_id, "document": {"mode": "observe"}}))
        .send()
        .await
        .unwrap();
    let policy: Value = policy.json().await.unwrap();
    let policy_id = policy["id"].as_str().unwrap().to_owned();

    let publish = client
        .post(format!("{base}/api/v1/policies/{policy_id}/publish"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(publish).await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["error"]["code"], "snapshot_write_failed");

    // State was persisted despite the snapshot failure.
    let policy_get = client
        .get(format!("{base}/api/v1/policies/{policy_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let policy_get: Value = policy_get.json().await.unwrap();
    assert_eq!(policy_get["state"], "published");
    let domain_get = client
        .get(format!("{base}/api/v1/domains/{domain_id}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(
        domain_get.json::<Value>().await.unwrap()["status"],
        "active"
    );

    let ready_after = client
        .get(format!("{base}/health/ready"))
        .send()
        .await
        .unwrap();
    assert_eq!(ready_after.status(), 503);
    let ready_after: Value = ready_after.json().await.unwrap();
    assert_eq!(ready_after["status"], "not_ready");
    assert_eq!(ready_after["checks"]["snapshot_writer"], false);

    // Fix the path and wait for the background refresh to write the snapshot.
    std::fs::remove_file(&blocker).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    let mut recovered = false;
    while tokio::time::Instant::now() < deadline {
        let ready = client
            .get(format!("{base}/health/ready"))
            .send()
            .await
            .unwrap();
        if ready.status() == 200 {
            recovered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        recovered,
        "readiness did not recover after snapshot path fix"
    );
    let text = std::fs::read_to_string(&config.snapshot_path).unwrap();
    let snapshot = ValidatedSnapshot::parse(&text).unwrap();
    assert_eq!(snapshot.version(), 1);
    assert_eq!(
        snapshot.upstream_for("failing.example.test"),
        Some("http://127.0.0.1:7000")
    );

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn snapshot_refresher_extends_expiry_and_preserves_version() {
    let dir = TempDir::new().unwrap();
    let mut config = base_config(dir.path());
    config.snapshot_ttl_secs = 4;
    config.snapshot_refresh_secs = 1;
    setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let domain = create_and_verify_domain(
        &client,
        &base,
        &token,
        &resolver,
        "refresh.example.test",
        "http://127.0.0.1:7100",
    )
    .await;
    let policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&token)
        .json(&json!({"domain_id": domain["id"], "document": {"mode": "observe"}}))
        .send()
        .await
        .unwrap();
    let policy: Value = policy.json().await.unwrap();
    let publish = client
        .post(format!(
            "{base}/api/v1/policies/{}/publish",
            policy["id"].as_str().unwrap()
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(publish.status(), 200);

    let first =
        ValidatedSnapshot::parse(&std::fs::read_to_string(&config.snapshot_path).unwrap()).unwrap();
    let first_expiry = first.expires_at();
    assert_eq!(first.version(), 1);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let mut extended = false;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let text = match std::fs::read_to_string(&config.snapshot_path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let snapshot = match ValidatedSnapshot::parse(&text) {
            Ok(snapshot) => snapshot,
            Err(_) => continue,
        };
        if snapshot.expires_at() > first_expiry {
            assert_eq!(snapshot.version(), 1);
            assert_eq!(
                snapshot.upstream_for("refresh.example.test"),
                Some("http://127.0.0.1:7100")
            );
            extended = true;
            break;
        }
    }
    assert!(extended, "refresh task did not extend snapshot expiry");

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn startup_fails_with_missing_or_invalid_master_key() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    std::fs::remove_file(&config.master_key_path).unwrap();
    let resolver: std::sync::Arc<MockResolver> = Default::default();
    let err = lieshees_backend::start_with_resolver(config.clone(), resolver.clone())
        .await
        .err()
        .expect("startup must fail without master key");
    assert!(matches!(err, lieshees_backend::BackendError::Config(_)));

    std::fs::write(&config.master_key_path, b"too short").unwrap();
    let err = lieshees_backend::start_with_resolver(config, resolver)
        .await
        .err()
        .expect("startup must fail with invalid master key");
    assert!(matches!(err, lieshees_backend::BackendError::Config(_)));
}

#[tokio::test]
async fn create_admin_rejects_bad_username_password_and_duplicates() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    assert!(
        lieshees_backend::create_admin(&config, "ab", PASSWORD.as_str())
            .await
            .is_err()
    );
    let short_password: String = (0..8).map(|_| 'x').collect();
    assert!(
        lieshees_backend::create_admin(&config, "admin", &short_password)
            .await
            .is_err()
    );
    let created = lieshees_backend::create_admin(&config, "admin", PASSWORD.as_str())
        .await
        .unwrap();
    assert_eq!(created.role, "admin");
    let duplicate = lieshees_backend::create_admin(&config, "admin", PASSWORD.as_str()).await;
    assert!(matches!(
        duplicate,
        Err(lieshees_backend::BackendError::Conflict(_))
    ));
    let missing = lieshees_backend::create_token(&config, "nobody", "x", None).await;
    assert!(matches!(
        missing,
        Err(lieshees_backend::BackendError::NotFound(_))
    ));
    let bad_days = lieshees_backend::create_token(&config, "admin", "x", Some(0)).await;
    assert!(matches!(
        bad_days,
        Err(lieshees_backend::BackendError::Validation(_))
    ));
}

#[tokio::test]
async fn events_and_incidents_are_cursor_paginated() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();
    let domain = create_and_verify_domain(
        &client,
        &base,
        &token,
        &resolver,
        "events.example.test",
        "http://127.0.0.1:4500",
    )
    .await;
    let domain_id = domain["id"].as_str().unwrap().to_owned();
    {
        let conn = raw_conn(&config);
        for i in 0..3 {
            conn.execute(
                "INSERT INTO events (id, domain_id, occurred_at, rule_ids, action, risk, metadata, incident_id)
                 VALUES (?1, ?2, ?3, ?4, 'observe', 0.25, ?5, NULL)",
                rusqlite::params![
                    format!("evt-{i}"),
                    domain_id,
                    format!("2026-01-01T00:00:0{i}.000000000Z"),
                    "[\"R-01\"]",
                    format!("{{\"n\":{i}}}")
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO incidents (id, domain_id, opened_at, status, summary, confidence)
                 VALUES (?1, ?2, ?3, 'open', ?4, 0.5)",
                rusqlite::params![
                    format!("inc-{i}"),
                    domain_id,
                    format!("2026-01-01T00:00:0{i}.000000000Z"),
                    format!("summary {i}")
                ],
            )
            .unwrap();
        }
    }

    let page1 = client
        .get(format!("{base}/api/v1/events?limit=2"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(page1.status(), 200);
    let page1: Value = page1.json().await.unwrap();
    let items = page1["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "evt-2");
    assert_eq!(items[0]["rule_ids"], json!(["R-01"]));
    assert_eq!(items[0]["metadata"], json!({"n": 2}));
    assert_eq!(items[0]["risk"], 0.25);
    let cursor = page1["next_cursor"].as_str().unwrap().to_owned();
    let page2 = client
        .get(format!("{base}/api/v1/events?limit=2&cursor={cursor}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let page2: Value = page2.json().await.unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert_eq!(page2["items"][0]["id"], "evt-0");
    assert!(page2["next_cursor"].is_null());

    let incidents = client
        .get(format!("{base}/api/v1/incidents?limit=2"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let incidents: Value = incidents.json().await.unwrap();
    assert_eq!(incidents["items"].as_array().unwrap().len(), 2);
    assert_eq!(incidents["items"][0]["id"], "inc-2");
    assert_eq!(incidents["items"][0]["summary"], "summary 2");
    let cursor = incidents["next_cursor"].as_str().unwrap().to_owned();
    let page2 = client
        .get(format!("{base}/api/v1/incidents?limit=2&cursor={cursor}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    let page2: Value = page2.json().await.unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert!(page2["next_cursor"].is_null());

    backend.shutdown().await.unwrap();
}

async fn raw_get_path(port: u16, path: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        match stream.read(&mut tmp).await {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_owned())
        .unwrap_or_default();
    (status, body)
}

#[tokio::test]
async fn static_frontend_serving_keeps_api_and_health_envelopes() {
    let dir = TempDir::new().unwrap();
    let static_dir = dir.path().join("static");
    std::fs::create_dir_all(static_dir.join("assets")).unwrap();
    std::fs::write(
        static_dir.join("index.html"),
        "<!doctype html><html><body>lieshees dashboard</body></html>",
    )
    .unwrap();
    std::fs::write(
        static_dir.join("assets/app.js"),
        "console.log('lieshees dashboard');",
    )
    .unwrap();
    let secret_marker = "outside-static-root-secret";
    std::fs::write(dir.path().join("secret.txt"), secret_marker).unwrap();

    let mut config = base_config(dir.path());
    config.static_dir = Some(static_dir);
    let admin = setup_admin(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let port = backend.local_addr().port();
    let client = client();

    let index = client.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(index.status(), 200);
    let content_type = index
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(content_type.contains("text/html"), "{content_type}");
    assert_eq!(
        index
            .headers()
            .get("cache-control")
            .unwrap()
            .to_str()
            .unwrap(),
        "no-cache"
    );
    let body = index.text().await.unwrap();
    assert!(body.contains("lieshees dashboard"));

    let asset = client
        .get(format!("{base}/assets/app.js"))
        .send()
        .await
        .unwrap();
    assert_eq!(asset.status(), 200);
    let content_type = asset
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(content_type.contains("javascript"), "{content_type}");
    assert_eq!(
        asset
            .headers()
            .get("cache-control")
            .unwrap()
            .to_str()
            .unwrap(),
        "no-cache"
    );
    assert!(asset.text().await.unwrap().contains("console.log"));

    let missing = client
        .get(format!("{base}/does-not-exist"))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    assert_ne!(missing.text().await.unwrap(), body);

    // Unknown API paths still return the D-16 JSON envelope, never index.html.
    let unknown_api = client
        .get(format!("{base}/api/v1/nope"))
        .header("x-request-id", "rid-static-test")
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_api.status(), 404);
    let rid_header = unknown_api
        .headers()
        .get("x-request-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(rid_header, "rid-static-test");
    let body: Value = unknown_api.json().await.unwrap();
    assert_eq!(body["error"]["code"], "not_found");
    assert_eq!(body["error"]["request_id"], "rid-static-test");

    let unknown_health = client
        .get(format!("{base}/health/nope"))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_health.status(), 404);
    let body: Value = unknown_health.json().await.unwrap();
    assert_eq!(body["error"]["code"], "not_found");

    let live = client
        .get(format!("{base}/health/live"))
        .send()
        .await
        .unwrap();
    assert_eq!(live.status(), 200);
    let live_body: Value = live.json().await.unwrap();
    assert_eq!(live_body["status"], "ok");
    let ready = client
        .get(format!("{base}/health/ready"))
        .send()
        .await
        .unwrap();
    assert_eq!(ready.status(), 200);

    // Existing API endpoints still require auth even with static enabled.
    let unauth = client
        .get(format!("{base}/api/v1/domains"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), 401);
    let unauth_body: Value = unauth.json().await.unwrap();
    assert_eq!(unauth_body["error"]["code"], "unauthorized");

    // Traversal attempts (literal and percent-encoded) never escape static_dir.
    for path in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/assets/../../secret.txt",
        "/assets/%2e%2e/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/../Cargo.toml",
    ] {
        let (status, body) = raw_get_path(port, path).await;
        assert_ne!(status, 200, "traversal {path} returned 200: {body}");
        assert!(
            !body.contains(secret_marker) && !body.contains("[workspace]"),
            "traversal {path} leaked a file: {body}"
        );
    }

    let _ = admin;
    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn auth_session_reports_cookie_and_bearer_identity_without_secrets() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let admin = setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let unauthorized = client
        .get(format!("{base}/api/v1/auth/session"))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(unauthorized).await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], "unauthorized");
    assert!(!body["error"]["request_id"].as_str().unwrap().is_empty());

    let session = login_totp(&client, &base, &admin).await;
    let response = client
        .get(format!("{base}/api/v1/auth/session"))
        .header("cookie", &session.cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let text = response.text().await.unwrap();
    assert!(!text.contains(&session.csrf), "csrf token leaked: {text}");
    assert!(!text.contains(&admin.totp_secret_base32));
    assert!(!text.contains(PASSWORD.as_str()));
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["user"]["id"], admin.user_id);
    assert_eq!(body["user"]["username"], "admin");
    assert_eq!(body["user"]["role"], "admin");
    assert_eq!(body["auth"], "session");
    let expires_at = body["expires_at"].as_str().expect("session expiry");
    assert!(expires_at.contains('T'), "{expires_at}");
    assert!(body.get("csrf_token").is_none());

    let bearer = client
        .get(format!("{base}/api/v1/auth/session"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(bearer.status(), 200);
    let body: Value = bearer.json().await.unwrap();
    assert_eq!(body["user"]["id"], admin.user_id);
    assert_eq!(body["auth"], "token");
    assert!(body["expires_at"].is_null());

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn audit_list_requires_admin_and_paginates_real_mutations() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let admin = setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let unauthorized = client
        .get(format!("{base}/api/v1/audit"))
        .send()
        .await
        .unwrap();
    let (status, body) = error_envelope(unauthorized).await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], "unauthorized");

    let session = login_totp(&client, &base, &admin).await;
    let domain = create_domain(
        &client,
        &base,
        &token,
        "audit.example.test",
        "http://127.0.0.1:3000",
    )
    .await;
    let domain_id = domain["id"].as_str().unwrap().to_owned();

    let page1 = client
        .get(format!("{base}/api/v1/audit?limit=1"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(page1.status(), 200);
    let page1: Value = page1.json().await.unwrap();
    let items = page1["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["action"], "domain.create");
    assert_eq!(items[0]["target"], domain_id);
    assert_eq!(items[0]["actor_id"], admin.user_id);
    assert_eq!(items[0]["actor_username"], "admin");
    assert_eq!(items[0]["outcome"], "success");
    assert!(items[0]["policy_version"].is_null());
    assert!(items[0]["details"].is_object());
    assert!(!items[0]["id"].as_str().unwrap().is_empty());
    assert!(items[0]["time"].as_str().unwrap().contains('T'));
    let cursor = page1["next_cursor"]
        .as_str()
        .expect("more audit rows exist")
        .to_owned();

    let page2 = client
        .get(format!("{base}/api/v1/audit?limit=1&cursor={cursor}"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(page2.status(), 200);
    let page2: Value = page2.json().await.unwrap();
    let items = page2["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["action"], "auth.login");
    assert_eq!(items[0]["actor_username"], "admin");
    assert_ne!(items[0]["id"], page1["items"][0]["id"]);

    let filtered = client
        .get(format!("{base}/api/v1/audit?action=domain.create"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(filtered.status(), 200);
    let filtered: Value = filtered.json().await.unwrap();
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["items"][0]["target"], domain_id);

    // Walk every page (session cookie auth also works for GET without CSRF).
    let mut all = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let url = match &next {
            Some(cursor) => format!("{base}/api/v1/audit?limit=2&cursor={cursor}"),
            None => format!("{base}/api/v1/audit?limit=2"),
        };
        let response = client
            .get(url)
            .header("cookie", &session.cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let body: Value = response.json().await.unwrap();
        for item in body["items"].as_array().unwrap() {
            all.push(item.clone());
        }
        next = body["next_cursor"].as_str().map(str::to_owned);
        if next.is_none() {
            break;
        }
    }
    let actions: Vec<&str> = all
        .iter()
        .map(|item| item["action"].as_str().unwrap())
        .collect();
    assert!(actions.len() >= 3, "{actions:?}");
    assert_eq!(actions[0], "domain.create");
    assert_eq!(actions[1], "auth.login");
    assert!(actions.contains(&"token.create"), "{actions:?}");

    let dump = serde_json::to_string(&all).unwrap();
    assert!(!dump.contains(&admin.totp_secret_base32));
    assert!(!dump.contains(PASSWORD.as_str()));
    assert!(!dump.contains(&token));
    let cookie_value = session.cookie.split_once('=').unwrap().1;
    assert!(!dump.contains(cookie_value));
    assert!(!dump.contains(&session.csrf));
    assert!(!dump.contains("password_hash"));
    assert!(!dump.contains("csrf_hash"));
    assert!(!dump.contains("token_hash"));
    assert!(!dump.contains("totp_secret"));

    backend.shutdown().await.unwrap();
}

#[tokio::test]
async fn operational_views_return_real_backend_data_without_secrets() {
    let dir = TempDir::new().unwrap();
    let config = base_config(dir.path());
    let _admin = setup_admin(&config).await;
    let token = create_api_token(&config).await;
    let (backend, base, _resolver) = start_with_mock(config.clone(), Default::default()).await;
    let client = client();

    let unauth = client
        .get(format!("{base}/api/v1/traffic"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), 401);

    let domain = create_domain(
        &client,
        &base,
        &token,
        "views.example.test",
        "http://127.0.0.1:9",
    )
    .await;
    let domain_id = domain["id"].as_str().unwrap().to_owned();
    {
        let conn = raw_conn(&config);
        conn.execute(
            "INSERT INTO events (id, domain_id, occurred_at, rule_ids, action, risk, metadata, incident_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            rusqlite::params![
                "evt-view-1",
                domain_id,
                "2099-01-01T00:00:00.000000000Z",
                r#"["rule-view"]"#,
                "challenge",
                0.75_f64,
                r#"{"path":"/login"}"#
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO incidents (id, domain_id, opened_at, status, summary, confidence)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                "inc-view-1",
                domain_id,
                "2099-01-01T00:00:00.000000000Z",
                "open",
                "Repeated challenge failures",
                0.9_f64
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO decoy_sessions (id, domain_id, started_at, expires_at, budget_state)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                "decoy-view-1",
                domain_id,
                "2099-01-01T00:00:00.000000000Z",
                "2099-01-01T01:00:00.000000000Z",
                r#"{"requests":1}"#
            ],
        )
        .unwrap();
    }

    let traffic = client
        .get(format!("{base}/api/v1/traffic"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(traffic.status(), 200);
    let traffic: Value = traffic.json().await.unwrap();
    assert_eq!(traffic["window_days"], 14);
    assert_eq!(traffic["total_events"], 1);
    assert_eq!(traffic["window_events"], 1);
    assert_eq!(traffic["total_incidents"], 1);
    assert_eq!(traffic["daily"][0]["date"], "2099-01-01");
    assert_eq!(traffic["daily"][0]["events"], 1);
    assert_eq!(traffic["actions"][0]["action"], "challenge");
    assert_eq!(traffic["recent"][0]["id"], "evt-view-1");
    assert_eq!(traffic["recent"][0]["risk"], 0.75);

    let rate = client
        .get(format!("{base}/api/v1/rate-limits"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(rate.status(), 200);
    let rate: Value = rate.json().await.unwrap();
    assert_eq!(rate["login"]["max_failures"], 5);
    assert_eq!(rate["login"]["window_secs"], 900);
    assert_eq!(rate["login"]["scope"], "username+ip");
    assert_eq!(rate["traffic"]["enforcement"], false);

    let decoy = client
        .get(format!("{base}/api/v1/decoy"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(decoy.status(), 200);
    let decoy: Value = decoy.json().await.unwrap();
    assert_eq!(decoy["active"], 1);
    assert_eq!(decoy["total"], 1);
    assert_eq!(decoy["items"][0]["id"], "decoy-view-1");
    assert_eq!(decoy["items"][0]["budget_state"]["requests"], 1);

    let storage = client
        .get(format!("{base}/api/v1/storage"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(storage.status(), 200);
    let storage: Value = storage.json().await.unwrap();
    assert!(storage["database"]["size_bytes"].as_u64().unwrap() > 0);
    assert_eq!(storage["counts"]["domains"], 1);
    assert_eq!(storage["counts"]["events"], 1);
    assert_eq!(storage["counts"]["decoy_sessions"], 1);
    assert_eq!(storage["retention"]["events_days"], 7);
    assert_eq!(storage["retention"]["audit_days"], 365);

    let security = client
        .get(format!("{base}/api/v1/security"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(security.status(), 200);
    let security_text = security.text().await.unwrap();
    assert!(!security_text.contains(&token));
    assert!(!security_text.contains("token_hash"));
    assert!(!security_text.contains("ciphertext"));
    let security: Value = serde_json::from_str(&security_text).unwrap();
    assert_eq!(security["master_key_id"], "k1");
    assert_eq!(security["api_tokens"][0]["name"], "test-token");
    assert!(security["secrets"].is_array());
    assert!(security["active_sessions"].as_i64().unwrap() >= 0);

    let settings = client
        .get(format!("{base}/api/v1/settings"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(settings.status(), 200);
    let settings: Value = settings.json().await.unwrap();
    assert_eq!(settings["bind"], config.bind.to_string());
    assert_eq!(settings["login_max_failures"], 5);
    assert_eq!(settings["login_window_secs"], 900);
    assert_eq!(settings["argon2_memory_kib"], 1024);
    assert_eq!(settings["argon2_iterations"], 1);
    assert_eq!(settings["argon2_parallelism"], 1);
    assert_eq!(settings["snapshot_version"], 0);
    assert_eq!(settings["static_frontend_enabled"], false);

    {
        let conn = raw_conn(&config);
        conn.execute(
            "INSERT INTO events (id, domain_id, occurred_at, hostname, method, route_label, status_class, duration_ms, outcome, snapshot_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                "evt-telemetry", domain_id, "2099-01-02T00:00:00.000000000Z",
                "views.example.test", "GET", "other", 4, 13, "challenge", 7
            ],
        ).unwrap();
        conn.execute(
            "INSERT INTO events (id, domain_id, occurred_at) VALUES (?1, ?2, ?3)",
            rusqlite::params!["evt-unknown", domain_id, "2099-01-02T00:00:01.000000000Z"],
        )
        .unwrap();
    }
    let traffic: Value = client
        .get(format!("{base}/api/v1/traffic"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let daily = traffic["daily"].as_array().unwrap();
    assert_eq!(daily[0]["avg_risk"], 0.75);
    assert!(daily[1]["avg_risk"].is_null());
    assert!(daily[1]["max_risk"].is_null());
    let actions = traffic["actions"].as_array().unwrap();
    assert!(actions
        .iter()
        .any(|item| item["action"] == "challenge" && item["count"] == 2));
    assert!(actions
        .iter()
        .any(|item| item["action"] == "unknown" && item["count"] == 1));
    let recent = traffic["recent"].as_array().unwrap();
    let telemetry = recent
        .iter()
        .find(|event| event["id"] == "evt-telemetry")
        .unwrap();
    assert_eq!(telemetry["outcome"], "challenge");
    assert!(telemetry["action"].is_null());
    assert!(telemetry["risk"].is_null());
    assert_eq!(telemetry["hostname"], "views.example.test");
    assert_eq!(telemetry["method"], "GET");
    assert_eq!(telemetry["route_label"], "other");
    assert_eq!(telemetry["status_class"], 4);
    assert_eq!(telemetry["duration_ms"], 13);
    assert_eq!(telemetry["snapshot_version"], 7);
    let legacy = recent
        .iter()
        .find(|event| event["id"] == "evt-view-1")
        .unwrap();
    assert_eq!(legacy["action"], "challenge");
    assert!(legacy["outcome"].is_null());
    let events: Value = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let telemetry = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["id"] == "evt-telemetry")
        .unwrap();
    assert_eq!(telemetry["outcome"], "challenge");
    assert!(telemetry["risk"].is_null());

    backend.shutdown().await.unwrap();
}
