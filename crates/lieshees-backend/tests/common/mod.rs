#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use lieshees_backend::{AdminCreated, BackendConfig, RunningBackend, TxtResolver};
use rusqlite::Connection;
use serde_json::Value;

pub static PASSWORD: LazyLock<String> = LazyLock::new(|| format!("test-{}", uuid::Uuid::new_v4()));

pub struct MockResolver {
    records: Mutex<HashMap<String, Vec<String>>>,
}

impl Default for MockResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl MockResolver {
    pub fn new() -> Self {
        Self {
            records: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_for_host(&self, host: &str, value: &str) {
        let name = format!("_lieshees-verify.{host}");
        self.records
            .lock()
            .unwrap()
            .insert(name, vec![value.to_owned()]);
    }

    pub fn set(&self, name: &str, values: &[&str]) {
        self.records.lock().unwrap().insert(
            name.to_owned(),
            values.iter().map(|v| (*v).to_owned()).collect(),
        );
    }

    pub fn clear(&self) {
        self.records.lock().unwrap().clear();
    }
}

#[async_trait]
impl TxtResolver for MockResolver {
    async fn lookup_txt(&self, name: &str) -> Result<Vec<String>, String> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .get(name)
            .cloned()
            .unwrap_or_default())
    }
}

pub fn write_master_key(path: &Path) {
    let mut key = [0u8; 32];
    getrandom::getrandom(&mut key).unwrap();
    std::fs::write(path, key).unwrap();
}

pub fn base_config(dir: &Path) -> BackendConfig {
    let config = BackendConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        db_path: dir.join("backend.sqlite3"),
        snapshot_path: dir.join("snapshot.json"),
        master_key_path: dir.join("master.key"),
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
    };
    write_master_key(&config.master_key_path);
    config
}

pub async fn start_with_mock(
    config: BackendConfig,
    resolver: Arc<MockResolver>,
) -> (RunningBackend, String, Arc<MockResolver>) {
    let backend = lieshees_backend::start_with_resolver(config, resolver.clone())
        .await
        .expect("backend starts");
    let base = format!("http://{}", backend.local_addr());
    (backend, base, resolver)
}

pub async fn setup_admin(config: &BackendConfig) -> AdminCreated {
    lieshees_backend::create_admin(config, "admin", PASSWORD.as_str())
        .await
        .expect("admin created")
}

pub async fn create_api_token(config: &BackendConfig) -> String {
    lieshees_backend::create_token(config, "admin", "test-token", None)
        .await
        .expect("token created")
        .token
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

pub fn current_code(secret_base32: &str) -> String {
    lieshees_backend::current_totp_code(secret_base32, unix_now()).unwrap()
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
}

pub fn cookie_pair(response: &reqwest::Response) -> String {
    let raw = response
        .headers()
        .get("set-cookie")
        .expect("Set-Cookie header")
        .to_str()
        .unwrap();
    raw.split(';').next().unwrap().to_owned()
}

pub fn raw_set_cookie(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("set-cookie")
        .expect("Set-Cookie header")
        .to_str()
        .unwrap()
        .to_owned()
}

pub struct Session {
    pub cookie: String,
    pub csrf: String,
}

pub async fn login_totp(client: &reqwest::Client, base: &str, admin: &AdminCreated) -> Session {
    let response = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&serde_json::json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "totp_code": current_code(&admin.totp_secret_base32),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200, "login should succeed");
    let cookie = cookie_pair(&response);
    let body: Value = response.json().await.unwrap();
    Session {
        cookie,
        csrf: body["csrf_token"].as_str().unwrap().to_owned(),
    }
}

pub async fn login_recovery(
    client: &reqwest::Client,
    base: &str,
    admin: &AdminCreated,
    code: &str,
) -> reqwest::Response {
    client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&serde_json::json!({
            "username": admin.username,
            "password": PASSWORD.as_str(),
            "recovery_code": code,
        }))
        .send()
        .await
        .unwrap()
}

pub async fn create_domain(
    client: &reqwest::Client,
    base: &str,
    bearer: &str,
    hostname: &str,
    upstream: &str,
) -> Value {
    let response = client
        .post(format!("{base}/api/v1/domains"))
        .bearer_auth(bearer)
        .json(&serde_json::json!({"hostname": hostname, "upstream": upstream}))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body: Value = response.json().await.unwrap();
    assert_eq!(status, 201, "create domain failed: {body}");
    body
}

pub async fn create_and_verify_domain(
    client: &reqwest::Client,
    base: &str,
    bearer: &str,
    resolver: &MockResolver,
    hostname: &str,
    upstream: &str,
) -> Value {
    let domain = create_domain(client, base, bearer, hostname, upstream).await;
    let token = domain["verification"]["value"].as_str().unwrap().to_owned();
    resolver.set_for_host(hostname, &token);
    let response = client
        .post(format!(
            "{base}/api/v1/domains/{}/verify",
            domain["id"].as_str().unwrap()
        ))
        .bearer_auth(bearer)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let verified: Value = response.json().await.unwrap();
    assert_eq!(status, 200, "verify failed: {verified}");
    verified
}

pub fn raw_conn(config: &BackendConfig) -> Connection {
    let conn = Connection::open(&config.db_path).unwrap();
    conn.busy_timeout(Duration::from_secs(5)).unwrap();
    conn
}

pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

pub async fn spawn_echo_upstream(body: String) -> (u16, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        loop {
            let (mut stream, _) = match listener.accept().await {
                Ok(pair) => pair,
                Err(_) => break,
            };
            let body = body.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    match stream.read(&mut tmp).await {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (port, handle)
}

pub async fn raw_http_get(port: u16, host: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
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
