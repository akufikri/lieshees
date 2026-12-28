use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, TransactionBehavior};
use serde_json::Value;

use crate::error::BackendError;
use crate::timeutil::now_rfc3339;

pub const SCHEMA_VERSION: i64 = 6;

const V1_SCHEMA: &str = r#"
CREATE TABLE users (
    id TEXT PRIMARY KEY NOT NULL,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('admin', 'analyst')),
    last_totp_step INTEGER,
    created_at TEXT NOT NULL
);

CREATE TABLE secrets (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    type TEXT NOT NULL,
    key_id TEXT NOT NULL,
    ciphertext BLOB NOT NULL,
    nonce BLOB NOT NULL,
    format_version INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_secrets_user_type ON secrets(user_id, type);

CREATE TABLE sessions (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    csrf_hash TEXT NOT NULL,
    ip TEXT,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
CREATE INDEX idx_sessions_expires ON sessions(expires_at);

CREATE TABLE api_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    token_hash TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL,
    expires_at TEXT,
    last_used_at TEXT,
    revoked_at TEXT
);
CREATE INDEX idx_api_tokens_user ON api_tokens(user_id);

CREATE TABLE domains (
    id TEXT PRIMARY KEY NOT NULL,
    hostname TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL,
    verification_state TEXT NOT NULL,
    verification_token_hash TEXT,
    verification_expires_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX idx_domains_hostname ON domains(hostname);

CREATE TABLE upstreams (
    id TEXT PRIMARY KEY NOT NULL,
    domain_id TEXT NOT NULL UNIQUE REFERENCES domains(id) ON DELETE CASCADE,
    destination TEXT NOT NULL,
    tls_policy TEXT NOT NULL DEFAULT 'verify',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE policy_versions (
    id TEXT PRIMARY KEY NOT NULL,
    domain_id TEXT NOT NULL REFERENCES domains(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    policy_document TEXT NOT NULL,
    state TEXT NOT NULL,
    created_by TEXT REFERENCES users(id),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    published_at TEXT,
    UNIQUE(domain_id, version)
);
CREATE INDEX idx_policy_domain_state ON policy_versions(domain_id, state);

CREATE TABLE audit_logs (
    id TEXT PRIMARY KEY NOT NULL,
    actor_id TEXT,
    action TEXT NOT NULL,
    target TEXT,
    time TEXT NOT NULL,
    outcome TEXT NOT NULL,
    policy_version INTEGER,
    details TEXT
);
CREATE INDEX idx_audit_logs_time ON audit_logs(time);

CREATE TABLE recovery_codes (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL UNIQUE,
    used_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_recovery_codes_user ON recovery_codes(user_id);

CREATE TABLE system_state (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE TABLE events (
    id TEXT PRIMARY KEY NOT NULL,
    domain_id TEXT REFERENCES domains(id) ON DELETE SET NULL,
    occurred_at TEXT NOT NULL,
    rule_ids TEXT,
    action TEXT,
    risk REAL,
    metadata TEXT,
    incident_id TEXT
);
CREATE INDEX idx_events_domain_time ON events(domain_id, occurred_at);

CREATE TABLE incidents (
    id TEXT PRIMARY KEY NOT NULL,
    domain_id TEXT REFERENCES domains(id) ON DELETE SET NULL,
    opened_at TEXT NOT NULL,
    status TEXT NOT NULL,
    summary TEXT,
    confidence REAL
);
CREATE INDEX idx_incidents_domain_opened ON incidents(domain_id, opened_at);

CREATE TABLE challenge_sessions (
    id_hash TEXT PRIMARY KEY NOT NULL,
    domain_id TEXT REFERENCES domains(id) ON DELETE SET NULL,
    binding_hash TEXT NOT NULL,
    state TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT
);
CREATE INDEX idx_challenge_sessions_expires ON challenge_sessions(expires_at);

CREATE TABLE decoy_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    domain_id TEXT REFERENCES domains(id) ON DELETE SET NULL,
    started_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    budget_state TEXT
);

INSERT INTO system_state(key, value) VALUES ('snapshot_version', '0');
"#;

const V2_MIGRATION: &str = r#"
ALTER TABLE challenge_sessions ADD COLUMN moves_used INTEGER NOT NULL DEFAULT 0;
ALTER TABLE challenge_sessions ADD COLUMN moves_limit INTEGER NOT NULL DEFAULT 60;
ALTER TABLE challenge_sessions ADD COLUMN invalid_attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE challenge_sessions ADD COLUMN invalid_limit INTEGER NOT NULL DEFAULT 5;
ALTER TABLE challenge_sessions ADD COLUMN last_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE challenge_sessions ADD COLUMN clearance_issued_at TEXT;
ALTER TABLE challenge_sessions ADD COLUMN clearance_expires_at TEXT;
ALTER TABLE challenge_sessions ADD COLUMN clearance_nonce TEXT;
"#;

const V3_MIGRATION: &str = r#"
ALTER TABLE events ADD COLUMN hostname TEXT;
ALTER TABLE events ADD COLUMN method TEXT;
ALTER TABLE events ADD COLUMN route_label TEXT;
ALTER TABLE events ADD COLUMN status_class INTEGER;
ALTER TABLE events ADD COLUMN duration_ms INTEGER;
ALTER TABLE events ADD COLUMN outcome TEXT;
ALTER TABLE events ADD COLUMN snapshot_version INTEGER;
"#;

const V5_MIGRATION: &str = r#"
ALTER TABLE events ADD COLUMN risk_state TEXT;
"#;

const V6_MIGRATION: &str = r#"
CREATE TABLE inspection_observations (
    event_id TEXT PRIMARY KEY NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    schema_version INTEGER NOT NULL,
    source_mode TEXT NOT NULL,
    source_status TEXT NOT NULL,
    pseudonym_key_id TEXT,
    source_key TEXT,
    client_class TEXT,
    route_label TEXT NOT NULL,
    risk_state TEXT,
    risk_score INTEGER,
    risk_reason_ids TEXT,
    geo_status TEXT,
    country_code TEXT,
    region TEXT,
    city TEXT,
    asn INTEGER,
    asn_org TEXT,
    enrichment_source TEXT,
    db_build TEXT,
    looked_up_at TEXT,
    retain_until TEXT,
    received_at TEXT NOT NULL
);
CREATE INDEX idx_inspection_source_key ON inspection_observations(source_key);
CREATE INDEX idx_inspection_route_label ON inspection_observations(route_label);
CREATE INDEX idx_inspection_received_at ON inspection_observations(received_at);
"#;

const V4_MIGRATION: &str = r#"
ALTER TABLE challenge_sessions ADD COLUMN fallback_used INTEGER NOT NULL DEFAULT 0;

CREATE TABLE challenge_daily_metrics (
    day TEXT PRIMARY KEY NOT NULL,
    issued INTEGER NOT NULL DEFAULT 0,
    completed INTEGER NOT NULL DEFAULT 0,
    expired_abandoned INTEGER NOT NULL DEFAULT 0,
    superseded INTEGER NOT NULL DEFAULT 0,
    invalid_attempts INTEGER NOT NULL DEFAULT 0,
    fallback_sessions INTEGER NOT NULL DEFAULT 0
);
"#;

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, BackendError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let mut conn = Connection::open(path)?;
        configure_connection(&mut conn)?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Run a closure with exclusive access to the SQLite connection on the
    /// blocking thread pool.
    pub async fn run<T, F>(self: &Arc<Self>, f: F) -> Result<T, BackendError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, BackendError> + Send + 'static,
    {
        let db = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut guard = db.conn.lock().unwrap_or_else(|e| e.into_inner());
            f(&mut guard)
        })
        .await
        .map_err(|e| BackendError::Internal(format!("database task failed: {e}")))?
    }

    /// Run a closure directly on the calling thread (used by synchronous setup
    /// and tests that own a `Db` outside the async runtime).
    pub fn run_sync<T, F>(&self, f: F) -> Result<T, BackendError>
    where
        F: FnOnce(&mut Connection) -> Result<T, BackendError>,
    {
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    }
}

fn configure_connection(conn: &mut Connection) -> Result<(), BackendError> {
    conn.busy_timeout(std::time::Duration::from_millis(5_000))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

fn migrate(conn: &mut Connection) -> Result<(), BackendError> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current > SCHEMA_VERSION {
        return Err(BackendError::Config(format!(
            "database schema version {current} is newer than supported version {SCHEMA_VERSION}"
        )));
    }
    if current == 0 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(V1_SCHEMA)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
    }
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current == 1 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(V2_MIGRATION)?;
        tx.pragma_update(None, "user_version", 2)?;
        tx.commit()?;
    }
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current == 2 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(V3_MIGRATION)?;
        tx.pragma_update(None, "user_version", 3)?;
        tx.commit()?;
    }
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current == 3 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(V4_MIGRATION)?;
        tx.pragma_update(None, "user_version", 4)?;
        tx.execute(
            "INSERT OR IGNORE INTO system_state(key, value) VALUES ('challenge_metrics_since', ?1)",
            [now_rfc3339()],
        )?;
        tx.commit()?;
    }
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current == 4 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(V5_MIGRATION)?;
        tx.pragma_update(None, "user_version", 5)?;
        tx.commit()?;
    }
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current == 5 {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(V6_MIGRATION)?;
        tx.pragma_update(None, "user_version", 6)?;
        tx.commit()?;
    }
    Ok(())
}

pub struct AuditEntry<'a> {
    pub actor_id: Option<&'a str>,
    pub action: &'a str,
    pub target: Option<&'a str>,
    pub outcome: &'a str,
    pub policy_version: Option<i64>,
    pub details: Option<&'a Value>,
}

/// Insert a durable audit row using the caller's connection/transaction.
/// Callers must invoke this inside the same transaction as the mutation so
/// an audit failure rolls the mutation back (D-10).
pub fn insert_audit(conn: &Connection, entry: &AuditEntry<'_>) -> rusqlite::Result<()> {
    let details = entry
        .details
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?;
    conn.execute(
        "INSERT INTO audit_logs (id, actor_id, action, target, time, outcome, policy_version, details)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            uuid::Uuid::new_v4().to_string(),
            entry.actor_id,
            entry.action,
            entry.target,
            now_rfc3339(),
            entry.outcome,
            entry.policy_version,
            details,
        ],
    )?;
    Ok(())
}

pub fn get_state(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT value FROM system_state WHERE key = ?1",
        [key],
        |row| row.get(0),
    )
    .optional()
}

pub fn set_state(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO system_state(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

pub fn snapshot_version(conn: &Connection) -> rusqlite::Result<u64> {
    Ok(get_state(conn, "snapshot_version")?
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0))
}

pub fn increment_snapshot_version(conn: &Connection) -> rusqlite::Result<u64> {
    let next = snapshot_version(conn)?.saturating_add(1);
    set_state(conn, "snapshot_version", &next.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_v2_events_without_changing_existing_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(V1_SCHEMA).unwrap();
            conn.execute_batch(V2_MIGRATION).unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
            conn.execute("INSERT INTO events (id, occurred_at, action, risk, metadata) VALUES ('old', '2026-01-01T00:00:00Z', 'block', 0.5, '{}')", []).unwrap();
        }
        let db = Db::open(&path).unwrap();
        db.run_sync(|conn| {
            let row: (String, f64, Option<String>, Option<i64>) = conn.query_row(
                "SELECT action, risk, hostname, duration_ms FROM events WHERE id = 'old'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            assert_eq!(row, ("block".into(), 0.5, None, None));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn migrates_v1_challenge_sessions_to_v2_with_bounded_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(V1_SCHEMA).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }
        let db = Db::open(&path).unwrap();
        db.run_sync(|conn| {
            let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
            assert_eq!(version, SCHEMA_VERSION);
            let columns: Vec<String> = conn
                .prepare("PRAGMA table_info(challenge_sessions)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?;
            for expected in [
                "moves_used",
                "moves_limit",
                "invalid_attempts",
                "invalid_limit",
                "last_seq",
                "clearance_issued_at",
                "clearance_expires_at",
                "clearance_nonce",
            ] {
                assert!(columns.iter().any(|name| name == expected), "missing {expected}");
            }
            let event_columns: Vec<String> = conn
                .prepare("PRAGMA table_info(events)")?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?;
            assert!(event_columns.iter().any(|name| name == "risk_state"));
            let inspection_table: i64 = conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'inspection_observations'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(inspection_table, 1);
            conn.execute(
                "INSERT INTO challenge_sessions
                 (id_hash, binding_hash, state, expires_at)
                 VALUES ('h', 'b', '{}', '2099-01-01T00:00:00Z')",
                [],
            )?;
            let (moves_limit, invalid_limit, last_seq): (i64, i64, i64) = conn.query_row(
                "SELECT moves_limit, invalid_limit, last_seq FROM challenge_sessions WHERE id_hash = 'h'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!((moves_limit, invalid_limit, last_seq), (60, 5, 0));
            Ok(())
        })
        .unwrap();
    }
}
