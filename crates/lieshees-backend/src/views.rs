use std::sync::Arc;

use axum::extract::{Extension, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::params;
use serde_json::{json, Value};

use crate::api::{parse_json_or_raw, AppState, AuthUser, RequestId};
use crate::db;
use crate::error::{ApiError, BackendError};
use crate::timeutil::{format_ts, now_rfc3339, now_utc};

fn file_size(path: &std::path::Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn sibling_path(path: &std::path::Path, suffix: &str) -> std::path::PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    std::path::PathBuf::from(value)
}

pub(crate) async fn get_traffic(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    let _ = auth;
    match traffic_inner(state).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn traffic_inner(state: Arc<AppState>) -> Result<Value, BackendError> {
    let db = Arc::clone(&state.db);
    let cutoff = format_ts(now_utc() - time::Duration::days(14));
    db.run(move |conn| {
        let total_events: i64 =
            conn.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        let total_incidents: i64 =
            conn.query_row("SELECT COUNT(*) FROM incidents", [], |row| row.get(0))?;
        let window_events: i64 = conn.query_row(
            "SELECT COUNT(*) FROM events WHERE occurred_at >= ?1",
            params![&cutoff],
            |row| row.get(0),
        )?;
        let mut daily_stmt = conn.prepare(
            "SELECT substr(occurred_at, 1, 10) AS day, COUNT(*),
                    AVG(risk), MAX(risk)
             FROM events
             WHERE occurred_at >= ?1
             GROUP BY day
             ORDER BY day ASC",
        )?;
        let daily = daily_stmt
            .query_map(params![&cutoff], |row| {
                Ok(json!({
                    "date": row.get::<_, String>(0)?,
                    "events": row.get::<_, i64>(1)?,
                    "avg_risk": row.get::<_, Option<f64>>(2)?,
                    "max_risk": row.get::<_, Option<f64>>(3)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut action_stmt = conn.prepare(
            "SELECT COALESCE(outcome, action, 'unknown') AS decision, COUNT(*)
             FROM events
             WHERE occurred_at >= ?1
             GROUP BY decision
             ORDER BY COUNT(*) DESC
             LIMIT 20",
        )?;
        let actions = action_stmt
            .query_map(params![&cutoff], |row| {
                Ok(json!({
                    "action": row.get::<_, String>(0)?,
                    "count": row.get::<_, i64>(1)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut recent_stmt = conn.prepare(
            "SELECT id, domain_id, occurred_at, rule_ids, action, risk, metadata, incident_id,
                    hostname, method, route_label, status_class, duration_ms, outcome, snapshot_version,
                    risk_state
             FROM events
             WHERE occurred_at >= ?1
             ORDER BY occurred_at DESC
             LIMIT 20",
        )?;
        let recent = recent_stmt
            .query_map(params![&cutoff], |row| {
                let rule_ids: Option<String> = row.get(3)?;
                let metadata: Option<String> = row.get(6)?;
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "domain_id": row.get::<_, Option<String>>(1)?,
                    "occurred_at": row.get::<_, String>(2)?,
                    "rule_ids": parse_json_or_raw(rule_ids),
                    "action": row.get::<_, Option<String>>(4)?,
                    "risk": row.get::<_, Option<f64>>(5)?,
                    "metadata": parse_json_or_raw(metadata),
                    "incident_id": row.get::<_, Option<String>>(7)?,
                    "hostname": row.get::<_, Option<String>>(8)?,
                    "method": row.get::<_, Option<String>>(9)?,
                    "route_label": row.get::<_, Option<String>>(10)?,
                    "status_class": row.get::<_, Option<i64>>(11)?,
                    "duration_ms": row.get::<_, Option<i64>>(12)?,
                    "outcome": row.get::<_, Option<String>>(13)?,
                    "snapshot_version": row.get::<_, Option<i64>>(14)?,
                    "risk_state": row.get::<_, Option<String>>(15)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({
            "window_days": 14,
            "since": cutoff,
            "total_events": total_events,
            "total_incidents": total_incidents,
            "window_events": window_events,
            "daily": daily,
            "actions": actions,
            "recent": recent,
        }))
    })
    .await
}

pub(crate) async fn get_rate_limits(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    if let Err(err) = auth.require_admin() {
        return ApiError::from_backend(err).with_rid(rid).into_response();
    }
    let config = &state.config;
    Json(json!({
        "login": {
            "max_failures": config.login_max_failures,
            "window_secs": config.login_window_secs,
            "scope": "username+ip",
            "storage": "in-memory",
        },
        "traffic": {
            "enforcement": false,
            "note": "Guard traffic throttling rules are not implemented yet. Only the backend login limiter above is active."
        }
    }))
    .into_response()
}

pub(crate) async fn get_decoy(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    if let Err(err) = auth.require_admin() {
        return ApiError::from_backend(err).with_rid(rid).into_response();
    }
    let now = now_rfc3339();
    let result = state
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, domain_id, started_at, expires_at, budget_state
                 FROM decoy_sessions
                 ORDER BY started_at DESC
                 LIMIT 100",
            )?;
            let items = stmt
                .query_map([], |row| {
                    let budget_state: Option<String> = row.get(4)?;
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "domain_id": row.get::<_, Option<String>>(1)?,
                        "started_at": row.get::<_, String>(2)?,
                        "expires_at": row.get::<_, String>(3)?,
                        "budget_state": parse_json_or_raw(budget_state),
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let active: i64 = conn.query_row(
                "SELECT COUNT(*) FROM decoy_sessions WHERE expires_at > ?1",
                params![&now],
                |row| row.get(0),
            )?;
            let total: i64 =
                conn.query_row("SELECT COUNT(*) FROM decoy_sessions", [], |row| row.get(0))?;
            Ok(json!({
                "items": items,
                "active": active,
                "expired": total.saturating_sub(active),
                "total": total,
            }))
        })
        .await;
    match result {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

pub(crate) async fn get_storage(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    if let Err(err) = auth.require_admin() {
        return ApiError::from_backend(err).with_rid(rid).into_response();
    }
    let db_path = &state.config.db_path;
    let db_bytes = file_size(db_path);
    let wal_bytes = file_size(&sibling_path(db_path, "-wal"));
    let shm_bytes = file_size(&sibling_path(db_path, "-shm"));
    let snapshot_bytes = file_size(&state.config.snapshot_path);
    let db = Arc::clone(&state.db);
    let result = db
        .run(move |conn| {
            let count =
                |sql: &str| -> rusqlite::Result<i64> { conn.query_row(sql, [], |row| row.get(0)) };
            let last_snapshot_at = db::get_state(conn, "last_snapshot_at")?;
            Ok(json!({
                "database": {
                    "size_bytes": db_bytes + wal_bytes + shm_bytes,
                    "db_bytes": db_bytes,
                    "wal_bytes": wal_bytes,
                    "shm_bytes": shm_bytes,
                },
                "snapshot": {
                    "exists": snapshot_bytes > 0,
                    "size_bytes": snapshot_bytes,
                    "last_snapshot_at": last_snapshot_at,
                },
                "counts": {
                    "domains": count("SELECT COUNT(*) FROM domains")?,
                    "policies": count("SELECT COUNT(*) FROM policy_versions")?,
                    "events": count("SELECT COUNT(*) FROM events")?,
                    "incidents": count("SELECT COUNT(*) FROM incidents")?,
                    "audit_logs": count("SELECT COUNT(*) FROM audit_logs")?,
                    "challenge_sessions": count("SELECT COUNT(*) FROM challenge_sessions")?,
                    "decoy_sessions": count("SELECT COUNT(*) FROM decoy_sessions")?,
                },
                "retention": {
                    "events_days": 7,
                    "incidents_days": 90,
                    "audit_days": 365,
                    "challenge_ttl_secs": state.config.challenge_ttl_secs,
                    "decoy_ttl_secs": 3600,
                },
            }))
        })
        .await;
    match result {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

pub(crate) async fn get_security(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    if let Err(err) = auth.require_admin() {
        return ApiError::from_backend(err).with_rid(rid).into_response();
    }
    let now = now_rfc3339();
    let master_key_id = state.config.master_key_id.clone();
    let secure_cookies = state.config.secure_cookies;
    let session_ttl_secs = state.config.session_ttl_secs;
    let result = state
        .db
        .run(move |conn| {
            let mut secrets_stmt = conn.prepare(
                "SELECT s.id, s.user_id, u.username, s.type, s.key_id, s.format_version, s.created_at
                 FROM secrets s
                 LEFT JOIN users u ON u.id = s.user_id
                 ORDER BY s.created_at DESC
                 LIMIT 100",
            )?;
            let secrets = secrets_stmt
                .query_map([], |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "user_id": row.get::<_, String>(1)?,
                        "username": row.get::<_, Option<String>>(2)?,
                        "type": row.get::<_, String>(3)?,
                        "key_id": row.get::<_, String>(4)?,
                        "format_version": row.get::<_, i64>(5)?,
                        "created_at": row.get::<_, String>(6)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut tokens_stmt = conn.prepare(
                "SELECT t.id, t.user_id, u.username, t.name, t.created_at, t.expires_at,
                        t.last_used_at, t.revoked_at
                 FROM api_tokens t
                 LEFT JOIN users u ON u.id = t.user_id
                 ORDER BY t.created_at DESC
                 LIMIT 100",
            )?;
            let api_tokens = tokens_stmt
                .query_map([], |row| {
                    Ok(json!({
                        "id": row.get::<_, String>(0)?,
                        "user_id": row.get::<_, String>(1)?,
                        "username": row.get::<_, Option<String>>(2)?,
                        "name": row.get::<_, String>(3)?,
                        "created_at": row.get::<_, String>(4)?,
                        "expires_at": row.get::<_, Option<String>>(5)?,
                        "last_used_at": row.get::<_, Option<String>>(6)?,
                        "revoked_at": row.get::<_, Option<String>>(7)?,
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let active_sessions: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sessions WHERE expires_at > ?1",
                params![&now],
                |row| row.get(0),
            )?;
            let recovery_codes_unused: i64 = conn.query_row(
                "SELECT COUNT(*) FROM recovery_codes WHERE used_at IS NULL",
                [],
                |row| row.get(0),
            )?;
            Ok(json!({
                "master_key_id": master_key_id,
                "secure_cookies": secure_cookies,
                "session_ttl_secs": session_ttl_secs,
                "active_sessions": active_sessions,
                "recovery_codes_unused": recovery_codes_unused,
                "secrets": secrets,
                "api_tokens": api_tokens,
            }))
        })
        .await;
    match result {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

pub(crate) async fn get_settings(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    if let Err(err) = auth.require_admin() {
        return ApiError::from_backend(err).with_rid(rid).into_response();
    }
    let config = &state.config;
    let db = Arc::clone(&state.db);
    let snapshot = db
        .run(move |conn| {
            Ok(json!({
                "snapshot_version": db::snapshot_version(conn)?,
                "last_snapshot_at": db::get_state(conn, "last_snapshot_at")?,
            }))
        })
        .await;
    match snapshot {
        Ok(values) => Json(json!({
            "bind": config.bind.to_string(),
            "master_key_id": config.master_key_id,
            "snapshot_ttl_secs": config.snapshot_ttl_secs,
            "snapshot_refresh_secs": config.snapshot_refresh_secs,
            "session_ttl_secs": config.session_ttl_secs,
            "login_max_failures": config.login_max_failures,
            "login_window_secs": config.login_window_secs,
            "argon2_memory_kib": config.argon2_memory_kib,
            "argon2_iterations": config.argon2_iterations,
            "argon2_parallelism": config.argon2_parallelism,
            "secure_cookies": config.secure_cookies,
            "static_frontend_enabled": config.static_dir.is_some(),
            "challenge_exemptions": &config.challenge_exemptions,
            "snapshot_version": values["snapshot_version"],
            "last_snapshot_at": values["last_snapshot_at"],
        }))
        .into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}
