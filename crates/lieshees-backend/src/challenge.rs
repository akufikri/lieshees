use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Extension, Path, State};
use axum::http::header::{CACHE_CONTROL, COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use lieshees_core::canonical_hostname;
use lieshees_core::challenge::{
    canonicalize_request_path, clearance_key_id, derive_clearance_seed,
    generate_layout_with_move_limit, hash_binding_token, is_challenge_api_path, sign_clearance,
    ChallengeState, ClearanceClaims, Direction, MoveOutcome, Observation, CLEARANCE_TTL_SECS,
    MAX_STATE_BYTES,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use time::OffsetDateTime;

use crate::api::{AppState, AuthUser, RequestId};
use crate::config::BackendConfig;
use crate::crypto::{random_bytes, random_token, sha256_hex};
use crate::db::{self, AuditEntry, Db};
use crate::error::{ApiError, BackendError};
use crate::policy::{parse_policy_document, PolicyDocument};
use crate::rate_limit::WindowRateLimiter;
use crate::timeutil::{after_secs, format_ts, now_rfc3339, now_utc, parse_ts};

const MAX_ISSUE_BODY_BYTES: usize = 2048;
const MAX_MOVE_BODY_BYTES: usize = 1024;

#[derive(Clone, Copy)]
enum ChallengeMetric {
    Issued,
    Completed,
    ExpiredAbandoned,
    Superseded,
    InvalidAttempts,
    FallbackSessions,
}

impl ChallengeMetric {
    fn column(self) -> &'static str {
        match self {
            Self::Issued => "issued",
            Self::Completed => "completed",
            Self::ExpiredAbandoned => "expired_abandoned",
            Self::Superseded => "superseded",
            Self::InvalidAttempts => "invalid_attempts",
            Self::FallbackSessions => "fallback_sessions",
        }
    }
}

fn bump_challenge_metric_on(
    conn: &Connection,
    day: &str,
    metric: ChallengeMetric,
    count: i64,
) -> rusqlite::Result<()> {
    if count <= 0 {
        return Ok(());
    }
    let column = metric.column();
    let sql = format!(
        "INSERT INTO challenge_daily_metrics (day, {column}) VALUES (?1, ?2)
         ON CONFLICT(day) DO UPDATE SET {column} = {column} + excluded.{column}"
    );
    conn.execute(&sql, params![day, count])?;
    Ok(())
}

fn bump_challenge_metric(
    conn: &Connection,
    metric: ChallengeMetric,
    count: i64,
) -> rusqlite::Result<()> {
    if count <= 0 {
        return Ok(());
    }
    let now = format_ts(now_utc());
    bump_challenge_metric_on(conn, &now[..10], metric, count)
}

pub(crate) struct ChallengeLimiters {
    per_ip: WindowRateLimiter,
    per_session: WindowRateLimiter,
}

impl ChallengeLimiters {
    pub(crate) fn new(config: &BackendConfig) -> Self {
        Self {
            per_ip: WindowRateLimiter::new(
                config.challenge_issue_per_ip,
                config.challenge_issue_window_secs,
            ),
            per_session: WindowRateLimiter::new(
                config.challenge_issue_per_session,
                config.challenge_issue_window_secs,
            ),
        }
    }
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

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for header in headers.get_all(COOKIE) {
        let Ok(raw) = header.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            if let Some((key, value)) = part.trim().split_once('=') {
                if key.trim() == name {
                    let value = value.trim();
                    if !value.is_empty() {
                        return Some(value.to_owned());
                    }
                }
            }
        }
    }
    None
}

fn cookie_header(name: &str, value: &str, max_age: u64, secure: bool) -> String {
    let secure_part = if secure { "; Secure" } else { "" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure_part}")
}

fn client_ip(headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    if peer.ip().is_loopback() {
        if let Some(forwarded) = headers
            .get("x-lieshees-client-ip")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<IpAddr>().ok())
        {
            return forwarded;
        }
    }
    peer.ip()
}

fn rate_limited(rid: &str, retry_after: u64, message: &str) -> Response {
    let mut error = ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message);
    error.retry_after = Some(retry_after.max(1));
    error.with_rid(rid.to_owned()).into_response()
}

async fn parse_body<T: DeserializeOwned>(
    body: Body,
    limit: usize,
    rid: &str,
) -> Result<T, ApiError> {
    let bytes = axum::body::to_bytes(body, limit).await.map_err(|_| {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_request",
            format!("request body too large (limit {limit} bytes)"),
        )
        .with_rid(rid.to_owned())
    })?;
    if bytes.is_empty() {
        return Err(ApiError::invalid_request("request body is required").with_rid(rid.to_owned()));
    }
    serde_json::from_slice(&bytes).map_err(|e| {
        let error = match e.classify() {
            serde_json::error::Category::Data => {
                ApiError::validation_failed(format!("invalid request body: {e}"))
            }
            _ => ApiError::invalid_request("malformed JSON body"),
        };
        error.with_rid(rid.to_owned())
    })
}

fn retry_after_until(expires_at: &str, now: OffsetDateTime) -> u64 {
    let expires = parse_ts(expires_at).unwrap_or(now);
    let remaining = expires - now;
    if remaining.is_negative() {
        1
    } else {
        let seconds = remaining.whole_seconds().max(0) as u64;
        seconds + u64::from(remaining.subsec_nanoseconds() > 0)
    }
    .max(1)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueRequest {
    host: String,
    path: String,
}

#[derive(Debug, Serialize)]
struct IssueResponse {
    id: String,
    expires_at: String,
    observation: Observation,
    moves_left: u64,
    attempts_left: u32,
}

/// Public visitor flow: issue a server-authoritative challenge bound to an
/// HttpOnly cookie. No admin authentication or CSRF token is required.
pub(crate) async fn issue_session(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let req: IssueRequest = match parse_body(body, MAX_ISSUE_BODY_BYTES, &rid).await {
        Ok(value) => value,
        Err(err) => return err.into_response(),
    };
    let host = match canonical_hostname(req.host.trim()) {
        Ok(host) => host,
        Err(_) => {
            return ApiError::validation_failed("invalid host")
                .with_rid(rid)
                .into_response()
        }
    };
    let raw_path = req.path.trim();
    if raw_path.is_empty()
        || raw_path.len() > 2048
        || !raw_path.starts_with('/')
        || raw_path.bytes().any(|b| !(0x21..=0x7e).contains(&b))
    {
        return ApiError::validation_failed("invalid challenge request path")
            .with_rid(rid)
            .into_response();
    }
    let path = match canonicalize_request_path(raw_path) {
        Ok(path) if path.len() <= 2048 => path,
        _ => {
            return ApiError::validation_failed("invalid challenge request path")
                .with_rid(rid)
                .into_response();
        }
    };
    if state.config.challenge_exemptions.matches_canonical(&path) || is_challenge_api_path(&path) {
        return ApiError::not_found("challenge is not configured for this path")
            .with_rid(rid)
            .into_response();
    }

    let ip = client_ip(&headers, peer);
    if let Err(retry_after) = state
        .challenge_limits
        .per_ip
        .check_and_record(&format!("ip:{ip}"))
    {
        return rate_limited(&rid, retry_after, "challenge issuance rate limit exceeded");
    }

    let secure = state.config.secure_cookies;
    let existing_binding = cookie_value(&headers, challenge_cookie_name(secure));
    let (binding, binding_hash, new_binding) = match existing_binding {
        Some(raw) => {
            let hash = hash_binding_token(&raw);
            if let Err(retry_after) = state
                .challenge_limits
                .per_session
                .check_and_record(&format!("session:{hash}"))
            {
                return rate_limited(
                    &rid,
                    retry_after,
                    "challenge session issuance rate limit exceeded",
                );
            }
            (raw, hash, false)
        }
        None => {
            let raw = match random_token(32) {
                Ok(token) => token,
                Err(err) => {
                    return ApiError::from_backend(err).with_rid(rid).into_response();
                }
            };
            let hash = hash_binding_token(&raw);
            (raw, hash, true)
        }
    };
    let _ = new_binding;

    let config_ttl = state.config.challenge_ttl_secs;
    let max_moves = state.config.challenge_max_moves;
    let max_invalid = state.config.challenge_max_invalid_attempts;
    let path_for_closure = path;
    let host_for_closure = host;
    let binding_hash_for_closure = binding_hash;

    let result = state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let policy_row: Option<(String, String)> = tx
                .query_row(
                    "SELECT d.id, p.policy_document
                     FROM domains d
                     JOIN policy_versions p
                       ON p.domain_id = d.id AND p.state = 'published'
                     WHERE d.hostname = ?1
                       AND d.status = 'active'
                       AND d.verification_state = 'verified'
                     ORDER BY p.version DESC
                     LIMIT 1",
                    [&host_for_closure],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((domain_id, document_text)) = policy_row else {
                return Err(BackendError::NotFound(
                    "challenge is not configured for this host".into(),
                ));
            };
            let document_value: Value = serde_json::from_str(&document_text)
                .map_err(|_| BackendError::Internal("stored policy document is invalid".into()))?;
            let document = parse_policy_document(&document_value)
                .map_err(|_| BackendError::Internal("stored policy document is invalid".into()))?;
            let PolicyDocument::Challenge { challenge, .. } = document else {
                return Err(BackendError::NotFound(
                    "challenge is not configured for this host".into(),
                ));
            };
            let rule = challenge.rule();
            let Some(scope) = rule.matched_scope(&path_for_closure) else {
                return Err(BackendError::NotFound(
                    "challenge is not configured for this path".into(),
                ));
            };
            let scope = scope.to_owned();
            let mut seed = [0u8; 32];
            random_bytes(&mut seed)?;
            let layout = generate_layout_with_move_limit(
                seed,
                challenge.difficulty(),
                challenge.variant,
                max_moves,
            );
            let state_value = ChallengeState::new(layout, scope.clone());
            state_value
                .validate()
                .map_err(|e| BackendError::Internal(format!("generated challenge invalid: {e}")))?;
            let state_json = serde_json::to_string(&state_value)
                .map_err(|e| BackendError::Internal(format!("challenge encoding failed: {e}")))?;
            if state_json.len() > MAX_STATE_BYTES {
                return Err(BackendError::Internal(
                    "challenge state exceeds size bound".into(),
                ));
            }
            let observation = state_value.observation();
            let now = now_utc();
            let now_ts = now_rfc3339();
            let expires_at = format_ts(after_secs(now, config_ttl));
            let raw_id = uuid::Uuid::new_v4().to_string();
            let id_hash = sha256_hex(raw_id.as_bytes());

            // One active challenge per binding/session: supersede any prior row.
            let superseded = tx.execute(
                "UPDATE challenge_sessions SET consumed_at = ?1
                 WHERE binding_hash = ?2 AND consumed_at IS NULL",
                params![now_ts, binding_hash_for_closure],
            )?;
            if superseded > 0 {
                bump_challenge_metric(&tx, ChallengeMetric::Superseded, superseded as i64)?;
            }
            tx.execute(
                "INSERT INTO challenge_sessions
                 (id_hash, domain_id, binding_hash, state, expires_at, consumed_at,
                  moves_used, moves_limit, invalid_attempts, invalid_limit, last_seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, 0, ?6, 0, ?7, 0)",
                params![
                    id_hash,
                    domain_id,
                    binding_hash_for_closure,
                    state_json,
                    expires_at,
                    max_moves as i64,
                    max_invalid as i64
                ],
            )?;
            bump_challenge_metric(&tx, ChallengeMetric::Issued, 1)?;
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: None,
                    action: "challenge.issue",
                    target: Some(&domain_id),
                    outcome: "success",
                    policy_version: None,
                    details: Some(&json!({
                        "domain_id": domain_id,
                        "scope": scope,
                        "expires_at": expires_at,
                        "max_moves": max_moves,
                        "max_invalid_attempts": max_invalid
                    })),
                },
            )?;
            let target = expires_at.clone();
            tx.commit()?;
            Ok(IssueResponse {
                id: raw_id,
                expires_at: target,
                observation,
                moves_left: max_moves,
                attempts_left: max_invalid,
            })
        })
        .await;

    match result {
        Ok(issued) => {
            let cookie = cookie_header(challenge_cookie_name(secure), &binding, config_ttl, secure);
            let mut response = (StatusCode::CREATED, Json(json!(issued))).into_response();
            if let Ok(value) = HeaderValue::from_str(&cookie) {
                response.headers_mut().append(SET_COOKIE, value);
            }
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

#[derive(Debug, Serialize)]
struct ChallengeView {
    id: String,
    expires_at: String,
    observation: Observation,
    moves_left: u64,
    attempts_left: u32,
}

struct StoredSession {
    binding_hash: String,
    state: String,
    expires_at: String,
    consumed_at: Option<String>,
    moves_used: i64,
    moves_limit: i64,
    invalid_attempts: i64,
    invalid_limit: i64,
    last_seq: i64,
    fallback_used: i64,
}

fn validate_loaded_state(row: &StoredSession) -> Result<ChallengeState, BackendError> {
    if row.state.len() > MAX_STATE_BYTES {
        return Err(BackendError::Internal(
            "stored challenge state exceeds size bound".into(),
        ));
    }
    let state: ChallengeState = serde_json::from_str(&row.state)
        .map_err(|_| BackendError::Internal("stored challenge state is invalid".into()))?;
    state
        .validate()
        .map_err(|_| BackendError::Internal("stored challenge state is invalid".into()))?;
    if row.moves_used < 0
        || row.moves_limit < 0
        || row.invalid_attempts < 0
        || row.invalid_limit < 0
        || row.last_seq < 0
        || !matches!(row.fallback_used, 0 | 1)
    {
        return Err(BackendError::Internal(
            "stored challenge counters are invalid".into(),
        ));
    }
    if state.moves_used != row.moves_used as u64
        || state.invalid_attempts != row.invalid_attempts as u32
        || state.last_seq != row.last_seq as u64
    {
        return Err(BackendError::Internal(
            "stored challenge counters are inconsistent".into(),
        ));
    }
    let Some(required) = state.layout.shortest_required_steps() else {
        return Err(BackendError::Internal(
            "stored challenge layout is unsolvable".into(),
        ));
    };
    if required as u64 > row.moves_limit as u64 {
        return Err(BackendError::Internal(
            "stored challenge layout exceeds move budget".into(),
        ));
    }
    Ok(state)
}

/// Resume an active challenge bound to the caller's HttpOnly cookie.
pub(crate) async fn get_session(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if id.is_empty() || id.len() > 128 {
        return ApiError::not_found("challenge session not found")
            .with_rid(rid)
            .into_response();
    }
    let id_hash = sha256_hex(id.as_bytes());
    let secure = state.config.secure_cookies;
    let binding = cookie_value(&headers, challenge_cookie_name(secure));
    let binding_hash = binding.as_deref().map(hash_binding_token);
    let now = now_utc();

    let result = state
        .db
        .run(move |conn| {
            let row: Option<StoredSession> = conn
                .query_row(
                    "SELECT binding_hash, state, expires_at, consumed_at,
                            moves_used, moves_limit, invalid_attempts, invalid_limit, last_seq,
                            fallback_used
                     FROM challenge_sessions WHERE id_hash = ?1",
                    [&id_hash],
                    |row| {
                        Ok(StoredSession {
                            binding_hash: row.get(0)?,
                            state: row.get(1)?,
                            expires_at: row.get(2)?,
                            consumed_at: row.get(3)?,
                            moves_used: row.get(4)?,
                            moves_limit: row.get(5)?,
                            invalid_attempts: row.get(6)?,
                            invalid_limit: row.get(7)?,
                            last_seq: row.get(8)?,
                            fallback_used: row.get(9)?,
                        })
                    },
                )
                .optional()?;
            let Some(row) = row else {
                return Err(BackendError::NotFound("challenge session not found".into()));
            };
            let Some(binding_hash) = binding_hash else {
                return Err(BackendError::ForbiddenMessage(
                    "challenge binding cookie is missing or invalid".into(),
                ));
            };
            if !lieshees_backend_constant_eq(&binding_hash, &row.binding_hash) {
                return Err(BackendError::ForbiddenMessage(
                    "challenge binding cookie is missing or invalid".into(),
                ));
            }
            if row.consumed_at.is_some() {
                return Err(BackendError::Conflict(
                    "challenge session already consumed".into(),
                ));
            }
            if parse_ts(&row.expires_at)
                .map(|exp| exp <= now)
                .unwrap_or(true)
            {
                return Err(BackendError::Expired("challenge session expired".into()));
            }
            let challenge = validate_loaded_state(&row)?;
            let moves_left = (row.moves_limit as u64).saturating_sub(row.moves_used as u64);
            let attempts_left =
                (row.invalid_limit as u32).saturating_sub(row.invalid_attempts as u32);
            Ok(ChallengeView {
                id: id.clone(),
                expires_at: row.expires_at,
                observation: challenge.observation(),
                moves_left,
                attempts_left,
            })
        })
        .await;

    match result {
        Ok(view) => {
            let mut response = Json(json!(view)).into_response();
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

// Small indirection keeps the constant-time comparison used in this module
// explicit without duplicating crypto helpers.
fn lieshees_backend_constant_eq(a: &str, b: &str) -> bool {
    crate::crypto::constant_time_eq(a.as_bytes(), b.as_bytes())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveRequest {
    seq: u64,
    direction: Direction,
    #[serde(default)]
    fallback: bool,
}

struct MoveResult {
    outcome: MoveOutcome,
    observation: Observation,
    moves_left: u64,
    attempts_left: u32,
    clearance: Option<(String, String, u64)>,
}

/// Apply one server-authoritative move. Completion atomically consumes the
/// challenge and sets the HttpOnly clearance cookie. The response never
/// contains the clearance token or a client-supplied solved flag.
pub(crate) async fn move_session(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let req: MoveRequest = match parse_body(body, MAX_MOVE_BODY_BYTES, &rid).await {
        Ok(value) => value,
        Err(err) => return err.into_response(),
    };
    if id.is_empty() || id.len() > 128 {
        return ApiError::not_found("challenge session not found")
            .with_rid(rid)
            .into_response();
    }
    if req.seq == 0 {
        return ApiError::validation_failed("seq must be >= 1")
            .with_rid(rid)
            .into_response();
    }
    let id_hash = sha256_hex(id.as_bytes());
    let secure = state.config.secure_cookies;
    let binding = cookie_value(&headers, challenge_cookie_name(secure));
    let binding_hash = binding.as_deref().map(hash_binding_token);
    let clearance_ttl = state.config.clearance_ttl_secs;
    let clearance_seed = derive_clearance_seed(state.master_key.key_bytes());
    let direction = req.direction;
    let seq = req.seq;
    let fallback = req.fallback;

    let result = state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let row: Option<(StoredSession, Option<String>)> = tx
                .query_row(
                    "SELECT c.binding_hash, c.state, c.expires_at, c.consumed_at,
                            c.moves_used, c.moves_limit, c.invalid_attempts, c.invalid_limit,
                            c.last_seq, c.fallback_used, d.hostname
                     FROM challenge_sessions c
                     LEFT JOIN domains d ON d.id = c.domain_id
                     WHERE c.id_hash = ?1",
                    [&id_hash],
                    |row| {
                        Ok((
                            StoredSession {
                                binding_hash: row.get(0)?,
                                state: row.get(1)?,
                                expires_at: row.get(2)?,
                                consumed_at: row.get(3)?,
                                moves_used: row.get(4)?,
                                moves_limit: row.get(5)?,
                                invalid_attempts: row.get(6)?,
                                invalid_limit: row.get(7)?,
                                last_seq: row.get(8)?,
                                fallback_used: row.get(9)?,
                            },
                            row.get(10)?,
                        ))
                    },
                )
                .optional()?;
            let Some((row, host)) = row else {
                return Err(BackendError::NotFound("challenge session not found".into()));
            };
            let fallback_new = fallback && row.fallback_used == 0;
            let fallback_used = i64::from(fallback || row.fallback_used != 0);
            let Some(binding_hash) = binding_hash else {
                return Err(BackendError::ForbiddenMessage(
                    "challenge binding cookie is missing or invalid".into(),
                ));
            };
            if !lieshees_backend_constant_eq(&binding_hash, &row.binding_hash) {
                return Err(BackendError::ForbiddenMessage(
                    "challenge binding cookie is missing or invalid".into(),
                ));
            }
            if row.consumed_at.is_some() {
                return Err(BackendError::Conflict(
                    "challenge session already consumed".into(),
                ));
            }
            let now = now_utc();
            if parse_ts(&row.expires_at)
                .map(|exp| exp <= now)
                .unwrap_or(true)
            {
                return Err(BackendError::Expired("challenge session expired".into()));
            }
            let now_ts = format_ts(now);
            if row.moves_used >= row.moves_limit || row.invalid_attempts >= row.invalid_limit {
                return Err(BackendError::RateLimited {
                    retry_after: retry_after_until(&row.expires_at, now),
                });
            }
            if row.last_seq < 0 || seq != (row.last_seq as u64).saturating_add(1) {
                return Err(BackendError::Conflict("move sequence mismatch".into()));
            }
            let mut challenge = validate_loaded_state(&row)?;
            let moves_limit = row.moves_limit as u64;
            let invalid_limit = row.invalid_limit as u32;
            let outcome = challenge.apply_move(direction);
            challenge.last_seq = seq;
            let state_json = serde_json::to_string(&challenge)
                .map_err(|_| BackendError::Internal("challenge encoding failed".into()))?;
            if state_json.len() > MAX_STATE_BYTES {
                return Err(BackendError::Internal(
                    "challenge state exceeds size bound".into(),
                ));
            }
            let observation = challenge.observation();
            let moves_left = moves_limit.saturating_sub(challenge.moves_used);
            let attempts_left = invalid_limit.saturating_sub(challenge.invalid_attempts);

            if outcome == MoveOutcome::Completed {
                let Some(host) = host else {
                    return Err(BackendError::Conflict(
                        "challenge domain is no longer available".into(),
                    ));
                };
                let nonce = random_token(16)?;
                let iat = now.unix_timestamp();
                let exp = iat.saturating_add(clearance_ttl as i64);
                let claims = ClearanceClaims {
                    v: 1,
                    kid: clearance_key_id().to_owned(),
                    host,
                    scope: challenge.scope.clone(),
                    binding_hash: row.binding_hash.clone(),
                    challenge_id_hash: id_hash.clone(),
                    iat,
                    exp,
                    nonce: nonce.clone(),
                };
                let token = sign_clearance(&clearance_seed, &claims)
                    .map_err(|e| BackendError::Crypto(format!("clearance signing failed: {e}")))?;
                let clearance_expires_at = format_ts(after_secs(now, clearance_ttl));
                let updated = tx.execute(
                    "UPDATE challenge_sessions
                     SET state = ?1, moves_used = ?2, invalid_attempts = ?3,
                         last_seq = ?4, consumed_at = ?5, clearance_issued_at = ?5,
                         clearance_expires_at = ?6, clearance_nonce = ?7, fallback_used = ?8
                     WHERE id_hash = ?9 AND binding_hash = ?10
                       AND consumed_at IS NULL AND expires_at > ?11",
                    params![
                        state_json,
                        challenge.moves_used as i64,
                        challenge.invalid_attempts as i64,
                        seq as i64,
                        now_ts,
                        clearance_expires_at,
                        nonce,
                        fallback_used,
                        id_hash,
                        row.binding_hash,
                        now_ts
                    ],
                )?;
                if updated != 1 {
                    return Err(BackendError::Conflict(
                        "challenge session already consumed or expired".into(),
                    ));
                }
                bump_challenge_metric(&tx, ChallengeMetric::Completed, 1)?;
                if fallback_new {
                    bump_challenge_metric(&tx, ChallengeMetric::FallbackSessions, 1)?;
                }
                db::insert_audit(
                    &tx,
                    &AuditEntry {
                        actor_id: None,
                        action: "challenge.complete",
                        target: Some(&id_hash),
                        outcome: "success",
                        policy_version: None,
                        details: Some(&json!({
                            "scope": challenge.scope,
                            "moves_used": challenge.moves_used,
                            "invalid_attempts": challenge.invalid_attempts,
                            "clearance_expires_at": clearance_expires_at
                        })),
                    },
                )?;
                tx.commit()?;
                Ok(MoveResult {
                    outcome,
                    observation,
                    moves_left,
                    attempts_left,
                    clearance: Some((token, clearance_expires_at, clearance_ttl)),
                })
            } else {
                let updated = tx.execute(
                    "UPDATE challenge_sessions
                     SET state = ?1, moves_used = ?2, invalid_attempts = ?3, last_seq = ?4,
                         fallback_used = ?5
                     WHERE id_hash = ?6 AND consumed_at IS NULL",
                    params![
                        state_json,
                        challenge.moves_used as i64,
                        challenge.invalid_attempts as i64,
                        seq as i64,
                        fallback_used,
                        id_hash
                    ],
                )?;
                if updated != 1 {
                    return Err(BackendError::Conflict(
                        "challenge session already consumed".into(),
                    ));
                }
                if matches!(outcome, MoveOutcome::Blocked | MoveOutcome::GateLocked) {
                    bump_challenge_metric(&tx, ChallengeMetric::InvalidAttempts, 1)?;
                }
                if fallback_new {
                    bump_challenge_metric(&tx, ChallengeMetric::FallbackSessions, 1)?;
                }
                tx.commit()?;
                Ok(MoveResult {
                    outcome,
                    observation,
                    moves_left,
                    attempts_left,
                    clearance: None,
                })
            }
        })
        .await;

    match result {
        Ok(result) => {
            let clearance_expires_at = result
                .clearance
                .as_ref()
                .map(|(_, expires_at, _)| expires_at.clone());
            let body = json!({
                "outcome": result.outcome.as_str(),
                "observation": result.observation,
                "moves_left": result.moves_left,
                "attempts_left": result.attempts_left,
                "completed": result.outcome == MoveOutcome::Completed,
                "clearance_expires_at": clearance_expires_at,
            });
            let mut response = Json(body).into_response();
            if let Some((token, _expires_at, max_age)) = result.clearance {
                if let Ok(value) = HeaderValue::from_str(&cookie_header(
                    clearance_cookie_name(secure),
                    &token,
                    max_age,
                    secure,
                )) {
                    response.headers_mut().append(SET_COOKIE, value);
                }
            }
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

/// Admin-authenticated challenge metrics for the dashboard. Only aggregate
/// counts and configuration are returned; no tokens, hashes or cookies.
pub(crate) async fn challenge_metrics(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    if let Err(err) = auth.require_admin() {
        return ApiError::from_backend(err).with_rid(rid).into_response();
    }
    let now = now_utc();
    let now_ts = format_ts(now);
    let completed_cutoff = format_ts(now - time::Duration::hours(24));
    let window_days = 7;
    let window_start = format_ts(now - time::Duration::days(window_days));
    let db = Arc::clone(&state.db);
    let config = Arc::clone(&state.config);
    let result = db
        .run(move |conn| {
            let count = |sql: &str, value: &str| -> Result<i64, BackendError> {
                Ok(conn.query_row(sql, [value], |row| row.get(0))?)
            };
            let active = count(
                "SELECT COUNT(*) FROM challenge_sessions
                 WHERE consumed_at IS NULL AND expires_at > ?1",
                &now_ts,
            )?;
            let expired_pending = count(
                "SELECT COUNT(*) FROM challenge_sessions
                 WHERE consumed_at IS NULL AND expires_at <= ?1",
                &now_ts,
            )?;
            let completed_24h = count(
                "SELECT COUNT(*) FROM challenge_sessions
                 WHERE clearance_issued_at IS NOT NULL AND clearance_issued_at >= ?1",
                &completed_cutoff,
            )?;
            let total: i64 =
                conn.query_row("SELECT COUNT(*) FROM challenge_sessions", [], |row| {
                    row.get(0)
                })?;
            let window_start_day = window_start.get(..10).unwrap_or(&window_start).to_owned();
            let window_end_day = now_ts.get(..10).unwrap_or(&now_ts).to_owned();
            let metrics_since = db::get_state(conn, "challenge_metrics_since")?;
            let (issued, completed, expired_abandoned, superseded, invalid_attempts, fallback_sessions):
                (i64, i64, i64, i64, i64, i64) = conn.query_row(
                "SELECT COALESCE(SUM(issued), 0), COALESCE(SUM(completed), 0),
                        COALESCE(SUM(expired_abandoned), 0), COALESCE(SUM(superseded), 0),
                        COALESCE(SUM(invalid_attempts), 0), COALESCE(SUM(fallback_sessions), 0)
                 FROM challenge_daily_metrics
                 WHERE day >= ?1 AND day <= ?2",
                 params![&window_start_day, &window_end_day],
                 |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )?;
            let daily = {
                let mut stmt = conn.prepare(
                    "SELECT day, issued, completed, expired_abandoned, superseded,
                            invalid_attempts, fallback_sessions
                     FROM challenge_daily_metrics
                     WHERE day >= ?1 AND day <= ?2
                     ORDER BY day ASC",
                )?;
                let rows = stmt.query_map(params![&window_start_day, &window_end_day], |row| {
                    Ok(json!({
                        "date": row.get::<_, String>(0)?,
                        "issued": row.get::<_, i64>(1)?,
                        "completed": row.get::<_, i64>(2)?,
                        "expired_abandoned": row.get::<_, i64>(3)?,
                        "superseded": row.get::<_, i64>(4)?,
                        "invalid_attempts": row.get::<_, i64>(5)?,
                        "fallback_sessions": row.get::<_, i64>(6)?,
                    }))
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let coverage = match metrics_since.as_deref() {
                None => "unknown",
                Some(since) if since <= window_start.as_str() => "complete",
                Some(_) => "partial",
            };
            let completion_rate = (issued > 0).then(|| completed as f64 / issued as f64);
            Ok(json!({
                "active_sessions": active,
                "expired_pending_purge": expired_pending,
                "completed_24h": completed_24h,
                "total_sessions": total,
                "server_authority": true,
                "challenge_ttl_secs": config.challenge_ttl_secs,
                "clearance_ttl_secs": config.clearance_ttl_secs,
                "max_moves": config.challenge_max_moves,
                "max_invalid_attempts": config.challenge_max_invalid_attempts,
                "issue_limit_per_session": config.challenge_issue_per_session,
                "issue_limit_per_ip": config.challenge_issue_per_ip,
                "issue_window_secs": config.challenge_issue_window_secs,
                "cleanup_interval_secs": config.challenge_cleanup_interval_secs,
                "clearance_key_id": clearance_key_id(),
                "clearance_ttl_default_secs": CLEARANCE_TTL_SECS,
                "challenge_exemptions": &config.challenge_exemptions,
                "outcomes": {
                    "window_days": window_days,
                    "window_start": window_start,
                    "window_end": now_ts,
                    "metrics_since": metrics_since,
                    "coverage": coverage,
                    "issued": issued,
                    "completed": completed,
                    "expired_abandoned": expired_abandoned,
                    "superseded": superseded,
                    "invalid_attempts": invalid_attempts,
                    "fallback_sessions": fallback_sessions,
                    "completion_rate": completion_rate,
                    "daily": daily,
                    "note": "Aggregate counts survive session purge. Fallback usage is client-reported; these metrics do not prove human or automated behavior."
                },
            }))
        })
        .await;
    match result {
        Ok(body) => {
            let mut response = Json(body).into_response();
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

pub(crate) fn purge_expired_conn(conn: &mut Connection) -> Result<usize, BackendError> {
    let now_ts = format_ts(now_utc());
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let expired = {
        let mut stmt = tx.prepare(
            "SELECT substr(expires_at, 1, 10), COUNT(*)
             FROM challenge_sessions
             WHERE consumed_at IS NULL AND expires_at <= ?1
             GROUP BY substr(expires_at, 1, 10)",
        )?;
        let rows = stmt.query_map([&now_ts], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (day, count) in expired {
        bump_challenge_metric_on(&tx, &day, ChallengeMetric::ExpiredAbandoned, count)?;
    }
    let deleted = tx.execute(
        "DELETE FROM challenge_sessions WHERE expires_at <= ?1",
        [&now_ts],
    )?;
    tx.commit()?;
    Ok(deleted)
}

pub(crate) async fn purge_expired(db: &Arc<Db>) -> Result<usize, BackendError> {
    db.run(move |conn| purge_expired_conn(conn)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_helpers_encode_hardened_flags() {
        let header = cookie_header("__Host-lieshees_clearance", "abc", 90, true);
        assert!(header.starts_with("__Host-lieshees_clearance=abc;"));
        assert!(header.contains("Path=/"));
        assert!(header.contains("HttpOnly"));
        assert!(header.contains("SameSite=Lax"));
        assert!(header.contains("Secure"));
        let local = cookie_header("lieshees_challenge", "abc", 300, false);
        assert!(!local.contains("Secure"));
    }

    #[test]
    fn client_ip_only_trusts_forwarded_header_from_loopback() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-lieshees-client-ip",
            HeaderValue::from_static("203.0.113.7"),
        );
        let peer: SocketAddr = "127.0.0.1:9000".parse().unwrap();
        assert_eq!(
            client_ip(&headers, peer),
            "203.0.113.7".parse::<IpAddr>().unwrap()
        );
        let remote: SocketAddr = "198.51.100.2:9000".parse().unwrap();
        assert_eq!(
            client_ip(&headers, remote),
            "198.51.100.2".parse::<IpAddr>().unwrap()
        );
    }
}
