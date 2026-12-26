mod common;

use std::{path::Path, time::Duration};

use common::*;
use lieshees_core::ValidatedSnapshot;
use serde_json::{json, Value};

const TELEMETRY_TOKEN: &str = "0123456789abcdef0123456789abcdef";
const HOST: &str = "spool.example.test";

async fn pending_events(path: &Path) -> Vec<Value> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let events =
            rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .ok()
                .and_then(|conn| {
                    let mut statement = conn
                        .prepare("SELECT payload FROM telemetry_events ORDER BY id")
                        .ok()?;
                    let rows = statement
                        .query_map([], |row| row.get::<_, String>(0))
                        .ok()?;
                    rows.collect::<Result<Vec<_>, _>>().ok()
                });
        if let Some(events) = events.filter(|events| events.len() == 2) {
            return events
                .iter()
                .map(|event| serde_json::from_str(event).unwrap())
                .collect();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "event was not committed to the spool"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn wait_until_drained(path: &Path) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let count =
            rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .ok()
                .and_then(|conn| {
                    conn.query_row("SELECT count(*) FROM telemetry_events", [], |row| {
                        row.get::<_, i64>(0)
                    })
                    .ok()
                });
        if count == Some(0) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "spool was not drained after replay"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

enum TestGuard {
    Embedded(lieshees_guard::RunningGuard),
    #[cfg(unix)]
    Process(GuardProcess),
}

#[cfg(unix)]
struct GuardProcess {
    child: std::process::Child,
    finished: bool,
}

#[cfg(unix)]
impl GuardProcess {
    fn kill_group(&mut self) -> std::io::Result<std::process::ExitStatus> {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        // The child owns its process group, so even descendants cannot outlive the test.
        let result = unsafe { kill(-(self.child.id() as i32), 9) };
        let error = (result != 0).then(std::io::Error::last_os_error);
        let status = self.child.wait();
        self.finished = true;
        match error {
            Some(error) => Err(error),
            None => status,
        }
    }
}

#[cfg(unix)]
impl Drop for GuardProcess {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.kill_group();
        }
    }
}

async fn start_guard(config: &Value, config_path: &Path, abrupt: bool) -> TestGuard {
    if abrupt {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let binary = std::env::var_os("LIESHEES_GUARD_BINARY")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                        .parent()
                        .unwrap()
                        .parent()
                        .unwrap();
                    std::env::var_os("CARGO_TARGET_DIR")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| root.join("target"))
                        .join("debug")
                        .join("lieshees-guard")
                });
            std::fs::write(config_path, serde_json::to_vec(config).unwrap()).unwrap();
            let child = std::process::Command::new(binary)
                .arg("--config")
                .arg(config_path)
                .process_group(0)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("build the lieshees-guard binary before running this test");
            let mut process = GuardProcess {
                child,
                finished: false,
            };
            let address = config["bind"].as_str().unwrap();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
            loop {
                assert!(
                    process.child.try_wait().unwrap().is_none(),
                    "Guard process exited during startup"
                );
                if tokio::net::TcpStream::connect(address).await.is_ok() {
                    break;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "Guard process did not start"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            return TestGuard::Process(process);
        }
        #[cfg(not(unix))]
        panic!("abrupt process test requires Unix");
    }
    let guard_config: lieshees_guard::GuardConfig = serde_json::from_value(config.clone()).unwrap();
    TestGuard::Embedded(lieshees_guard::start(guard_config).await.unwrap())
}

impl TestGuard {
    async fn stop(self) {
        match self {
            Self::Embedded(guard) => guard.shutdown().await.unwrap(),
            #[cfg(unix)]
            Self::Process(mut process) => {
                use std::os::unix::process::ExitStatusExt;
                assert_eq!(process.kill_group().unwrap().signal(), Some(9));
            }
        }
    }
}

#[tokio::test]
async fn committed_events_survive_restart_and_duplicate_replay() {
    exercise_replay(false).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires a prebuilt lieshees-guard executable"]
async fn committed_events_survive_sigkill_and_duplicate_replay() {
    exercise_replay(true).await;
}

async fn exercise_replay(abrupt: bool) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = base_config(dir.path());
    let token_path = dir.path().join("telemetry.token");
    let spool_path = dir.path().join("telemetry-spool.sqlite3");
    std::fs::write(&token_path, TELEMETRY_TOKEN).unwrap();
    config.telemetry_token_path = Some(token_path.clone());
    setup_admin(&config).await;
    let admin_token = create_api_token(&config).await;
    let (upstream_port, upstream) = spawn_echo_upstream("upstream still available".into()).await;
    let (backend, base, resolver) = start_with_mock(config.clone(), Default::default()).await;
    config.bind = backend.local_addr();
    let client = client();
    let domain = create_and_verify_domain(
        &client,
        &base,
        &admin_token,
        &resolver,
        HOST,
        &format!("http://127.0.0.1:{upstream_port}"),
    )
    .await;
    let policy = client
        .post(format!("{base}/api/v1/policies"))
        .bearer_auth(&admin_token)
        .json(&json!({"domain_id": domain["id"], "document": {"mode": "observe"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(policy.status(), 201);
    let policy: Value = policy.json().await.unwrap();
    let response = client
        .post(format!(
            "{base}/api/v1/policies/{}/publish",
            policy["id"].as_str().unwrap()
        ))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if std::fs::read_to_string(&config.snapshot_path)
            .ok()
            .and_then(|text| ValidatedSnapshot::parse(&text).ok())
            .is_some_and(|snapshot| snapshot.version() >= 1)
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "snapshot not published"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    backend.shutdown().await.unwrap();

    let guard_port = free_port();
    let mut status_port = free_port();
    while status_port == guard_port {
        status_port = free_port();
    }
    let guard_config = json!({
        "bind": format!("127.0.0.1:{guard_port}"),
        "status_bind": format!("127.0.0.1:{status_port}"),
        "snapshot_path": config.snapshot_path,
        "snapshot_poll_ms": 50,
        "shutdown_grace_ms": 2000,
        "telemetry_url": format!("{base}/internal/telemetry/events"),
        "telemetry_token_path": token_path,
        "telemetry_spool_path": spool_path,
    });
    let guard_config_path = dir.path().join("guard.json");
    let guard = start_guard(&guard_config, &guard_config_path, abrupt).await;
    let response = client
        .get(format!(
            "http://127.0.0.1:{guard_port}/private-path-marker?private-query-marker=1"
        ))
        .header("host", HOST)
        .header("x-private-marker", "private-header-marker")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), "upstream still available");
    let response = client
        .get(format!(
            "http://127.0.0.1:{guard_port}/private-path-marker-2?private-query-marker=2"
        ))
        .header("host", HOST)
        .header("x-private-marker", "private-header-marker")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let events = pending_events(&spool_path).await;
    let event_ids: Vec<String> = events
        .iter()
        .map(|event| event["id"].as_str().unwrap().to_owned())
        .collect();
    assert_ne!(event_ids[0], event_ids[1]);
    for marker in [
        "private-path-marker",
        "private-query-marker",
        "private-header-marker",
        TELEMETRY_TOKEN,
    ] {
        assert!(
            !json!(events).to_string().contains(marker),
            "private data persisted in spool"
        );
    }
    guard.stop().await;
    assert_eq!(pending_events(&spool_path).await, events);

    let (backend, restarted_base, _) = start_with_mock(config.clone(), resolver).await;
    assert_eq!(restarted_base, base);
    let telemetry_url = format!("{base}/internal/telemetry/events");
    let duplicate = json!({"events": [events[0]]});
    let response = client
        .post(&telemetry_url)
        .header("x-lieshees-telemetry-token", TELEMETRY_TOKEN)
        .json(&duplicate)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.json::<Value>().await.unwrap()["accepted"], 1);

    let guard = start_guard(&guard_config, &guard_config_path, abrupt).await;
    wait_until_drained(&spool_path).await;
    let response = client
        .post(&telemetry_url)
        .header("x-lieshees-telemetry-token", TELEMETRY_TOKEN)
        .json(&duplicate)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.json::<Value>().await.unwrap()["accepted"], 1);
    let conn = raw_conn(&config);
    for event_id in &event_ids {
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM events WHERE id = ?1",
                [event_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }
    let total: i64 = conn
        .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
        .unwrap();
    assert_eq!(total, 2);
    drop(conn);
    let events: Value = client
        .get(format!("{base}/api/v1/events"))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    for marker in [
        "private-path-marker",
        "private-query-marker",
        "private-header-marker",
        TELEMETRY_TOKEN,
    ] {
        assert!(
            !events.to_string().contains(marker),
            "private data stored in backend"
        );
    }
    guard.stop().await;
    backend.shutdown().await.unwrap();
    upstream.abort();
}
