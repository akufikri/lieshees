use super::*;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::Notify;

// Rollback journal rather than WAL: the database is capped at 16 MiB and a
// transaction's rollback journal can grow to at most the database size.
const MAX_PAGES: u32 = 4096;
const MAX_EVENTS: u64 = 10_000;
const FULL: &str = "spool capacity reached";

fn sqlite_error(error: rusqlite::Error) -> String {
    if matches!(&error, rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::DiskFull)
    {
        FULL.into()
    } else {
        error.to_string()
    }
}

fn io_error(error: std::io::Error) -> String {
    if error.raw_os_error() == Some(libc::ENOSPC) {
        FULL.into()
    } else {
        error.to_string()
    }
}

fn default_safe_action() -> String {
    "observe".to_owned()
}

fn default_safe_risk_state() -> String {
    "not_evaluated".to_owned()
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SafeEvent {
    id: String,
    occurred_at: String,
    hostname: String,
    method: String,
    route_label: String,
    status_class: Option<u16>,
    duration_ms: Option<u64>,
    outcome: String,
    snapshot_version: u64,
    #[serde(default = "default_safe_action")]
    action: String,
    #[serde(default)]
    risk: Option<f64>,
    #[serde(default = "default_safe_risk_state")]
    risk_state: String,
    #[serde(default)]
    rule_ids: Vec<String>,
    #[serde(default)]
    payload_version: Option<u8>,
    #[serde(default)]
    inspection: Option<lieshees_core::inspection::InspectionObservation>,
}
impl SafeEvent {
    fn valid(&self, id: &str) -> bool {
        let risk_valid = match self.risk {
            Some(risk) => risk.is_finite() && (0.0..=1.0).contains(&risk),
            None => true,
        };
        let risk_state_valid = match self.risk_state.as_str() {
            "evaluated" => self.risk.is_some(),
            "not_evaluated" | "unknown" => self.risk.is_none() && self.rule_ids.is_empty(),
            _ => false,
        };
        self.id == id
            && uuid::Uuid::parse_str(id).is_ok()
            && self.occurred_at.len() <= 64
            && self.occurred_at.ends_with('Z')
            && time::OffsetDateTime::parse(
                &self.occurred_at,
                &time::format_description::well_known::Rfc3339,
            )
            .is_ok()
            && lieshees_core::canonical_hostname(&self.hostname)
                .ok()
                .as_deref()
                == Some(self.hostname.as_str())
            && matches!(
                self.method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "OTHER"
            )
            && lieshees_core::scoring::is_valid_route_label(&self.route_label)
            && self.status_class.is_none_or(|n| (1..=5).contains(&n))
            && self.duration_ms.is_none_or(|n| n <= i64::MAX as u64)
            && self.snapshot_version <= i64::MAX as u64
            && matches!(
                self.outcome.as_str(),
                "upstream" | "challenge" | "rejected" | "upstream_error"
            )
            && matches!(
                self.action.as_str(),
                "observe" | "allow" | "challenge" | "throttle" | "temporary_block" | "decoy"
            )
            && risk_valid
            && risk_state_valid
            && self.rule_ids.len() <= lieshees_core::scoring::MAX_REASON_IDS
            && self
                .rule_ids
                .iter()
                .all(|id| lieshees_core::scoring::is_valid_reason_id(id))
            && match (self.payload_version, self.inspection.as_ref()) {
                (None, None) => true,
                (Some(2), Some(observation)) => {
                    observation.validate().is_ok()
                        && observation.event_id == self.id
                        && observation.route_label.as_str() == self.route_label
                }
                _ => false,
            }
    }
}

type Store = Arc<Mutex<Spool>>;
struct Spool {
    path: PathBuf,
    db: Option<Connection>,
}
impl Spool {
    fn db(&mut self) -> Result<&mut Connection, String> {
        if self.db.is_none() {
            self.db = Some(open(&self.path)?);
        }
        Ok(self.db.as_mut().unwrap())
    }
}

fn open(path: &Path) -> Result<Connection, String> {
    use std::fs::OpenOptions;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = std::fs::canonicalize(parent).map_err(io_error)?;
    let path = parent.join(path.file_name().ok_or("invalid spool path")?);
    let path = path.as_path();
    #[cfg(unix)]
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    match options.open(path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let mut existing = OpenOptions::new();
            existing.read(true).write(true);
            #[cfg(unix)]
            existing.custom_flags(libc::O_NOFOLLOW);
            let file = existing.open(path).map_err(io_error)?;
            let meta = file.metadata().map_err(|e| e.to_string())?;
            if !meta.file_type().is_file() {
                return Err("spool is not a regular file".into());
            }
            #[cfg(unix)]
            file.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(io_error(e)),
    }
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > u64::from(MAX_PAGES) * 4096 {
        return Err("spool exceeds storage limit".into());
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(sqlite_error)?;
    db.busy_timeout(Duration::from_millis(100))
        .map_err(|e| e.to_string())?;
    db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA journal_size_limit=0; PRAGMA page_size=4096;").map_err(sqlite_error)?;
    let page_size: u32 = db
        .query_row("PRAGMA page_size", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if page_size != 4096 {
        return Err("unexpected spool page size".into());
    }
    let pages: u32 = db
        .query_row(&format!("PRAGMA max_page_count={MAX_PAGES}"), [], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    if pages > MAX_PAGES {
        return Err("spool exceeds storage limit".into());
    }
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS telemetry_events (id TEXT PRIMARY KEY, payload TEXT NOT NULL);",
    )
    .map_err(sqlite_error)?;
    Ok(db)
}

async fn disk<T: Send + 'static>(
    store: Store,
    f: impl FnOnce(&mut Connection) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(move || {
        let mut store = store
            .lock()
            .map_err(|_| "spool lock poisoned".to_string())?;
        f(store.db()?)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn depth(db: &Connection) -> Result<u64, String> {
    db.query_row("SELECT count(*) FROM telemetry_events", [], |r| r.get(0))
        .map_err(|e| e.to_string())
}

type SpoolRow = (i64, Option<String>, Option<String>);
fn next_row(
    db: &Connection,
    cursor: i64,
    mut ceiling: i64,
    fresh_cursor: i64,
    prefer_fresh: bool,
) -> Result<(u64, i64, bool, Option<SpoolRow>), String> {
    let n = depth(db)?;
    if cursor == 0 {
        ceiling = db
            .query_row(
                "SELECT coalesce(max(rowid),0) FROM telemetry_events",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
    }
    let query = |lower, upper| {
        db.query_row(
            "SELECT rowid,substr(CAST(id AS BLOB),1,129),substr(CAST(payload AS BLOB),1,4097),typeof(id),typeof(payload) FROM telemetry_events WHERE rowid > ?1 AND rowid <= ?2 ORDER BY rowid LIMIT 1",
            [lower, upper],
            |r| {
                let id: Option<Vec<u8>> = r.get(1)?;
                let payload: Option<Vec<u8>> = r.get(2)?;
                let id_type: String = r.get(3)?;
                let payload_type: String = r.get(4)?;
                Ok((r.get(0)?, id.filter(|_| id_type == "text").and_then(|v| String::from_utf8(v).ok()), payload.filter(|_| payload_type == "text").and_then(|v| String::from_utf8(v).ok())))
            },
        ).optional().map_err(|e| e.to_string())
    };
    if prefer_fresh && cursor != 0 {
        if let Some(row) = query(fresh_cursor.max(ceiling), i64::MAX)? {
            return Ok((n, ceiling, true, Some(row)));
        }
    }
    Ok((n, ceiling, false, query(cursor, ceiling)?))
}

impl Sender {
    pub(super) async fn run_spooled(
        &mut self,
        client: ClientType,
        mut shutdown: watch::Receiver<bool>,
        path: PathBuf,
    ) {
        let store = Arc::new(Mutex::new(Spool { path, db: None }));
        let notify = Arc::new(Notify::new());
        let delivery = tokio::spawn(deliver(
            store.clone(),
            self.metrics.clone(),
            client,
            self.uri.clone(),
            self.token.clone(),
            notify.clone(),
            shutdown.clone(),
        ));
        loop {
            let event = tokio::select! {
                biased;
                _ = shutdown.changed() => { self.rx.close(); self.rx.recv().await },
                event = self.rx.recv() => event,
            };
            let Some(event) = event else { break };
            let payload = match serde_json::to_string(&event) {
                Ok(payload) => payload,
                Err(_) => {
                    self.metrics.lost.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };
            let result = disk(store.clone(), move |db| {
                let tx = db.transaction().map_err(sqlite_error)?;
                if depth(&tx)? >= MAX_EVENTS {
                    return Err(FULL.into());
                }
                tx.execute(
                    "INSERT INTO telemetry_events (id,payload) VALUES (?1,?2)",
                    params![event.id, payload],
                )
                .map_err(sqlite_error)?;
                let n = depth(&tx)?;
                tx.commit().map_err(sqlite_error)?;
                Ok(n)
            })
            .await;
            match result {
                Ok(n) => {
                    self.metrics.spool_depth.store(n, Ordering::Relaxed);
                    self.metrics.spool_committed.fetch_add(1, Ordering::Relaxed);
                    notify.notify_one();
                }
                Err(e) => {
                    self.metrics.lost.fetch_add(1, Ordering::Relaxed);
                    self.metrics.spool_failures.fetch_add(1, Ordering::Relaxed);
                    if e == FULL {
                        self.metrics.spool_full.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        delivery.abort();
        let _ = delivery.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn path() -> PathBuf {
        std::env::temp_dir().join(format!("lieshees-spool-{}", uuid::Uuid::new_v4()))
    }

    fn event() -> Event {
        Event {
            id: uuid::Uuid::new_v4().to_string(),
            occurred_at: "2026-12-26T00:00:00Z".into(),
            hostname: "example.com".into(),
            method: "GET",
            route_label: "other".into(),
            status_class: Some(2),
            duration_ms: None,
            outcome: "upstream",
            snapshot_version: 1,
            action: "observe",
            risk: Some(0.0),
            risk_state: "evaluated",
            rule_ids: Vec::new(),
            payload_version: None,
            inspection: None,
        }
    }

    #[test]
    fn validates_utc_and_code_classifies_full() {
        let event = event();
        let mut safe: SafeEvent =
            serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();
        assert!(safe.valid(&event.id));
        safe.occurred_at = "2026-12-26T00:00:00+00:00".into();
        assert!(!safe.valid(&event.id));
        assert_eq!(
            io_error(std::io::Error::from_raw_os_error(libc::ENOSPC)),
            FULL
        );
        assert_ne!(io_error(std::io::Error::other("full")), FULL);
    }

    #[test]
    fn accepts_v1_and_v2_payloads_and_rejects_malformed_inspection() {
        let old = event();
        let old_json = serde_json::to_string(&old).unwrap();
        assert!(!old_json.contains("payload_version"));
        assert!(!old_json.contains("inspection"));
        let safe: SafeEvent = serde_json::from_str(&old_json).unwrap();
        assert!(safe.valid(&old.id));

        let mut v2 = event();
        let mut observation = lieshees_core::inspection::InspectionObservation {
            schema_version: lieshees_core::inspection::INSPECTION_SCHEMA_VERSION,
            event_id: old.id.clone(),
            source_mode: lieshees_core::inspection::InspectionSourceMode::Pseudonymous,
            source_status: lieshees_core::inspection::SourceStatus::PrivateOrReserved,
            pseudonym_key_id: None,
            source_key: None,
            client_class: Some(lieshees_core::inspection::ClientClass::Unknown),
            route_label: lieshees_core::inspection::RouteLabel::parse("other").unwrap(),
            risk: Some(lieshees_core::inspection::RiskContext {
                state: lieshees_core::inspection::RiskState::Evaluated,
                score: Some(0),
                reason_ids: Vec::new(),
            }),
            geo: None,
            retain_until: None,
        };
        observation.event_id = v2.id.clone();
        v2.payload_version = Some(2);
        v2.inspection = Some(observation);
        let v2_json = serde_json::to_string(&v2).unwrap();
        assert!(v2_json.contains("\"payload_version\":2"));
        assert!(v2_json.contains("\"inspection\""));
        let safe: SafeEvent = serde_json::from_str(&v2_json).unwrap();
        assert!(safe.valid(&v2.id));

        let mut mismatched = v2;
        mismatched.inspection.as_mut().unwrap().event_id = uuid::Uuid::new_v4().to_string();
        let mismatched_json = serde_json::to_string(&mismatched).unwrap();
        let safe: SafeEvent = serde_json::from_str(&mismatched_json).unwrap();
        assert!(!safe.valid(&mismatched.id));

        let mut value: serde_json::Value = serde_json::from_str(&v2_json).unwrap();
        value["inspection"]["raw_path"] = serde_json::json!("PRIVATE_MARKER");
        assert!(serde_json::from_value::<SafeEvent>(value).is_err());
    }

    #[test]
    fn sweep_revisits_old_rows_even_as_new_rows_arrive() {
        let path = path();
        let db = open(&path).unwrap();
        db.execute("INSERT INTO telemetry_events VALUES ('old','{}')", [])
            .unwrap();
        db.execute("INSERT INTO telemetry_events VALUES ('second','{}')", [])
            .unwrap();
        let (_, bound, _, row) = next_row(&db, 0, 0, 0, false).unwrap();
        let first = row.unwrap();
        db.execute("INSERT INTO telemetry_events VALUES ('new','{}')", [])
            .unwrap();
        let (_, _, _, fresh) = next_row(&db, first.0, bound, 0, true).unwrap();
        assert_eq!(fresh.unwrap().1.as_deref(), Some("new"));
        let (_, _, _, second) = next_row(&db, first.0, bound, 0, false).unwrap();
        let second = second.unwrap();
        assert_eq!(second.1.as_deref(), Some("second"));
        db.execute("INSERT INTO telemetry_events VALUES ('newer','{}')", [])
            .unwrap();
        assert!(next_row(&db, second.0, bound, 0, false)
            .unwrap()
            .3
            .is_none());
        assert_eq!(
            next_row(&db, 0, 0, 0, false)
                .unwrap()
                .3
                .unwrap()
                .1
                .as_deref(),
            Some("old")
        );
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn new_event_overtakes_rejected_backlog() {
        let path = path();
        let db = open(&path).unwrap();
        let old: Vec<_> = (0..3).map(|_| event()).collect();
        for event in &old {
            db.execute(
                "INSERT INTO telemetry_events VALUES (?1,?2)",
                params![event.id, serde_json::to_string(event).unwrap()],
            )
            .unwrap();
        }
        drop(db);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let uri = format!(
            "http://{}/internal/telemetry/events",
            listener.local_addr().unwrap()
        )
        .parse()
        .unwrap();
        let metrics = Arc::new(Metrics::default());
        let store = Arc::new(Mutex::new(Spool {
            path: path.clone(),
            db: None,
        }));
        let (shutdown, rx) = watch::channel(false);
        let task = tokio::spawn(deliver(
            store,
            metrics,
            crate::server::build_http_client().unwrap(),
            uri,
            HeaderValue::from_static("01234567890123456789012345678901"),
            Arc::new(Notify::new()),
            rx,
        ));
        let (mut first, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut buf = [0; 4096];
        let n = first.read(&mut buf).await.unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).contains(&old[0].id));
        let fresh = event();
        let db = open(&path).unwrap();
        db.execute(
            "INSERT INTO telemetry_events VALUES (?1,?2)",
            params![fresh.id, serde_json::to_string(&fresh).unwrap()],
        )
        .unwrap();
        drop(db);
        first
            .write_all(b"HTTP/1.1 409 Conflict\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let (mut second, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let n = second.read(&mut buf).await.unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).contains(&fresh.id));
        shutdown.send(true).unwrap();
        task.await.unwrap();
        let db = open(&path).unwrap();
        assert_eq!(depth(&db).unwrap(), 4);
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn storage_limit_preserves_committed_rows_and_private_file() {
        let path = path();
        let db = open(&path).unwrap();
        db.execute("INSERT INTO telemetry_events VALUES ('old','{}')", [])
            .unwrap();
        let result = db.execute(
            "INSERT INTO telemetry_events VALUES ('large',?1)",
            ["x".repeat(17 * 1024 * 1024)],
        );
        assert_eq!(sqlite_error(result.unwrap_err()), FULL);
        assert_eq!(depth(&db).unwrap(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        drop(db);
        assert_eq!(depth(&open(&path).unwrap()).unwrap(), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn shutdown_commits_queued_event_for_restart() {
        let path = path();
        let token = path.with_extension("token");
        std::fs::write(&token, "01234567890123456789012345678901").unwrap();
        let (telemetry, sender) = setup(
            "http://127.0.0.1:1/internal/telemetry/events",
            &token,
            Some(path.clone()),
        )
        .unwrap();
        let event = event();
        let id = event.id.clone();
        telemetry.enqueue(event);
        let metrics = telemetry.metrics.clone();
        let (shutdown, rx) = watch::channel(false);
        shutdown.send(true).unwrap();
        sender
            .run(crate::server::build_http_client().unwrap(), rx)
            .await;
        assert_eq!(metrics.spool_committed.load(Ordering::Relaxed), 1);
        let db = open(&path).unwrap();
        let stored: String = db
            .query_row("SELECT id FROM telemetry_events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stored, id);
        drop(db);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(token).unwrap();
    }

    #[tokio::test]
    async fn disk_error_counts_loss_and_shutdown_drains() {
        let token = path().with_extension("token");
        let path = path().join("missing").join("spool");
        std::fs::write(&token, "01234567890123456789012345678901").unwrap();
        let (telemetry, sender) = setup(
            "http://127.0.0.1:1/internal/telemetry/events",
            &token,
            Some(path),
        )
        .unwrap();
        std::fs::remove_file(token).unwrap();
        let metrics = telemetry.metrics.clone();
        telemetry.enqueue(event());
        let (shutdown, rx) = watch::channel(false);
        shutdown.send(true).unwrap();
        sender
            .run(crate::server::build_http_client().unwrap(), rx)
            .await;
        assert_eq!(metrics.lost.load(Ordering::Relaxed), 1);
        assert!(metrics.spool_failures.load(Ordering::Relaxed) >= 1);
    }

    #[tokio::test]
    async fn restart_retries_until_ack_and_keeps_original_id() {
        let path = path();
        let token = path.with_extension("token");
        std::fs::write(&token, "01234567890123456789012345678901").unwrap();
        let event = event();
        let id = event.id.clone();
        let db = open(&path).unwrap();
        db.execute(
            "INSERT INTO telemetry_events VALUES ('malformed','not-json')",
            [],
        )
        .unwrap();
        db.execute("INSERT INTO telemetry_events VALUES (X'ff', '{}')", [])
            .unwrap();
        db.execute(
            "INSERT INTO telemetry_events VALUES (CAST(X'fe' AS TEXT), '{}')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO telemetry_events VALUES ('blob-payload', X'ff')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO telemetry_events VALUES ('bad-utf8', CAST(X'ff' AS TEXT))",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO telemetry_events VALUES (?1,?2)",
            params![id, serde_json::to_string(&event).unwrap()],
        )
        .unwrap();
        drop(db);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/internal/telemetry/events",
            listener.local_addr().unwrap()
        );
        let (telemetry, sender) = setup(&url, &token, Some(path.clone())).unwrap();
        let metrics = telemetry.metrics.clone();
        let (shutdown, rx) = watch::channel(false);
        let task = tokio::spawn(sender.run(crate::server::build_http_client().unwrap(), rx));
        for attempt in 0..2 {
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut data = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = stream.read(&mut buf).await.unwrap();
                assert_ne!(n, 0);
                data.extend_from_slice(&buf[..n]);
                if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..end]);
                    let length: usize = headers
                        .lines()
                        .find_map(|line| {
                            let (key, value) = line.split_once(':')?;
                            key.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse().unwrap())
                        })
                        .unwrap();
                    if data.len() >= end + 4 + length {
                        let body: serde_json::Value =
                            serde_json::from_slice(&data[end + 4..end + 4 + length]).unwrap();
                        assert_eq!(body["events"][0]["id"], id);
                        break;
                    }
                }
            }
            if attempt == 0 {
                stream
                    .write_all(
                        b"HTTP/1.1 409 Conflict\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await
                    .unwrap();
                let db = open(&path).unwrap();
                assert_eq!(depth(&db).unwrap(), 1);
                let retained: String = db
                    .query_row("SELECT id FROM telemetry_events", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(retained, id);
                assert_eq!(metrics.spool_invalid.load(Ordering::Relaxed), 5);
                assert_eq!(metrics.lost.load(Ordering::Relaxed), 5);
            } else {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"accepted\":1}").await.unwrap();
            }
        }
        tokio::time::timeout(Duration::from_secs(3), async {
            while metrics.accepted.load(Ordering::Relaxed) == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(depth(&open(&path).unwrap()).unwrap(), 0);
        assert_eq!(metrics.delivery_failures.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.delivery_uncertain.load(Ordering::Relaxed), 0);
        assert_eq!(metrics.spool_failures.load(Ordering::Relaxed), 0);
        shutdown.send(true).unwrap();
        drop(telemetry);
        task.await.unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(token).unwrap();
    }
}

async fn deliver(
    store: Store,
    metrics: Arc<Metrics>,
    client: ClientType,
    uri: Uri,
    token: HeaderValue,
    notify: Arc<Notify>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut cursor = 0i64;
    let mut ceiling = 0i64;
    let mut fresh_cursor = 0i64;
    let mut prefer_fresh = false;
    loop {
        if *shutdown.borrow() {
            break;
        }
        let row = disk(store.clone(), move |db| {
            next_row(db, cursor, ceiling, fresh_cursor, prefer_fresh)
        })
        .await;
        let mut delay = Duration::from_millis(100);
        let mut idle = false;
        match row {
            Ok((n, bound, fresh, Some((rowid, id, payload)))) => {
                metrics.spool_depth.store(n, Ordering::Relaxed);
                ceiling = bound;
                if fresh {
                    fresh_cursor = rowid;
                } else {
                    cursor = rowid;
                }
                prefer_fresh = !fresh;
                if let Some((id, event)) = id.zip(payload).and_then(|(id, payload)| {
                    serde_json::from_str::<SafeEvent>(&payload)
                        .ok()
                        .filter(|event| payload.len() <= 4096 && event.valid(&id))
                        .map(|event| (id, event))
                }) {
                    let body = Bytes::from(serde_json::json!({"events":[event]}).to_string());
                    let request = Request::post(uri.clone())
                        .header("content-type", "application/json")
                        .header("x-lieshees-telemetry-token", token.clone())
                        .body(Full::new(body))
                        .expect("validated request");
                    metrics.spool_replayed.fetch_add(1, Ordering::Relaxed);
                    let result = tokio::time::timeout(Duration::from_secs(2), async {
                        let response = client.request(request).await.map_err(|_| ())?;
                        let status = response.status();
                        let body = Limited::new(response.into_body(), 4096)
                            .collect()
                            .await
                            .map_err(|_| ())?
                            .to_bytes();
                        Ok::<_, ()>((status, body))
                    })
                    .await;
                    let acknowledged = matches!(result, Ok(Ok((status, ref body))) if status == http::StatusCode::OK && serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|v| v.get("accepted").and_then(|x| x.as_u64())) == Some(1));
                    if acknowledged {
                        let removed = disk(store.clone(), move |db| {
                            db.execute(
                                "DELETE FROM telemetry_events WHERE rowid=?1 AND id=?2",
                                params![rowid, id],
                            )
                            .map_err(|e| e.to_string())?;
                            depth(db)
                        })
                        .await;
                        match removed {
                            Ok(n) => {
                                metrics.spool_depth.store(n, Ordering::Relaxed);
                                metrics.accepted.fetch_add(1, Ordering::Relaxed);
                                if fresh {
                                    fresh_cursor = ceiling;
                                }
                                delay = Duration::ZERO;
                            }
                            Err(_) => {
                                metrics.spool_failures.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    } else {
                        metrics.delivery_failures.fetch_add(1, Ordering::Relaxed);
                        if !matches!(result, Ok(Ok((status, _))) if status.is_client_error()) {
                            metrics.delivery_uncertain.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                } else {
                    metrics.spool_invalid.fetch_add(1, Ordering::Relaxed);
                    let removed = disk(store.clone(), move |db| {
                        let tx = db.transaction().map_err(|e| e.to_string())?;
                        let removed = tx
                            .execute("DELETE FROM telemetry_events WHERE rowid=?1", [rowid])
                            .map_err(|e| e.to_string())?;
                        let n = depth(&tx)?;
                        tx.commit().map_err(|e| e.to_string())?;
                        Ok((removed, n))
                    })
                    .await;
                    match removed {
                        Ok((removed, n)) => {
                            metrics.spool_depth.store(n, Ordering::Relaxed);
                            metrics.lost.fetch_add(removed as u64, Ordering::Relaxed);
                            if fresh {
                                fresh_cursor = ceiling;
                            }
                            delay = Duration::ZERO;
                        }
                        Err(_) => {
                            metrics.spool_failures.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
            Ok((n, _, _, None)) => {
                metrics.spool_depth.store(n, Ordering::Relaxed);
                cursor = 0;
                ceiling = 0;
                fresh_cursor = 0;
                prefer_fresh = false;
                delay = Duration::from_secs(1);
                idle = n == 0;
            }
            Err(_) => {
                metrics.spool_failures.fetch_add(1, Ordering::Relaxed);
            }
        }
        tokio::select! { _ = shutdown.changed() => break, _ = notify.notified(), if idle => {}, _ = tokio::time::sleep(delay) => {} }
    }
}
