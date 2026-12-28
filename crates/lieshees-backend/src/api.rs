use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{
    ConnectInfo, Extension, FromRequest, FromRequestParts, Path, Query, Request, State,
};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, COOKIE, SET_COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{self, AdminUser};
use crate::config::BackendConfig;
use crate::crypto::{
    constant_time_eq, decrypt_secret, hash_password, random_token, sha256_hex, verify_password,
    verify_totp_code,
};
use crate::db::{self, AuditEntry, Db};
use crate::dns::TxtResolver;
use crate::error::{ApiError, BackendError};
use crate::rate_limit::LoginRateLimiter;
use crate::snapshot::{self, SnapshotState, WrittenSnapshot};
use crate::timeutil::{after_secs, format_ts, now_rfc3339, now_utc, parse_ts};
use crate::views::{
    get_decoy, get_rate_limits, get_security, get_settings, get_storage, get_traffic,
};

const MAX_BODY_BYTES: usize = 1 << 20;
const MAX_LIST_LIMIT: usize = 200;
const DEFAULT_LIST_LIMIT: usize = 50;
const SECURE_COOKIE_NAME: &str = "__Host-lieshees_admin";
const INSECURE_COOKIE_NAME: &str = "lieshees_admin";
const VERIFICATION_TTL_SECS: u64 = 24 * 60 * 60;

pub(crate) struct AppState {
    pub config: Arc<BackendConfig>,
    pub db: Arc<Db>,
    pub master_key: Arc<crate::crypto::MasterKey>,
    pub resolver: Arc<dyn TxtResolver>,
    pub limiter: Arc<LoginRateLimiter>,
    pub challenge_limits: Arc<crate::challenge::ChallengeLimiters>,
    pub snapshot_state: Arc<SnapshotState>,
    pub telemetry_token_hash: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct RequestId(pub String);

fn valid_request_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

async fn request_id_middleware(mut req: Request, next: Next) -> Response {
    let rid = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| valid_request_id(s))
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    req.extensions_mut().insert(RequestId(rid.clone()));
    let mut response = next.run(req).await;
    if let Ok(value) = HeaderValue::from_str(&rid) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-request-id"), value);
    }
    if !response.headers().contains_key(CACHE_CONTROL) {
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    response
}

pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, _state: &S) -> Result<Self, Self::Rejection> {
        let rid = req.extensions().get::<RequestId>().map(|r| r.0.clone());
        let (_, body) = req.into_parts();
        let bytes = axum::body::to_bytes(body, MAX_BODY_BYTES)
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "invalid_request",
                    "request body too large or unreadable (limit 1 MiB)",
                )
                .with_rid_opt(rid.clone())
            })?;
        if bytes.is_empty() {
            return Err(ApiError::invalid_request("request body is required").with_rid_opt(rid));
        }
        let value: T = serde_json::from_slice(&bytes).map_err(|e| {
            let error = match e.classify() {
                serde_json::error::Category::Data => {
                    ApiError::validation_failed(format!("invalid request body: {e}"))
                }
                _ => ApiError::invalid_request("malformed JSON body"),
            };
            error.with_rid_opt(rid.clone())
        })?;
        Ok(ApiJson(value))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthMethod {
    Session,
    Bearer,
}

pub(crate) struct AuthUser {
    pub user: AdminUser,
    method: AuthMethod,
    session_id: Option<String>,
    pub token_id: Option<String>,
    pub expires_at: Option<String>,
}

impl AuthUser {
    pub fn auth_method(&self) -> &'static str {
        match self.method {
            AuthMethod::Session => "session",
            AuthMethod::Bearer => "token",
        }
    }

    pub fn require_admin(&self) -> Result<(), BackendError> {
        if self.user.role == "admin" {
            Ok(())
        } else {
            Err(BackendError::Forbidden)
        }
    }

    fn audit_details(&self, extra: Value) -> Value {
        let via = match self.method {
            AuthMethod::Session => "session",
            AuthMethod::Bearer => "token",
        };
        let mut map = serde_json::Map::new();
        map.insert("via".into(), Value::String(via.into()));
        if let Some(token_id) = &self.token_id {
            map.insert("token_id".into(), Value::String(token_id.clone()));
        }
        if let Value::Object(extra_map) = extra {
            for (k, v) in extra_map {
                map.insert(k, v);
            }
        }
        Value::Object(map)
    }
}

fn cookie_name(secure_cookies: bool) -> &'static str {
    if secure_cookies {
        SECURE_COOKIE_NAME
    } else {
        INSECURE_COOKIE_NAME
    }
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for header in headers.get_all(COOKIE) {
        if let Ok(raw) = header.to_str() {
            for part in raw.split(';') {
                if let Some((key, value)) = part.trim().split_once('=') {
                    if key.trim() == name {
                        return Some(value.trim().to_owned());
                    }
                }
            }
        }
    }
    None
}

fn build_session_cookie(config: &BackendConfig, token: &str, clear: bool) -> String {
    let name = cookie_name(config.secure_cookies);
    let secure = if config.secure_cookies {
        "; Secure"
    } else {
        ""
    };
    if clear {
        format!("{name}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{secure}")
    } else {
        format!(
            "{name}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}{secure}",
            config.session_ttl_secs
        )
    }
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let rid = parts.extensions.get::<RequestId>().map(|r| r.0.clone());
        let unauthorized = || ApiError::unauthorized().with_rid_opt(rid.clone());
        let now = now_rfc3339();

        if let Some(header) = parts.headers.get(AUTHORIZATION) {
            let raw = header
                .to_str()
                .map_err(|_| unauthorized())?
                .split_once(' ')
                .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
                .map(|(_, value)| value.trim())
                .filter(|t| !t.is_empty())
                .ok_or_else(unauthorized)?;
            let token_hash = sha256_hex(raw.as_bytes());
            let now_owned = now;
            let lookup = state
                .db
                .run(move |conn| Ok(auth::load_token(conn, &token_hash, &now_owned)?))
                .await
                .map_err(|e| ApiError::from_backend(e).with_rid_opt(rid.clone()))?;
            let lookup = lookup.ok_or_else(unauthorized)?;
            return Ok(AuthUser {
                user: lookup.user.admin_user(),
                method: AuthMethod::Bearer,
                session_id: None,
                token_id: Some(lookup.token_id),
                expires_at: lookup.expires_at,
            });
        }

        let name = cookie_name(state.config.secure_cookies);
        let raw = cookie_value(&parts.headers, name).ok_or_else(unauthorized)?;
        let token_hash = sha256_hex(raw.as_bytes());
        let now_owned = now;
        let lookup = state
            .db
            .run(move |conn| Ok(auth::load_session(conn, &token_hash, &now_owned)?))
            .await
            .map_err(|e| ApiError::from_backend(e).with_rid_opt(rid.clone()))?;
        let lookup = lookup.ok_or_else(unauthorized)?;

        if !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
            let csrf = parts
                .headers
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .ok_or_else(|| ApiError::forbidden().with_rid_opt(rid.clone()))?;
            let csrf_hash = sha256_hex(csrf.as_bytes());
            if !constant_time_eq(csrf_hash.as_bytes(), lookup.csrf_hash.as_bytes()) {
                return Err(ApiError::forbidden().with_rid_opt(rid.clone()));
            }
        }

        Ok(AuthUser {
            user: lookup.user.admin_user(),
            method: AuthMethod::Session,
            session_id: Some(lookup.session_id),
            token_id: None,
            expires_at: Some(lookup.expires_at),
        })
    }
}

pub(crate) fn build_router(state: Arc<AppState>) -> Router {
    let health = Router::new()
        .route("/live", get(health_live))
        .route("/ready", get(health_ready))
        .fallback(not_found_fallback)
        .method_not_allowed_fallback(method_not_allowed_fallback);
    let api = Router::new()
        .route("/auth/login", post(auth_login))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/session", get(auth_session))
        .route("/domains", get(list_domains).post(create_domain))
        .route("/domains/{id}", get(get_domain).patch(patch_domain))
        .route("/domains/{id}/verify", post(verify_domain))
        .route(
            "/domains/{id}/verification",
            post(reissue_domain_verification),
        )
        .route("/policies", get(list_policies).post(create_policy))
        .route("/policies/{id}", get(get_policy))
        .route("/policies/{id}/publish", post(publish_policy))
        .route("/policies/{id}/rollback", post(rollback_policy))
        .route("/challenge/sessions", post(crate::challenge::issue_session))
        .route(
            "/challenge/sessions/{id}",
            get(crate::challenge::get_session),
        )
        .route(
            "/challenge/sessions/{id}/moves",
            post(crate::challenge::move_session),
        )
        .route(
            "/challenge/metrics",
            get(crate::challenge::challenge_metrics),
        )
        .route("/events", get(list_events))
        .route("/incidents", get(list_incidents))
        .route("/metrics", get(get_metrics))
        .route("/summary", get(get_metrics))
        .route("/audit", get(list_audit))
        .route("/traffic", get(get_traffic))
        .route("/rate-limits", get(get_rate_limits))
        .route("/decoy", get(get_decoy))
        .route("/storage", get(get_storage))
        .route("/security", get(get_security))
        .route("/settings", get(get_settings))
        .fallback(not_found_fallback)
        .method_not_allowed_fallback(method_not_allowed_fallback);
    let mut router = Router::new().nest("/health", health).nest("/api/v1", api);
    if state.telemetry_token_hash.is_some() {
        router = router.route("/internal/telemetry/events", post(crate::telemetry::ingest));
    }
    router = match &state.config.static_dir {
        Some(dir) => router.fallback_service(
            tower_http::services::ServeDir::new(dir).append_index_html_on_directories(true),
        ),
        None => router.fallback(not_found_fallback),
    };
    router
        .method_not_allowed_fallback(method_not_allowed_fallback)
        .layer(middleware::from_fn(request_id_middleware))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

async fn health_live() -> impl IntoResponse {
    Json(json!({"status": "ok"}))
}

async fn health_ready(State(state): State<Arc<AppState>>) -> Response {
    let db_ok = state
        .db
        .run(|conn| {
            conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))?;
            Ok(())
        })
        .await
        .is_ok();
    let snapshot_ok = state.snapshot_state.is_healthy();
    let ready = db_ok && snapshot_ok;
    let snapshot_error = state.snapshot_state.last_error();
    let body = json!({
        "status": if ready { "ready" } else { "not_ready" },
        "checks": {
            "db": db_ok,
            "master_key": true,
            "snapshot_writer": snapshot_ok,
        },
        "last_snapshot_at": state.snapshot_state.last_success_at(),
        "snapshot_error": snapshot_error,
    });
    if ready {
        (StatusCode::OK, Json(body)).into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response()
    }
}

async fn not_found_fallback(Extension(RequestId(rid)): Extension<RequestId>) -> ApiError {
    ApiError::not_found("route not found").with_rid(rid)
}

async fn method_not_allowed_fallback(Extension(RequestId(rid)): Extension<RequestId>) -> ApiError {
    ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "invalid_request",
        "method not allowed",
    )
    .with_rid(rid)
}

// ---------------------------------------------------------------------------
// Auth endpoints
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    username: String,
    password: String,
    #[serde(default)]
    totp_code: Option<String>,
    #[serde(default)]
    recovery_code: Option<String>,
}

struct LoginData {
    session_token: String,
    csrf_token: String,
    user: AdminUser,
    expires_at: String,
}

async fn audit_login_failure(
    state: &AppState,
    actor_id: Option<String>,
    username: &str,
    ip: &str,
    reason: &str,
) {
    let target = username.to_owned();
    let ip = ip.to_owned();
    let reason = reason.to_owned();
    let _ = state
        .db
        .run(move |conn| {
            db::insert_audit(
                conn,
                &AuditEntry {
                    actor_id: actor_id.as_deref(),
                    action: "auth.login",
                    target: Some(&target),
                    outcome: "failure",
                    policy_version: None,
                    details: Some(&json!({"ip": ip, "reason": reason})),
                },
            )?;
            Ok(())
        })
        .await;
}

async fn login_inner(
    state: Arc<AppState>,
    peer: SocketAddr,
    req: LoginRequest,
) -> Result<LoginData, BackendError> {
    if req.username.is_empty() || req.username.len() > 128 {
        return Err(BackendError::Validation("username is required".into()));
    }
    if req.password.is_empty() || req.password.len() > 1024 {
        return Err(BackendError::Validation("password is required".into()));
    }
    let totp_code = req
        .totp_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let recovery_code = req
        .recovery_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    match (&totp_code, &recovery_code) {
        (Some(_), Some(_)) | (None, None) => {
            return Err(BackendError::Validation(
                "provide exactly one of totp_code or recovery_code".into(),
            ));
        }
        _ => {}
    }

    let ip = peer.ip().to_string();
    let rate_key = format!("{}\u{1f}{ip}", req.username);
    if let Err(retry_after) = state.limiter.check(&rate_key) {
        audit_login_failure(&state, None, &req.username, &ip, "rate_limited").await;
        return Err(BackendError::RateLimited { retry_after });
    }

    let username = req.username.clone();
    let user = state
        .db
        .run(move |conn| Ok(auth::load_user_by_username(conn, &username)?))
        .await?;
    let Some(user) = user else {
        state.limiter.record_failure(&rate_key);
        audit_login_failure(&state, None, &req.username, &ip, "credentials").await;
        return Err(BackendError::Unauthorized);
    };

    let memory = state.config.argon2_memory_kib;
    let iterations = state.config.argon2_iterations;
    let parallelism = state.config.argon2_parallelism;
    let password = req.password.clone();
    let phc = user.password_hash.clone();
    let check = auth::password_task(move || {
        verify_password(&password, &phc, memory, iterations, parallelism)
    })
    .await?;
    if !check.valid {
        state.limiter.record_failure(&rate_key);
        audit_login_failure(
            &state,
            Some(user.id.clone()),
            &req.username,
            &ip,
            "credentials",
        )
        .await;
        return Err(BackendError::Unauthorized);
    }
    let new_password_hash = if check.needs_rehash {
        let password = req.password.clone();
        Some(
            auth::password_task(move || hash_password(&password, memory, iterations, parallelism))
                .await?,
        )
    } else {
        None
    };

    let now = now_utc();
    let now_s = format_ts(now);
    let expires_at = format_ts(after_secs(now, state.config.session_ttl_secs));
    let session_token = random_token(32)?;
    let csrf_token = random_token(32)?;
    let session_token_hash = sha256_hex(session_token.as_bytes());
    let csrf_hash = sha256_hex(csrf_token.as_bytes());
    let session_id = uuid::Uuid::new_v4().to_string();

    if let Some(code) = totp_code {
        let user_id = user.id.clone();
        let secret_row = state
            .db
            .run(move |conn| Ok(auth::load_totp_secret(conn, &user_id)?))
            .await?;
        let matched_step = match secret_row {
            Some(secret) => {
                let aad = auth::totp_aad(&user.id);
                let plaintext = decrypt_secret(
                    &state.master_key,
                    &secret.key_id,
                    secret.format_version,
                    &aad,
                    &secret.nonce,
                    &secret.ciphertext,
                )?;
                verify_totp_code(&plaintext, &code, now.unix_timestamp().max(0) as u64)
            }
            None => None,
        };
        let Some(step) = matched_step else {
            state.limiter.record_failure(&rate_key);
            audit_login_failure(&state, Some(user.id.clone()), &req.username, &ip, "totp").await;
            return Err(BackendError::Unauthorized);
        };

        let user_id = user.id.clone();
        let ip_tx = ip.clone();
        let now_tx = now_s.clone();
        let expires_tx = expires_at.clone();
        let result = state
            .db
            .run(move |conn| {
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let updated = tx.execute(
                    "UPDATE users
                     SET last_totp_step = ?1,
                         password_hash = COALESCE(?2, password_hash)
                     WHERE id = ?3 AND (last_totp_step IS NULL OR last_totp_step < ?1)",
                    params![step as i64, new_password_hash, user_id],
                )?;
                if updated == 0 {
                    return Err(BackendError::Unauthorized);
                }
                tx.execute("DELETE FROM sessions WHERE expires_at <= ?1", [&now_tx])?;
                tx.execute(
                    "INSERT INTO sessions (id, user_id, token_hash, csrf_hash, ip, created_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        session_id,
                        user_id,
                        session_token_hash,
                        csrf_hash,
                        ip_tx,
                        now_tx,
                        expires_tx
                    ],
                )?;
                db::insert_audit(
                    &tx,
                    &AuditEntry {
                        actor_id: Some(&user_id),
                        action: "auth.login",
                        target: Some(&user_id),
                        outcome: "success",
                        policy_version: None,
                        details: Some(&json!({"ip": ip_tx, "method": "totp", "via": "session"})),
                    },
                )?;
                tx.commit()?;
                Ok(())
            })
            .await;
        match result {
            Ok(()) => {}
            Err(BackendError::Unauthorized) => {
                state.limiter.record_failure(&rate_key);
                audit_login_failure(
                    &state,
                    Some(user.id.clone()),
                    &req.username,
                    &ip,
                    "totp_replay",
                )
                .await;
                return Err(BackendError::Unauthorized);
            }
            Err(err) => {
                state.limiter.record_failure(&rate_key);
                return Err(err);
            }
        }
    } else if let Some(recovery) = recovery_code {
        let code_hash = sha256_hex(recovery.as_bytes());
        let user_id = user.id.clone();
        let ip_tx = ip.clone();
        let now_tx = now_s.clone();
        let expires_tx = expires_at.clone();
        let result = state
            .db
            .run(move |conn| {
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let consumed = tx.execute(
                    "UPDATE recovery_codes SET used_at = ?1
                     WHERE user_id = ?2 AND code_hash = ?3 AND used_at IS NULL",
                    params![now_tx, user_id, code_hash],
                )?;
                if consumed == 0 {
                    return Err(BackendError::Unauthorized);
                }
                if let Some(phc) = &new_password_hash {
                    tx.execute(
                        "UPDATE users SET password_hash = ?1 WHERE id = ?2",
                        params![phc, user_id],
                    )?;
                }
                tx.execute("DELETE FROM sessions WHERE expires_at <= ?1", [&now_tx])?;
                tx.execute(
                    "INSERT INTO sessions (id, user_id, token_hash, csrf_hash, ip, created_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        session_id,
                        user_id,
                        session_token_hash,
                        csrf_hash,
                        ip_tx,
                        now_tx,
                        expires_tx
                    ],
                )?;
                db::insert_audit(
                    &tx,
                    &AuditEntry {
                        actor_id: Some(&user_id),
                        action: "auth.login",
                        target: Some(&user_id),
                        outcome: "success",
                        policy_version: None,
                        details: Some(
                            &json!({"ip": ip_tx, "method": "recovery", "via": "session"}),
                        ),
                    },
                )?;
                tx.commit()?;
                Ok(())
            })
            .await;
        match result {
            Ok(()) => {}
            Err(BackendError::Unauthorized) => {
                state.limiter.record_failure(&rate_key);
                audit_login_failure(
                    &state,
                    Some(user.id.clone()),
                    &req.username,
                    &ip,
                    "recovery",
                )
                .await;
                return Err(BackendError::Unauthorized);
            }
            Err(err) => {
                state.limiter.record_failure(&rate_key);
                return Err(err);
            }
        }
    } else {
        return Err(BackendError::Validation(
            "provide exactly one of totp_code or recovery_code".into(),
        ));
    }

    state.limiter.clear(&rate_key);
    Ok(LoginData {
        session_token,
        csrf_token,
        user: user.admin_user(),
        expires_at,
    })
}

async fn auth_login(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ApiJson(req): ApiJson<LoginRequest>,
) -> Response {
    match login_inner(state.clone(), peer, req).await {
        Ok(data) => {
            let cookie = build_session_cookie(&state.config, &data.session_token, false);
            let mut response = (
                StatusCode::OK,
                Json(json!({
                    "user": data.user,
                    "csrf_token": data.csrf_token,
                    "expires_at": data.expires_at,
                })),
            )
                .into_response();
            if let Ok(value) = HeaderValue::from_str(&cookie) {
                response.headers_mut().insert(SET_COOKIE, value);
            }
            response
        }
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn auth_logout(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    match logout_inner(state.clone(), auth).await {
        Ok(()) => {
            let cookie = build_session_cookie(&state.config, "", true);
            let mut response = Json(json!({"status": "logged_out"})).into_response();
            if let Ok(value) = HeaderValue::from_str(&cookie) {
                response.headers_mut().insert(SET_COOKIE, value);
            }
            response
        }
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn logout_inner(state: Arc<AppState>, auth: AuthUser) -> Result<(), BackendError> {
    let Some(session_id) = auth.session_id.clone() else {
        return Err(BackendError::Validation(
            "logout requires a browser session".into(),
        ));
    };
    let user_id = auth.user.id.clone();
    state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let deleted = tx.execute("DELETE FROM sessions WHERE id = ?1", [&session_id])?;
            if deleted == 0 {
                return Err(BackendError::Unauthorized);
            }
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&user_id),
                    action: "auth.logout",
                    target: Some(&user_id),
                    outcome: "success",
                    policy_version: None,
                    details: Some(&json!({"via": "session"})),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await
}

async fn auth_session(State(state): State<Arc<AppState>>, auth: AuthUser) -> Response {
    let _ = state;
    Json(json!({
        "user": auth.user,
        "auth": auth.auth_method(),
        "expires_at": auth.expires_at,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Shared query helpers
// ---------------------------------------------------------------------------

struct Pagination {
    limit: usize,
    cursor: Option<i64>,
}

fn parse_pagination(
    params: &HashMap<String, String>,
    extra_allowed: &[&str],
) -> Result<(Pagination, HashMap<String, String>), BackendError> {
    let mut extra = HashMap::new();
    for (key, value) in params {
        match key.as_str() {
            "limit" | "cursor" => {}
            other if extra_allowed.contains(&other) => {
                extra.insert(other.to_owned(), value.clone());
            }
            other => {
                return Err(BackendError::InvalidRequest(format!(
                    "unknown query parameter '{other}'"
                )));
            }
        }
    }
    let limit = match params.get("limit") {
        Some(raw) => {
            let parsed: usize = raw
                .parse()
                .map_err(|_| BackendError::InvalidRequest("limit must be an integer".into()))?;
            if parsed == 0 || parsed > MAX_LIST_LIMIT {
                return Err(BackendError::InvalidRequest(format!(
                    "limit must be between 1 and {MAX_LIST_LIMIT}"
                )));
            }
            parsed
        }
        None => DEFAULT_LIST_LIMIT,
    };
    let cursor = match params.get("cursor") {
        Some(raw) => Some(decode_cursor(raw)?),
        None => None,
    };
    Ok((Pagination { limit, cursor }, extra))
}

fn decode_cursor(raw: &str) -> Result<i64, BackendError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| BackendError::InvalidRequest("invalid cursor".into()))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| BackendError::InvalidRequest("invalid cursor".into()))?;
    text.parse::<i64>()
        .map_err(|_| BackendError::InvalidRequest("invalid cursor".into()))
}

fn encode_cursor(rowid: i64) -> String {
    URL_SAFE_NO_PAD.encode(rowid.to_string())
}

pub(crate) fn parse_json_or_raw(raw: Option<String>) -> Value {
    match raw {
        Some(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
        None => Value::Null,
    }
}

// ---------------------------------------------------------------------------
// Domains
// ---------------------------------------------------------------------------

struct DomainRow {
    id: String,
    hostname: String,
    status: String,
    verification_state: String,
    verification_token_hash: Option<String>,
    verification_expires_at: Option<String>,
    upstream: String,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct VerificationView {
    #[serde(rename = "type")]
    kind: &'static str,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    expires_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct DomainView {
    id: String,
    hostname: String,
    status: String,
    verification_state: String,
    upstream: String,
    created_at: String,
    updated_at: String,
    verification: Option<VerificationView>,
}

impl DomainRow {
    fn view(&self, verification_value: Option<String>) -> DomainView {
        let verification = if self.verification_token_hash.is_some() {
            Some(VerificationView {
                kind: "dns_txt",
                name: format!("_lieshees-verify.{}", self.hostname),
                value: verification_value,
                expires_at: self.verification_expires_at.clone(),
            })
        } else {
            None
        };
        DomainView {
            id: self.id.clone(),
            hostname: self.hostname.clone(),
            status: self.status.clone(),
            verification_state: self.verification_state.clone(),
            upstream: self.upstream.clone(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            verification,
        }
    }
}

fn domain_row_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DomainRow> {
    Ok(DomainRow {
        id: row.get(0)?,
        hostname: row.get(1)?,
        status: row.get(2)?,
        verification_state: row.get(3)?,
        verification_token_hash: row.get(4)?,
        verification_expires_at: row.get(5)?,
        upstream: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

fn fetch_domain_row(conn: &Connection, id: &str) -> rusqlite::Result<Option<DomainRow>> {
    conn.query_row(
        "SELECT d.id, d.hostname, d.status, d.verification_state,
                d.verification_token_hash, d.verification_expires_at,
                u.destination, d.created_at, d.updated_at
         FROM domains d
         JOIN upstreams u ON u.domain_id = d.id
         WHERE d.id = ?1",
        [id],
        domain_row_from_row,
    )
    .optional()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateDomainRequest {
    hostname: String,
    upstream: String,
}

fn validate_upstream_input(raw: &str) -> Result<String, BackendError> {
    lieshees_core::validate_upstream(raw).map_err(|e| BackendError::Validation(e.to_string()))
}

fn canonical_hostname_input(raw: &str) -> Result<String, BackendError> {
    lieshees_core::canonical_hostname(raw)
        .map_err(|e| BackendError::Validation(format!("invalid hostname: {e}")))
}

async fn create_domain_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    req: CreateDomainRequest,
) -> Result<DomainView, BackendError> {
    auth.require_admin()?;
    let hostname = canonical_hostname_input(&req.hostname)?;
    let upstream = validate_upstream_input(&req.upstream)?;
    let token = random_token(32)?;
    let token_hash = sha256_hex(token.as_bytes());
    let now = now_utc();
    let now_s = format_ts(now);
    let expires_at = format_ts(after_secs(now, VERIFICATION_TTL_SECS));
    let domain_id = uuid::Uuid::new_v4().to_string();
    let upstream_id = uuid::Uuid::new_v4().to_string();
    let actor = auth.user.id.clone();
    let details = auth.audit_details(json!({"hostname": hostname, "upstream": upstream}));
    let hostname_tx = hostname.clone();
    let upstream_tx = upstream.clone();
    let domain_id_tx = domain_id.clone();
    let token_hash_tx = token_hash.clone();
    let expires_at_tx = expires_at.clone();
    let now_s_tx = now_s.clone();

    state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM domains WHERE hostname = ?1",
                    [&hostname_tx],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_some() {
                return Err(BackendError::Conflict(
                    "a domain with this hostname already exists".into(),
                ));
            }
            tx.execute(
                "INSERT INTO domains (id, hostname, status, verification_state,
                                      verification_token_hash, verification_expires_at,
                                      created_at, updated_at)
                 VALUES (?1, ?2, 'pending', 'pending', ?3, ?4, ?5, ?5)",
                params![domain_id_tx, hostname_tx, token_hash_tx, expires_at_tx, now_s_tx],
            )?;
            tx.execute(
                "INSERT INTO upstreams (id, domain_id, destination, tls_policy, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'verify', ?4, ?4)",
                params![upstream_id, domain_id_tx, upstream_tx, now_s_tx],
            )?;
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor),
                    action: "domain.create",
                    target: Some(&domain_id_tx),
                    outcome: "success",
                    policy_version: None,
                    details: Some(&details),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;

    let domain = DomainRow {
        id: domain_id,
        hostname,
        status: "pending".into(),
        verification_state: "pending".into(),
        verification_token_hash: Some(token_hash),
        verification_expires_at: Some(expires_at),
        upstream,
        created_at: now_s.clone(),
        updated_at: now_s,
    };
    Ok(domain.view(Some(token)))
}

async fn create_domain(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    ApiJson(req): ApiJson<CreateDomainRequest>,
) -> Response {
    match create_domain_inner(state, auth, req).await {
        Ok(view) => (StatusCode::CREATED, Json(view)).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn list_domains(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let _ = auth;
    match list_domains_inner(state, params).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn list_domains_inner(
    state: Arc<AppState>,
    params: HashMap<String, String>,
) -> Result<Value, BackendError> {
    let (pagination, _) = parse_pagination(&params, &[])?;
    let fetch_limit = pagination.limit as i64 + 1;
    let cursor = pagination.cursor;
    let rows = state
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT d.id, d.hostname, d.status, d.verification_state,
                        d.verification_token_hash, d.verification_expires_at,
                        u.destination, d.created_at, d.updated_at, d.rowid
                 FROM domains d
                 JOIN upstreams u ON u.domain_id = d.id
                 WHERE (?1 IS NULL OR d.rowid < ?1)
                 ORDER BY d.rowid DESC
                 LIMIT ?2",
            )?;
            let mapped = stmt.query_map(params![cursor, fetch_limit], |row| {
                let rowid: i64 = row.get(9)?;
                Ok((rowid, domain_row_from_row(row)?))
            })?;
            let mut out = Vec::new();
            for item in mapped {
                out.push(item?);
            }
            Ok(out)
        })
        .await?;
    let has_more = rows.len() > pagination.limit;
    let mut items = Vec::with_capacity(rows.len().min(pagination.limit));
    let mut last_rowid = None;
    for (rowid, row) in rows.into_iter().take(pagination.limit) {
        last_rowid = Some(rowid);
        items.push(row.view(None));
    }
    let next_cursor = if has_more {
        last_rowid.map(encode_cursor)
    } else {
        None
    };
    Ok(json!({"items": items, "next_cursor": next_cursor}))
}

async fn get_domain(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Response {
    let _ = auth;
    match get_domain_inner(state, id).await {
        Ok(view) => Json(view).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn get_domain_inner(state: Arc<AppState>, id: String) -> Result<DomainView, BackendError> {
    let row = state
        .db
        .run(move |conn| Ok(fetch_domain_row(conn, &id)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("domain not found".into()))?;
    Ok(row.view(None))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchDomainRequest {
    upstream: String,
}

async fn patch_domain(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<PatchDomainRequest>,
) -> Response {
    match patch_domain_inner(state, auth, id, req).await {
        Ok(view) => Json(view).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn patch_domain_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    id: String,
    req: PatchDomainRequest,
) -> Result<DomainView, BackendError> {
    auth.require_admin()?;
    let upstream = validate_upstream_input(&req.upstream)?;
    let now = now_rfc3339();
    let actor = auth.user.id.clone();
    let details = auth.audit_details(json!({"upstream": upstream}));
    let id_tx = id.clone();
    let upstream_tx = upstream.clone();
    let now_tx = now.clone();

    let status = state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let existing: Option<String> = tx
                .query_row(
                    "SELECT status FROM domains WHERE id = ?1",
                    [&id_tx],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(status) = existing else {
                return Err(BackendError::NotFound("domain not found".into()));
            };
            tx.execute(
                "UPDATE upstreams SET destination = ?1, updated_at = ?2 WHERE domain_id = ?3",
                params![upstream_tx, now_tx, id_tx],
            )?;
            tx.execute(
                "UPDATE domains SET updated_at = ?1 WHERE id = ?2",
                params![now_tx, id_tx],
            )?;
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor),
                    action: "domain.update",
                    target: Some(&id_tx),
                    outcome: "success",
                    policy_version: None,
                    details: Some(&details),
                },
            )?;
            tx.commit()?;
            Ok(status)
        })
        .await?;

    if status == "active" {
        snapshot::write_current(
            &state.db,
            &state.config,
            &state.snapshot_state,
            &state.master_key,
        )
        .await
        .map_err(|e| BackendError::SnapshotWrite(e.to_string()))?;
    }

    let id_reload = id;
    let row = state
        .db
        .run(move |conn| Ok(fetch_domain_row(conn, &id_reload)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("domain not found".into()))?;
    Ok(row.view(None))
}

async fn verify_domain(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Response {
    match verify_domain_inner(state, auth, id).await {
        Ok(view) => Json(view).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn reissue_domain_verification(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Response {
    match reissue_domain_verification_inner(state, auth, id).await {
        Ok(view) => Json(view).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn reissue_domain_verification_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    id: String,
) -> Result<DomainView, BackendError> {
    auth.require_admin()?;
    let id_for_read = id.clone();
    let row = state
        .db
        .run(move |conn| Ok(fetch_domain_row(conn, &id_for_read)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("domain not found".into()))?;
    if row.verification_state == "verified" || row.status == "active" {
        return Err(BackendError::Conflict("domain is already verified".into()));
    }
    let token = random_token(32)?;
    let token_hash = sha256_hex(token.as_bytes());
    let now = now_utc();
    let now_s = format_ts(now);
    let expires_at = format_ts(after_secs(now, VERIFICATION_TTL_SECS));
    let actor = auth.user.id.clone();
    let details = auth.audit_details(json!({"hostname": row.hostname}));
    let id_tx = id.clone();
    let token_hash_tx = token_hash;
    let expires_at_tx = expires_at.clone();
    let now_s_tx = now_s.clone();
    state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let updated = tx.execute(
                "UPDATE domains
                 SET verification_state = 'pending',
                     status = 'pending',
                     verification_token_hash = ?1,
                     verification_expires_at = ?2,
                     updated_at = ?3
                 WHERE id = ?4 AND verification_state != 'verified' AND status != 'active'",
                params![token_hash_tx, expires_at_tx, now_s_tx, id_tx],
            )?;
            if updated == 0 {
                return Err(BackendError::Conflict(
                    "domain verification state changed".into(),
                ));
            }
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor),
                    action: "domain.verification.reissue",
                    target: Some(&id_tx),
                    outcome: "success",
                    policy_version: None,
                    details: Some(&details),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    let id_reload = id;
    let row = state
        .db
        .run(move |conn| Ok(fetch_domain_row(conn, &id_reload)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("domain not found".into()))?;
    Ok(row.view(Some(token)))
}

async fn verify_domain_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    id: String,
) -> Result<DomainView, BackendError> {
    auth.require_admin()?;
    let id_for_read = id.clone();
    let row = state
        .db
        .run(move |conn| Ok(fetch_domain_row(conn, &id_for_read)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("domain not found".into()))?;
    if row.verification_state == "verified" || row.status == "active" {
        return Err(BackendError::Conflict("domain is already verified".into()));
    }
    let Some(token_hash) = row.verification_token_hash.clone() else {
        return Err(BackendError::Validation(
            "domain verification failed".into(),
        ));
    };
    let Some(expires_at_raw) = row.verification_expires_at.clone() else {
        return Err(BackendError::Validation(
            "domain verification failed".into(),
        ));
    };
    let expires_at = parse_ts(&expires_at_raw)
        .map_err(|_| BackendError::Validation("domain verification failed".into()))?;
    if now_utc() > expires_at {
        return Err(BackendError::Validation(
            "domain verification failed".into(),
        ));
    }

    let txt_name = format!("_lieshees-verify.{}", row.hostname);
    let records = state
        .resolver
        .lookup_txt(&txt_name)
        .await
        .map_err(|_| BackendError::Validation("domain verification failed".into()))?;
    let matched = records.iter().any(|record| {
        let candidate = sha256_hex(record.trim().as_bytes());
        constant_time_eq(candidate.as_bytes(), token_hash.as_bytes())
    });
    if !matched {
        return Err(BackendError::Validation(
            "domain verification failed".into(),
        ));
    }

    let now = now_rfc3339();
    let actor = auth.user.id.clone();
    let details = auth.audit_details(json!({"hostname": row.hostname}));
    let id_tx = id.clone();
    let token_hash_tx = token_hash;
    let now_tx = now.clone();
    state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let updated = tx.execute(
                "UPDATE domains
                 SET verification_state = 'verified',
                     status = CASE WHEN status = 'active' THEN 'active' ELSE 'verified' END,
                     verification_token_hash = NULL,
                     verification_expires_at = NULL,
                     updated_at = ?1
                 WHERE id = ?2 AND verification_state != 'verified'
                   AND verification_token_hash = ?3",
                params![now_tx, id_tx, token_hash_tx],
            )?;
            if updated == 0 {
                return Err(BackendError::Conflict(
                    "domain verification state changed".into(),
                ));
            }
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor),
                    action: "domain.verify",
                    target: Some(&id_tx),
                    outcome: "success",
                    policy_version: None,
                    details: Some(&details),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;

    let id_reload = id;
    let row = state
        .db
        .run(move |conn| Ok(fetch_domain_row(conn, &id_reload)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("domain not found".into()))?;
    Ok(row.view(None))
}

// ---------------------------------------------------------------------------
// Policies
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct PolicyRow {
    id: String,
    domain_id: String,
    version: i64,
    document: Value,
    state: String,
    created_by: Option<String>,
    created_at: String,
    updated_at: String,
    published_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct PolicyView {
    id: String,
    domain_id: String,
    version: i64,
    state: String,
    document: Value,
    created_by: Option<String>,
    created_at: String,
    updated_at: String,
    published_at: Option<String>,
}

impl PolicyRow {
    fn view(&self) -> PolicyView {
        PolicyView {
            id: self.id.clone(),
            domain_id: self.domain_id.clone(),
            version: self.version,
            state: self.state.clone(),
            document: self.document.clone(),
            created_by: self.created_by.clone(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            published_at: self.published_at.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
struct PolicyActionResponse {
    #[serde(flatten)]
    policy: PolicyView,
    snapshot_version: u64,
    snapshot_expires_at: Option<String>,
}

fn policy_row_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PolicyRow> {
    let document_raw: String = row.get(3)?;
    let document = serde_json::from_str(&document_raw).unwrap_or(Value::Null);
    Ok(PolicyRow {
        id: row.get(0)?,
        domain_id: row.get(1)?,
        version: row.get(2)?,
        document,
        state: row.get(4)?,
        created_by: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        published_at: row.get(8)?,
    })
}

fn fetch_policy_row(conn: &Connection, id: &str) -> rusqlite::Result<Option<PolicyRow>> {
    conn.query_row(
        "SELECT id, domain_id, version, policy_document, state, created_by,
                created_at, updated_at, published_at
         FROM policy_versions WHERE id = ?1",
        [id],
        policy_row_from_row,
    )
    .optional()
}

fn validate_policy_document(document: &Value) -> Result<Value, BackendError> {
    crate::policy::validate_policy_document(document)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatePolicyRequest {
    domain_id: String,
    document: Value,
}

async fn create_policy(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    ApiJson(req): ApiJson<CreatePolicyRequest>,
) -> Response {
    match create_policy_inner(state, auth, req).await {
        Ok(view) => (StatusCode::CREATED, Json(view)).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn create_policy_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    req: CreatePolicyRequest,
) -> Result<PolicyView, BackendError> {
    auth.require_admin()?;
    let document = validate_policy_document(&req.document)?;
    let document_text = serde_json::to_string(&document)
        .map_err(|e| BackendError::Internal(format!("policy serialization failed: {e}")))?;
    let now = now_rfc3339();
    let policy_id = uuid::Uuid::new_v4().to_string();
    let actor = auth.user.id.clone();
    let domain_id = req.domain_id;
    let policy_id_tx = policy_id.clone();
    let domain_id_tx = domain_id.clone();
    let now_tx = now.clone();
    let actor_tx = actor.clone();

    let version = state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let domain: Option<(String, String)> = tx
                .query_row(
                    "SELECT status, verification_state FROM domains WHERE id = ?1",
                    [&domain_id_tx],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((status, verification_state)) = domain else {
                return Err(BackendError::NotFound("domain not found".into()));
            };
            if verification_state != "verified" && status != "active" {
                return Err(BackendError::Conflict(
                    "domain must be verified before policies can be created".into(),
                ));
            }
            let max_version: i64 = tx.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM policy_versions WHERE domain_id = ?1",
                [&domain_id_tx],
                |row| row.get(0),
            )?;
            let version = max_version + 1;
            tx.execute(
                "INSERT INTO policy_versions
                 (id, domain_id, version, policy_document, state, created_by, created_at, updated_at, published_at)
                 VALUES (?1, ?2, ?3, ?4, 'draft', ?5, ?6, ?6, NULL)",
                params![policy_id_tx, domain_id_tx, version, document_text, actor_tx, now_tx],
            )?;
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor_tx),
                    action: "policy.create",
                    target: Some(&policy_id_tx),
                    outcome: "success",
                    policy_version: Some(version),
                    details: Some(&json!({"domain_id": domain_id_tx, "version": version})),
                },
            )?;
            tx.commit()?;
            Ok(version)
        })
        .await?;

    Ok(PolicyView {
        id: policy_id,
        domain_id,
        version,
        state: "draft".into(),
        document,
        created_by: Some(actor),
        created_at: now.clone(),
        updated_at: now,
        published_at: None,
    })
}

async fn list_policies(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let _ = auth;
    match list_policies_inner(state, params).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn list_policies_inner(
    state: Arc<AppState>,
    params: HashMap<String, String>,
) -> Result<Value, BackendError> {
    let (pagination, extra) = parse_pagination(&params, &["domain_id", "state"])?;
    let domain_filter = extra.get("domain_id").cloned();
    let state_filter = extra.get("state").cloned();
    let fetch_limit = pagination.limit as i64 + 1;
    let cursor = pagination.cursor;
    let rows = state
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, domain_id, version, policy_document, state, created_by,
                        created_at, updated_at, published_at, rowid
                 FROM policy_versions
                 WHERE (?1 IS NULL OR domain_id = ?1)
                   AND (?2 IS NULL OR state = ?2)
                   AND (?3 IS NULL OR rowid < ?3)
                 ORDER BY rowid DESC
                 LIMIT ?4",
            )?;
            let mapped = stmt.query_map(
                params![domain_filter, state_filter, cursor, fetch_limit],
                |row| {
                    let rowid: i64 = row.get(9)?;
                    Ok((rowid, policy_row_from_row(row)?))
                },
            )?;
            let mut out = Vec::new();
            for item in mapped {
                out.push(item?);
            }
            Ok(out)
        })
        .await?;
    let has_more = rows.len() > pagination.limit;
    let mut items = Vec::new();
    let mut last_rowid = None;
    for (rowid, row) in rows.into_iter().take(pagination.limit) {
        last_rowid = Some(rowid);
        items.push(row.view());
    }
    let next_cursor = if has_more {
        last_rowid.map(encode_cursor)
    } else {
        None
    };
    Ok(json!({"items": items, "next_cursor": next_cursor}))
}

async fn get_policy(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Response {
    let _ = auth;
    match get_policy_inner(state, id).await {
        Ok(view) => Json(view).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn get_policy_inner(state: Arc<AppState>, id: String) -> Result<PolicyView, BackendError> {
    let row = state
        .db
        .run(move |conn| Ok(fetch_policy_row(conn, &id)?))
        .await?
        .ok_or_else(|| BackendError::NotFound("policy not found".into()))?;
    Ok(row.view())
}

async fn publish_policy(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Response {
    match publish_policy_inner(state, auth, id).await {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn publish_policy_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    id: String,
) -> Result<PolicyActionResponse, BackendError> {
    auth.require_admin()?;
    let now = now_rfc3339();
    let actor = auth.user.id.clone();
    let details = auth.audit_details(Value::Null);
    let id_tx = id.clone();
    let now_tx = now.clone();

    let (policy, snapshot_version) = state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let policy = fetch_policy_row(&tx, &id_tx)?
                .ok_or_else(|| BackendError::NotFound("policy not found".into()))?;
            if policy.state != "draft" {
                return Err(BackendError::Conflict(format!(
                    "policy is not a draft (current state: {})",
                    policy.state
                )));
            }
            let domain_state: Option<(String, String)> = tx
                .query_row(
                    "SELECT status, verification_state FROM domains WHERE id = ?1",
                    [&policy.domain_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((status, verification_state)) = domain_state else {
                return Err(BackendError::NotFound("domain not found".into()));
            };
            if verification_state != "verified" && status != "active" {
                return Err(BackendError::Conflict(
                    "domain must be verified before publishing".into(),
                ));
            }
            tx.execute(
                "UPDATE policy_versions SET state = 'superseded', updated_at = ?1
                 WHERE domain_id = ?2 AND state = 'published'",
                params![now_tx, policy.domain_id],
            )?;
            tx.execute(
                "UPDATE policy_versions
                 SET state = 'published', published_at = ?1, updated_at = ?1
                 WHERE id = ?2",
                params![now_tx, id_tx],
            )?;
            tx.execute(
                "UPDATE domains SET status = 'active', updated_at = ?1 WHERE id = ?2",
                params![now_tx, policy.domain_id],
            )?;
            let snapshot_version = db::increment_snapshot_version(&tx)?;
            let mut merged = serde_json::Map::new();
            merged.insert("domain_id".into(), Value::String(policy.domain_id.clone()));
            merged.insert("version".into(), json!(policy.version));
            merged.insert("snapshot_version".into(), json!(snapshot_version));
            let merged = match details {
                Value::Object(mut map) => {
                    for (k, v) in merged {
                        map.insert(k, v);
                    }
                    Value::Object(map)
                }
                _ => Value::Object(merged),
            };
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor),
                    action: "policy.publish",
                    target: Some(&policy.id),
                    outcome: "success",
                    policy_version: Some(policy.version),
                    details: Some(&merged),
                },
            )?;
            let mut updated = fetch_policy_row(&tx, &id_tx)?
                .ok_or_else(|| BackendError::NotFound("policy not found".into()))?;
            updated.updated_at = now_tx.clone();
            updated.published_at = Some(now_tx.clone());
            tx.commit()?;
            Ok((updated, snapshot_version))
        })
        .await?;

    let written = snapshot::write_current(
        &state.db,
        &state.config,
        &state.snapshot_state,
        &state.master_key,
    )
    .await
    .map_err(|e| BackendError::SnapshotWrite(e.to_string()))?;
    let (snapshot_expires_at, response_version) = match written {
        Some(WrittenSnapshot {
            version,
            expires_at,
            ..
        }) => (Some(expires_at), version),
        None => (None, snapshot_version),
    };
    Ok(PolicyActionResponse {
        policy: policy.view(),
        snapshot_version: response_version,
        snapshot_expires_at,
    })
}

async fn rollback_policy(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> Response {
    match rollback_policy_inner(state, auth, id).await {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn rollback_policy_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    id: String,
) -> Result<PolicyActionResponse, BackendError> {
    auth.require_admin()?;
    let now = now_rfc3339();
    let actor = auth.user.id.clone();
    let auth_details = auth.audit_details(Value::Null);
    let id_tx = id.clone();
    let now_tx = now.clone();

    let (policy, snapshot_version) = state
        .db
        .run(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let target = fetch_policy_row(&tx, &id_tx)?
                .ok_or_else(|| BackendError::NotFound("policy not found".into()))?;
            if target.state != "superseded" {
                return Err(BackendError::Conflict(
                    "only a superseded policy version can be rolled back to".into(),
                ));
            }
            let domain: Option<(String, String)> = tx
                .query_row(
                    "SELECT status, verification_state FROM domains WHERE id = ?1",
                    [&target.domain_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((_status, verification_state)) = domain else {
                return Err(BackendError::Conflict(
                    "policy domain is not available for rollback".into(),
                ));
            };
            if verification_state != "verified" {
                return Err(BackendError::Conflict(
                    "domain must be verified before rollback".into(),
                ));
            }
            let current_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM policy_versions
                     WHERE domain_id = ?1 AND state = 'published'",
                    [&target.domain_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(current_id) = current_id else {
                return Err(BackendError::Conflict(
                    "no currently published policy to replace".into(),
                ));
            };
            if current_id == target.id {
                return Err(BackendError::Conflict(
                    "target policy is already published".into(),
                ));
            }
            tx.execute(
                "UPDATE policy_versions SET state = 'superseded', updated_at = ?1 WHERE id = ?2",
                params![now_tx, current_id],
            )?;
            tx.execute(
                "UPDATE policy_versions SET state = 'published', updated_at = ?1 WHERE id = ?2",
                params![now_tx, target.id],
            )?;
            tx.execute(
                "UPDATE domains SET status = 'active', updated_at = ?1 WHERE id = ?2",
                params![now_tx, target.domain_id],
            )?;
            let snapshot_version = db::increment_snapshot_version(&tx)?;
            let mut merged = serde_json::Map::new();
            merged.insert("domain_id".into(), Value::String(target.domain_id.clone()));
            merged.insert("version".into(), json!(target.version));
            merged.insert("replaced_version_id".into(), Value::String(current_id));
            merged.insert("snapshot_version".into(), json!(snapshot_version));
            let merged = match auth_details {
                Value::Object(mut map) => {
                    for (k, v) in merged {
                        map.insert(k, v);
                    }
                    Value::Object(map)
                }
                _ => Value::Object(merged),
            };
            db::insert_audit(
                &tx,
                &AuditEntry {
                    actor_id: Some(&actor),
                    action: "policy.rollback",
                    target: Some(&target.id),
                    outcome: "success",
                    policy_version: Some(target.version),
                    details: Some(&merged),
                },
            )?;
            let mut updated = fetch_policy_row(&tx, &id_tx)?
                .ok_or_else(|| BackendError::NotFound("policy not found".into()))?;
            updated.updated_at = now_tx.clone();
            tx.commit()?;
            Ok((updated, snapshot_version))
        })
        .await?;

    let written = snapshot::write_current(
        &state.db,
        &state.config,
        &state.snapshot_state,
        &state.master_key,
    )
    .await
    .map_err(|e| BackendError::SnapshotWrite(e.to_string()))?;
    let (snapshot_expires_at, response_version) = match written {
        Some(WrittenSnapshot {
            version,
            expires_at,
            ..
        }) => (Some(expires_at), version),
        None => (None, snapshot_version),
    };
    Ok(PolicyActionResponse {
        policy: policy.view(),
        snapshot_version: response_version,
        snapshot_expires_at,
    })
}

// ---------------------------------------------------------------------------
// Events, incidents, metrics
// ---------------------------------------------------------------------------

async fn list_events(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let _ = auth;
    match list_events_inner(state, params).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn list_events_inner(
    state: Arc<AppState>,
    params: HashMap<String, String>,
) -> Result<Value, BackendError> {
    let (pagination, _) = parse_pagination(&params, &[])?;
    let fetch_limit = pagination.limit as i64 + 1;
    let cursor = pagination.cursor;
    let rows = state
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, domain_id, occurred_at, rule_ids, action, risk, metadata,
                        incident_id, rowid, hostname, method, route_label, status_class,
                        duration_ms, outcome, snapshot_version, risk_state
                 FROM events
                 WHERE (?1 IS NULL OR rowid < ?1)
                 ORDER BY rowid DESC
                 LIMIT ?2",
            )?;
            let mapped = stmt.query_map(params![cursor, fetch_limit], |row| {
                let rowid: i64 = row.get(8)?;
                let rule_ids: Option<String> = row.get(3)?;
                let metadata: Option<String> = row.get(6)?;
                let item = json!({
                    "id": row.get::<_, String>(0)?,
                    "domain_id": row.get::<_, Option<String>>(1)?,
                    "occurred_at": row.get::<_, String>(2)?,
                    "rule_ids": parse_json_or_raw(rule_ids),
                    "action": row.get::<_, Option<String>>(4)?,
                    "risk": row.get::<_, Option<f64>>(5)?,
                    "metadata": parse_json_or_raw(metadata),
                    "incident_id": row.get::<_, Option<String>>(7)?,
                    "hostname": row.get::<_, Option<String>>(9)?,
                    "method": row.get::<_, Option<String>>(10)?,
                    "route_label": row.get::<_, Option<String>>(11)?,
                    "status_class": row.get::<_, Option<i64>>(12)?,
                    "duration_ms": row.get::<_, Option<i64>>(13)?,
                    "outcome": row.get::<_, Option<String>>(14)?,
                    "snapshot_version": row.get::<_, Option<i64>>(15)?,
                    "risk_state": row.get::<_, Option<String>>(16)?,
                });
                Ok((rowid, item))
            })?;
            let mut out = Vec::new();
            for item in mapped {
                out.push(item?);
            }
            Ok(out)
        })
        .await?;
    let has_more = rows.len() > pagination.limit;
    let mut items = Vec::new();
    let mut last_rowid = None;
    for (rowid, item) in rows.into_iter().take(pagination.limit) {
        last_rowid = Some(rowid);
        items.push(item);
    }
    Ok(json!({
        "items": items,
        "next_cursor": if has_more { last_rowid.map(encode_cursor) } else { None },
    }))
}

async fn list_incidents(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let _ = auth;
    match list_incidents_inner(state, params).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn list_incidents_inner(
    state: Arc<AppState>,
    params: HashMap<String, String>,
) -> Result<Value, BackendError> {
    let (pagination, _) = parse_pagination(&params, &[])?;
    let fetch_limit = pagination.limit as i64 + 1;
    let cursor = pagination.cursor;
    let rows = state
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT id, domain_id, opened_at, status, summary, confidence, rowid
                 FROM incidents
                 WHERE (?1 IS NULL OR rowid < ?1)
                 ORDER BY rowid DESC
                 LIMIT ?2",
            )?;
            let mapped = stmt.query_map(params![cursor, fetch_limit], |row| {
                let rowid: i64 = row.get(6)?;
                let item = json!({
                    "id": row.get::<_, String>(0)?,
                    "domain_id": row.get::<_, Option<String>>(1)?,
                    "opened_at": row.get::<_, String>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "summary": row.get::<_, Option<String>>(4)?,
                    "confidence": row.get::<_, Option<f64>>(5)?,
                });
                Ok((rowid, item))
            })?;
            let mut out = Vec::new();
            for item in mapped {
                out.push(item?);
            }
            Ok(out)
        })
        .await?;
    let has_more = rows.len() > pagination.limit;
    let mut items = Vec::new();
    let mut last_rowid = None;
    for (rowid, item) in rows.into_iter().take(pagination.limit) {
        last_rowid = Some(rowid);
        items.push(item);
    }
    Ok(json!({
        "items": items,
        "next_cursor": if has_more { last_rowid.map(encode_cursor) } else { None },
    }))
}

async fn list_audit(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    match list_audit_inner(state, auth, params).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn list_audit_inner(
    state: Arc<AppState>,
    auth: AuthUser,
    params: HashMap<String, String>,
) -> Result<Value, BackendError> {
    auth.require_admin()?;
    let (pagination, extra) =
        parse_pagination(&params, &["action", "actor_id", "outcome", "target"])?;
    let action_filter = extra.get("action").cloned();
    let actor_filter = extra.get("actor_id").cloned();
    let outcome_filter = extra.get("outcome").cloned();
    let target_filter = extra.get("target").cloned();
    let fetch_limit = pagination.limit as i64 + 1;
    let cursor = pagination.cursor;
    let rows = state
        .db
        .run(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT a.id, a.actor_id, u.username, a.action, a.target, a.time,
                        a.outcome, a.policy_version, a.details, a.rowid
                 FROM audit_logs a
                 LEFT JOIN users u ON u.id = a.actor_id
                 WHERE (?1 IS NULL OR a.action = ?1)
                   AND (?2 IS NULL OR a.actor_id = ?2)
                   AND (?3 IS NULL OR a.outcome = ?3)
                   AND (?4 IS NULL OR a.target = ?4)
                   AND (?5 IS NULL OR a.rowid < ?5)
                 ORDER BY a.rowid DESC
                 LIMIT ?6",
            )?;
            let mapped = stmt.query_map(
                params![
                    action_filter,
                    actor_filter,
                    outcome_filter,
                    target_filter,
                    cursor,
                    fetch_limit
                ],
                |row| {
                    let rowid: i64 = row.get(9)?;
                    let id: Option<String> = row.get(0)?;
                    let item = json!({
                        "id": id.unwrap_or_else(|| rowid.to_string()),
                        "actor_id": row.get::<_, Option<String>>(1)?,
                        "actor_username": row.get::<_, Option<String>>(2)?,
                        "action": row.get::<_, String>(3)?,
                        "target": row.get::<_, Option<String>>(4)?,
                        "time": row.get::<_, String>(5)?,
                        "outcome": row.get::<_, String>(6)?,
                        "policy_version": row.get::<_, Option<i64>>(7)?,
                        "details": parse_json_or_raw(row.get::<_, Option<String>>(8)?),
                    });
                    Ok((rowid, item))
                },
            )?;
            let mut out = Vec::new();
            for item in mapped {
                out.push(item?);
            }
            Ok(out)
        })
        .await?;
    let has_more = rows.len() > pagination.limit;
    let mut items = Vec::new();
    let mut last_rowid = None;
    for (rowid, item) in rows.into_iter().take(pagination.limit) {
        last_rowid = Some(rowid);
        items.push(item);
    }
    Ok(json!({
        "items": items,
        "next_cursor": if has_more { last_rowid.map(encode_cursor) } else { None },
    }))
}

async fn get_metrics(
    Extension(RequestId(rid)): Extension<RequestId>,
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Response {
    let _ = auth;
    match metrics_inner(state).await {
        Ok(body) => Json(body).into_response(),
        Err(err) => ApiError::from_backend(err).with_rid(rid).into_response(),
    }
}

async fn metrics_inner(state: Arc<AppState>) -> Result<Value, BackendError> {
    let db = Arc::clone(&state.db);
    let counts = db
        .run(move |conn| {
            let count =
                |sql: &str| -> rusqlite::Result<i64> { conn.query_row(sql, [], |row| row.get(0)) };
            let domains_total = count("SELECT COUNT(*) FROM domains")?;
            let domains_active = count("SELECT COUNT(*) FROM domains WHERE status = 'active'")?;
            let domains_verified = count("SELECT COUNT(*) FROM domains WHERE status = 'verified'")?;
            let domains_pending = count("SELECT COUNT(*) FROM domains WHERE status = 'pending'")?;
            let policies_total = count("SELECT COUNT(*) FROM policy_versions")?;
            let policies_draft =
                count("SELECT COUNT(*) FROM policy_versions WHERE state = 'draft'")?;
            let policies_published =
                count("SELECT COUNT(*) FROM policy_versions WHERE state = 'published'")?;
            let policies_superseded =
                count("SELECT COUNT(*) FROM policy_versions WHERE state = 'superseded'")?;
            let audit_logs = count("SELECT COUNT(*) FROM audit_logs")?;
            let events = count("SELECT COUNT(*) FROM events")?;
            let incidents = count("SELECT COUNT(*) FROM incidents")?;
            let snapshot_version = db::snapshot_version(conn)?;
            let last_snapshot_at = db::get_state(conn, "last_snapshot_at")?;
            Ok(json!({
                "domains": {
                    "total": domains_total,
                    "active": domains_active,
                    "verified": domains_verified,
                    "pending": domains_pending,
                },
                "policies": {
                    "total": policies_total,
                    "draft": policies_draft,
                    "published": policies_published,
                    "superseded": policies_superseded,
                },
                "audit_logs": audit_logs,
                "events": events,
                "incidents": incidents,
                "domains_count": domains_total,
                "policies_count": policies_total,
                "audit_count": audit_logs,
                "snapshot_version": snapshot_version,
                "last_snapshot_at": last_snapshot_at,
                "snapshot_writer_ok": state.snapshot_state.is_healthy(),
            }))
        })
        .await?;
    Ok(counts)
}
