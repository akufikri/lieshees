use std::sync::{Arc, Mutex};

use crate::config::BackendConfig;
use crate::crypto::MasterKey;
use crate::db::{self, Db};
use crate::error::BackendError;
use crate::policy::parse_policy_document;
use crate::timeutil::{after_secs, format_ts, now_rfc3339, now_utc};

#[derive(Default)]
pub struct SnapshotState {
    last_success_at: Mutex<Option<String>>,
    last_error: Mutex<Option<String>>,
}

impl SnapshotState {
    pub fn new(initial_success: Option<String>) -> Self {
        Self {
            last_success_at: Mutex::new(initial_success),
            last_error: Mutex::new(None),
        }
    }

    pub fn last_success_at(&self) -> Option<String> {
        self.last_success_at
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn is_healthy(&self) -> bool {
        self.last_error().is_none()
    }

    fn record_success(&self, written_at: &str) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self
            .last_success_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(written_at.to_owned());
    }

    fn record_error(&self, message: String) {
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SnapshotDomain {
    pub hostname: String,
    pub upstream: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub challenge: Option<lieshees_core::challenge::ChallengeRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scoring: Option<lieshees_core::scoring::ScoringRule>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SnapshotClearanceKey {
    pub kid: String,
    pub algorithm: String,
    pub public_key: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SnapshotDoc {
    pub version: u64,
    pub expires_at: String,
    pub domains: Vec<SnapshotDomain>,
    pub clearance_keys: Vec<SnapshotClearanceKey>,
    pub challenge_exemptions: lieshees_core::challenge::ChallengeExemptions,
}

#[derive(Debug, Clone)]
pub struct WrittenSnapshot {
    pub version: u64,
    pub expires_at: String,
    pub written_at: String,
    pub domains: usize,
}

/// Rewrite the Guard snapshot from active domains and upstreams. Returns
/// `Ok(None)` when there are no active domains (Guard rejects empty snapshots).
pub async fn write_current(
    db: &Arc<Db>,
    config: &BackendConfig,
    state: &Arc<SnapshotState>,
    master_key: &MasterKey,
) -> Result<Option<WrittenSnapshot>, BackendError> {
    let config = config.clone();
    let state = Arc::clone(state);
    let clearance_seed = lieshees_core::challenge::derive_clearance_seed(master_key.key_bytes());
    db.run(move |conn| write_current_sync(conn, &config, &state, &clearance_seed))
        .await
}

/// Synchronous core used by the refresher, API handlers and unit tests.
pub fn write_current_sync(
    conn: &rusqlite::Connection,
    config: &BackendConfig,
    state: &SnapshotState,
    clearance_seed: &[u8; 32],
) -> Result<Option<WrittenSnapshot>, BackendError> {
    match write_inner(conn, config, clearance_seed) {
        Ok(Some(written)) => {
            state.record_success(&written.written_at);
            Ok(Some(written))
        }
        Ok(None) => Ok(None),
        Err(err) => {
            state.record_error(err.to_string());
            Err(err)
        }
    }
}

fn write_inner(
    conn: &rusqlite::Connection,
    config: &BackendConfig,
    clearance_seed: &[u8; 32],
) -> Result<Option<WrittenSnapshot>, BackendError> {
    let mut stmt = conn.prepare(
        "SELECT d.hostname, u.destination, p.policy_document
         FROM domains d
         JOIN upstreams u ON u.domain_id = d.id
         LEFT JOIN policy_versions p
           ON p.domain_id = d.id AND p.state = 'published'
         WHERE d.status = 'active'
         ORDER BY d.hostname",
    )?;
    let mut domains: Vec<SnapshotDomain> = Vec::new();
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })?;
    for row in rows {
        let (hostname, upstream, policy_document) = row?;
        let (challenge, scoring) = match policy_document {
            Some(text) => {
                let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                    BackendError::Internal(format!("stored policy document is invalid: {e}"))
                })?;
                let policy = parse_policy_document(&value).map_err(|e| {
                    BackendError::Internal(format!("stored policy document is invalid: {e}"))
                })?;
                (policy.challenge_rule(), policy.scoring_rule().cloned())
            }
            None => (None, None),
        };
        domains.push(SnapshotDomain {
            hostname,
            upstream,
            challenge,
            scoring,
        });
    }
    if domains.is_empty() {
        return Ok(None);
    }

    let version = db::snapshot_version(conn)?.max(1);
    let now = now_utc();
    let expires_at = format_ts(after_secs(now, config.snapshot_ttl_secs));
    let doc = SnapshotDoc {
        version,
        expires_at: expires_at.clone(),
        domains,
        clearance_keys: vec![SnapshotClearanceKey {
            kid: lieshees_core::challenge::clearance_key_id().to_owned(),
            algorithm: "Ed25519".to_owned(),
            public_key: lieshees_core::challenge::clearance_public_key_b64(clearance_seed),
        }],
        challenge_exemptions: config.challenge_exemptions.clone(),
    };
    let json = serde_json::to_string(&doc)
        .map_err(|e| BackendError::Internal(format!("snapshot serialization failed: {e}")))?;
    // Validate exactly what Guard will parse before touching the live file.
    lieshees_core::ValidatedSnapshot::parse(&json)
        .map_err(|e| BackendError::Internal(format!("generated snapshot is invalid: {e}")))?;

    atomic_write(&config.snapshot_path, json.as_bytes())?;

    let written_at = now_rfc3339();
    db::set_state(conn, "last_snapshot_at", &written_at)?;

    Ok(Some(WrittenSnapshot {
        version,
        expires_at,
        written_at,
        domains: doc.domains.len(),
    }))
}

fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> Result<(), BackendError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    std::fs::create_dir_all(&parent)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| BackendError::Internal("snapshot_path has no file name".into()))?;
    let tmp_name = format!(".{file_name}.tmp-{}", uuid::Uuid::new_v4());
    let tmp_path = parent.join(tmp_name);
    {
        use std::io::Write;
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    // Best-effort directory fsync for rename durability.
    if let Ok(dir) = std::fs::File::open(&parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::timeutil::parse_ts;
    use lieshees_core::ValidatedSnapshot;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn test_config(dir: &TempDir) -> BackendConfig {
        BackendConfig {
            bind: "127.0.0.1:0".parse().unwrap(),
            db_path: dir.path().join("db.sqlite"),
            snapshot_path: dir.path().join("snapshot.json"),
            master_key_path: dir.path().join("master.key"),
            telemetry_token_path: None,
            master_key_id: "k1".into(),
            snapshot_ttl_secs: 600,
            snapshot_refresh_secs: 60,
            session_ttl_secs: 43_200,
            argon2_memory_kib: 1024,
            argon2_iterations: 1,
            argon2_parallelism: 1,
            login_max_failures: 5,
            login_window_secs: 900,
            secure_cookies: true,
            static_dir: None,
            challenge_ttl_secs: 300,
            clearance_ttl_secs: 90,
            challenge_max_moves: 60,
            challenge_max_invalid_attempts: 5,
            challenge_issue_per_session: 10,
            challenge_issue_per_ip: 30,
            challenge_issue_window_secs: 60,
            challenge_cleanup_interval_secs: 60,
            challenge_exemptions: lieshees_core::challenge::ChallengeExemptions::default(),
            inspection: lieshees_core::inspection::InspectionConfig::default(),
        }
    }

    fn clearance_seed() -> [u8; 32] {
        lieshees_core::challenge::derive_clearance_seed(&[7u8; 32])
    }

    fn seed_active_domain(conn: &rusqlite::Connection, host: &str, upstream: &str) {
        let now = now_rfc3339();
        conn.execute(
            "INSERT INTO domains (id, hostname, status, verification_state, created_at, updated_at)
             VALUES (?1, ?2, 'active', 'verified', ?3, ?3)",
            rusqlite::params![uuid::Uuid::new_v4().to_string(), host, now],
        )
        .unwrap();
        let domain_id: String = conn
            .query_row("SELECT id FROM domains WHERE hostname = ?1", [host], |r| {
                r.get(0)
            })
            .unwrap();
        conn.execute(
            "INSERT INTO upstreams (id, domain_id, destination, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            rusqlite::params![uuid::Uuid::new_v4().to_string(), domain_id, upstream, now],
        )
        .unwrap();
    }

    #[test]
    fn skips_empty_domains_and_writes_valid_snapshot() {
        let dir = TempDir::new().unwrap();
        let mut config = test_config(&dir);
        config.challenge_exemptions = lieshees_core::challenge::ChallengeExemptions {
            extensions: vec!["css".into()],
            paths: vec!["/health/*".into()],
        };
        let db = Db::open(&config.db_path).unwrap();
        let state = SnapshotState::default();

        let seed = clearance_seed();
        let result = db
            .run_sync(|conn| write_current_sync(conn, &config, &state, &seed))
            .unwrap();
        assert!(result.is_none());
        assert!(!PathBuf::from(&config.snapshot_path).exists());

        db.run_sync(|conn| {
            seed_active_domain(conn, "app.example.test", "http://127.0.0.1:3000");
            db::set_state(conn, "snapshot_version", "4")?;
            Ok(())
        })
        .unwrap();

        let written = db
            .run_sync(|conn| write_current_sync(conn, &config, &state, &seed))
            .unwrap()
            .unwrap();
        assert_eq!(written.version, 4);
        assert_eq!(written.domains, 1);
        assert!(state.is_healthy());
        assert_eq!(
            state.last_success_at().as_deref(),
            Some(written.written_at.as_str())
        );

        let text = std::fs::read_to_string(&config.snapshot_path).unwrap();
        let snapshot = ValidatedSnapshot::parse(&text).unwrap();
        assert_eq!(snapshot.version(), 4);
        assert_eq!(
            snapshot.upstream_for("app.example.test"),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(
            snapshot.challenge_exemptions().extensions,
            vec!["css".to_owned()]
        );
        assert_eq!(
            snapshot.challenge_exemptions().paths,
            vec!["/health/*".to_owned()]
        );
        let parsed_expiry = parse_ts(&written.expires_at).unwrap();
        assert!(parsed_expiry > now_utc());
        // No leftover temp files in the directory.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn write_failure_marks_state_unhealthy() {
        let dir = TempDir::new().unwrap();
        let mut config = test_config(&dir);
        // A regular file blocks creating the parent directory.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        config.snapshot_path = blocker.join("snapshot.json");
        let db = Db::open(&config.db_path).unwrap();
        let state = SnapshotState::default();
        db.run_sync(|conn| {
            seed_active_domain(conn, "app.example.test", "http://127.0.0.1:3000");
            Ok(())
        })
        .unwrap();
        let seed = clearance_seed();
        let result = db.run_sync(|conn| write_current_sync(conn, &config, &state, &seed));
        assert!(result.is_err());
        assert!(!state.is_healthy());
    }
}
