use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::json;
use time::format_description::well_known::Rfc3339;

use crate::api::AppState;
use crate::crypto::{constant_time_eq, sha256_hex};
use crate::error::{ApiError, BackendError};
use crate::timeutil::format_ts;

const MAX_BODY: usize = 64 * 1024;
const MAX_EVENTS: usize = 128;
const MAX_STORED_EVENTS: i64 = 100_000;

pub(crate) fn load_token_hash(path: &Path) -> Result<String, BackendError> {
    let file = std::fs::File::open(path)
        .map_err(|_| BackendError::Config("cannot read telemetry token file".into()))?;
    let mut bytes = Vec::new();
    file.take(1025)
        .read_to_end(&mut bytes)
        .map_err(|_| BackendError::Config("cannot read telemetry token file".into()))?;
    let token = std::str::from_utf8(&bytes)
        .ok()
        .map(str::trim)
        .filter(|s| (32..=256).contains(&s.len()) && s.bytes().all(|b| (0x21..=0x7e).contains(&b)))
        .ok_or_else(|| BackendError::Config("invalid telemetry token file".into()))?;
    if bytes.len() > 1024 {
        return Err(BackendError::Config("invalid telemetry token file".into()));
    }
    Ok(sha256_hex(token.as_bytes()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: String,
    occurred_at: String,
    hostname: String,
    method: String,
    route_label: String,
    status_class: Option<i64>,
    duration_ms: Option<i64>,
    outcome: String,
    snapshot_version: i64,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    risk: Option<f64>,
    #[serde(default)]
    risk_state: Option<String>,
    #[serde(default)]
    rule_ids: Option<Vec<String>>,
}

impl Event {
    fn validate(&mut self) -> bool {
        let Ok(id) = uuid::Uuid::parse_str(&self.id) else {
            return false;
        };
        self.id = id.to_string();
        if !self.occurred_at.ends_with('Z') {
            return false;
        }
        let Ok(timestamp) = time::OffsetDateTime::parse(&self.occurred_at, &Rfc3339) else {
            return false;
        };
        self.occurred_at = format_ts(timestamp);
        if lieshees_core::canonical_hostname(&self.hostname)
            .ok()
            .as_deref()
            != Some(self.hostname.as_str())
            || !matches!(
                self.method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "OTHER"
            )
            || !lieshees_core::scoring::is_valid_route_label(&self.route_label)
            || self.status_class.is_some_and(|v| !(1..=5).contains(&v))
            || self.duration_ms.is_some_and(|v| v < 0)
            || !matches!(
                self.outcome.as_str(),
                "upstream"
                    | "challenge"
                    | "rejected"
                    | "upstream_error"
                    | "decoy_page"
                    | "decoy_api"
                    | "decoy_not_found"
                    | "decoy_not_allowed"
                    | "decoy_limited"
            )
            || self.snapshot_version < 0
        {
            return false;
        }
        if let Some(action) = self.action.as_deref() {
            if !matches!(
                action,
                "observe" | "allow" | "challenge" | "throttle" | "temporary_block" | "decoy"
            ) {
                return false;
            }
        }
        if self
            .risk
            .is_some_and(|risk| !risk.is_finite() || !(0.0..=1.0).contains(&risk))
        {
            return false;
        }
        let risk_state_valid = match self.risk_state.as_deref() {
            None => self.risk.is_none() && self.rule_ids.as_ref().is_none_or(Vec::is_empty),
            Some("evaluated") => self.risk.is_some(),
            Some("not_evaluated" | "unknown") => {
                self.risk.is_none() && self.rule_ids.as_ref().is_none_or(Vec::is_empty)
            }
            Some(_) => false,
        };
        if !risk_state_valid {
            return false;
        }
        if let Some(rule_ids) = &self.rule_ids {
            if rule_ids.len() > lieshees_core::scoring::MAX_REASON_IDS {
                return false;
            }
            let mut seen = HashSet::new();
            if !rule_ids.iter().all(|id| {
                lieshees_core::scoring::is_valid_reason_id(id) && seen.insert(id.as_str())
            }) {
                return false;
            }
        }
        true
    }
}

pub(crate) async fn ingest(State(state): State<Arc<AppState>>, request: Request) -> Response {
    let mut values = request
        .headers()
        .get_all("x-lieshees-telemetry-token")
        .iter();
    let provided = values.next().and_then(|v| v.to_str().ok());
    let authorized = values.next().is_none()
        && provided.is_some_and(|token| {
            state.telemetry_token_hash.as_ref().is_some_and(|expected| {
                constant_time_eq(sha256_hex(token.as_bytes()).as_bytes(), expected.as_bytes())
            })
        });
    if !authorized {
        return ApiError::unauthorized().into_response();
    }
    let bytes = match axum::body::to_bytes(request.into_body(), MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "invalid_request",
                "telemetry body too large or unreadable",
            )
            .into_response()
        }
    };
    let mut batch: Batch = match serde_json::from_slice(&bytes) {
        Ok(batch) => batch,
        Err(_) => return ApiError::invalid_request("invalid telemetry batch").into_response(),
    };
    if batch.events.is_empty()
        || batch.events.len() > MAX_EVENTS
        || !batch.events.iter_mut().all(Event::validate)
    {
        return ApiError::validation_failed("invalid telemetry batch").into_response();
    }
    let count = batch.events.len();
    let result = state.db.run(move |conn| {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored: i64 = tx.query_row("SELECT count(*) FROM events", [], |row| row.get(0))?;
        let mut ids = HashSet::new();
        let mut new_events = 0;
        for event in &batch.events {
            if ids.insert(&event.id) {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM events WHERE id = ?1)",
                    [&event.id],
                    |row| row.get(0),
                )?;
                new_events += i64::from(!exists);
            }
        }
        if new_events > 0 && stored.saturating_add(new_events) > MAX_STORED_EVENTS {
            return Ok(false);
        }
        for event in batch.events {
            let domain: Option<String> = tx.query_row(
                "SELECT id FROM domains WHERE hostname = ?1 AND verification_state = 'verified' AND status = 'active'",
                [&event.hostname], |row| row.get(0),
            ).optional()?;
            let domain = domain.ok_or_else(|| BackendError::Validation("invalid telemetry batch".into()))?;
            let rule_ids = event
                .rule_ids
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .map_err(|e| BackendError::Internal(format!("rule id serialization failed: {e}")))?;
            tx.execute(
                "INSERT INTO events (id, domain_id, occurred_at, rule_ids, action, risk, risk_state, hostname, method, route_label, status_class, duration_ms, outcome, snapshot_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) ON CONFLICT(id) DO NOTHING",
                params![event.id, domain, event.occurred_at, rule_ids, event.action, event.risk, event.risk_state, event.hostname, event.method, event.route_label, event.status_class, event.duration_ms, event.outcome, event.snapshot_version],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }).await;
    match result {
        Ok(true) => Json(json!({"accepted": count})).into_response(),
        Ok(false) => ApiError::new(
            StatusCode::CONFLICT,
            "telemetry_capacity_reached",
            "telemetry event storage capacity reached",
        )
        .into_response(),
        Err(err) => ApiError::from_backend(err).into_response(),
    }
}
