use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::Duration;

use bytes::Bytes;
use http::{HeaderValue, Request, Uri};
use http_body_util::{BodyExt, Full, Limited};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::{connect::HttpConnector, Client};
use serde::Serialize;
use tokio::sync::{mpsc, watch};

const CAPACITY: usize = 1024;
const BATCH: usize = 32;
type ClientType = Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

#[derive(Serialize)]
pub(crate) struct Event {
    pub id: String,
    pub occurred_at: String,
    pub hostname: String,
    pub method: &'static str,
    pub route_label: &'static str,
    pub status_class: Option<u16>,
    pub duration_ms: Option<u64>,
    pub outcome: &'static str,
    pub snapshot_version: u64,
}

#[derive(Default)]
pub(crate) struct Metrics {
    pub matched: AtomicU64,
    pub lost: AtomicU64,
    pub accepted: AtomicU64,
    pub unknown: AtomicU64,
}

pub(crate) struct Telemetry {
    tx: mpsc::Sender<Event>,
    pub metrics: Arc<Metrics>,
}

impl Telemetry {
    pub fn enqueue(&self, event: Event) {
        if self.tx.try_send(event).is_err() {
            self.metrics.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
    pub fn queued(&self) -> usize {
        CAPACITY - self.tx.capacity()
    }
}

pub(crate) fn setup(
    url: &str,
    path: &std::path::Path,
) -> Result<(Telemetry, Sender), &'static str> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "cannot open telemetry token")?;
    let mut bytes = Vec::new();
    file.take(258)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read telemetry token")?;
    let token = std::str::from_utf8(&bytes)
        .map_err(|_| "invalid telemetry token")?
        .trim();
    if !(32..=256).contains(&token.len()) || !token.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err("invalid telemetry token");
    }
    let token = HeaderValue::from_str(token).map_err(|_| "invalid telemetry token")?;
    let uri = url.parse().map_err(|_| "invalid telemetry URL")?;
    let (tx, rx) = mpsc::channel(CAPACITY);
    let metrics = Arc::new(Metrics::default());
    Ok((
        Telemetry {
            tx,
            metrics: metrics.clone(),
        },
        Sender {
            rx,
            metrics,
            token,
            uri,
        },
    ))
}

pub(crate) struct Sender {
    rx: mpsc::Receiver<Event>,
    metrics: Arc<Metrics>,
    token: HeaderValue,
    uri: Uri,
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.rx.close();
        self.metrics
            .lost
            .fetch_add(self.rx.len() as u64, Ordering::Relaxed);
    }
}

struct InFlight {
    metrics: Arc<Metrics>,
    count: u64,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.metrics
            .unknown
            .fetch_add(self.count, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn event() -> Event {
        Event {
            id: uuid::Uuid::new_v4().to_string(),
            occurred_at: "2026-12-26T00:00:00Z".into(),
            hostname: "example.com".into(),
            method: "GET",
            route_label: "other",
            status_class: Some(2),
            duration_ms: None,
            outcome: "upstream",
            snapshot_version: 1,
        }
    }

    fn configured(url: &str) -> (Telemetry, Sender) {
        let path =
            std::env::temp_dir().join(format!("lieshees-telemetry-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, "01234567890123456789012345678901").unwrap();
        let result = setup(url, &path).unwrap();
        std::fs::remove_file(path).unwrap();
        result
    }

    #[test]
    fn full_queue_drops_without_blocking_and_event_has_only_safe_fields() {
        let (telemetry, _sender) = configured("http://127.0.0.1:1/internal/telemetry/events");
        for _ in 0..=CAPACITY {
            telemetry.enqueue(event());
        }
        assert_eq!(telemetry.queued(), CAPACITY);
        assert_eq!(telemetry.metrics.lost.load(Ordering::Relaxed), 1);
        let value = serde_json::to_value(event()).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), 9);
        for key in [
            "path",
            "query",
            "headers",
            "cookie",
            "ip",
            "body",
            "user_agent",
        ] {
            assert!(!object.contains_key(key));
        }
        assert!(value["duration_ms"].is_null());
    }

    #[tokio::test]
    async fn retries_reuse_ids_and_acknowledge_once() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/internal/telemetry/events",
            listener.local_addr().unwrap()
        );
        let (telemetry, sender) = configured(&url);
        let server = tokio::spawn(async move {
            let mut bodies = Vec::new();
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut data = Vec::new();
                let mut buf = [0; 4096];
                loop {
                    let n = stream.read(&mut buf).await.unwrap();
                    assert_ne!(n, 0);
                    data.extend_from_slice(&buf[..n]);
                    if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&data[..end]);
                        let length: usize = head
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse().unwrap())
                            })
                            .unwrap();
                        if data.len() >= end + 4 + length {
                            bodies.push(data[end + 4..end + 4 + length].to_vec());
                            break;
                        }
                    }
                }
                let response = if attempt == 0 {
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"accepted\":1}"
                };
                stream.write_all(response.as_bytes()).await.unwrap();
            }
            bodies
        });
        let (shutdown, rx) = watch::channel(false);
        let task = tokio::spawn(sender.run(crate::server::build_http_client().unwrap(), rx));
        telemetry.enqueue(event());
        let bodies = server.await.unwrap();
        assert_eq!(bodies[0], bodies[1]);
        for _ in 0..100 {
            if telemetry.metrics.accepted.load(Ordering::Relaxed) == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
        shutdown.send(true).unwrap();
        task.await.unwrap();
        assert_eq!(telemetry.metrics.accepted.load(Ordering::Relaxed), 1);
        assert_eq!(telemetry.metrics.unknown.load(Ordering::Relaxed), 0);
    }
}

impl Sender {
    pub async fn run(mut self, client: ClientType, mut shutdown: watch::Receiver<bool>) {
        loop {
            let first = tokio::select! {
                biased;
                _ = shutdown.changed() => { self.rx.close(); self.rx.recv().await },
                event = self.rx.recv() => event,
            };
            let Some(first) = first else { break };
            let mut events = vec![first];
            while events.len() < BATCH {
                match self.rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(_) => break,
                }
            }
            let count = events.len() as u64;
            let mut inflight = InFlight {
                metrics: self.metrics.clone(),
                count: 0,
            };
            let body = match serde_json::to_vec(&serde_json::json!({"events": events})) {
                Ok(body) => Bytes::from(body),
                Err(_) => {
                    self.metrics.lost.fetch_add(count, Ordering::Relaxed);
                    continue;
                }
            };
            let mut ambiguous = false;
            let mut resolved = false;
            inflight.count = count;
            for attempt in 0..3 {
                let request = Request::post(self.uri.clone())
                    .header("content-type", "application/json")
                    .header("x-lieshees-telemetry-token", self.token.clone())
                    .body(Full::new(body.clone()))
                    .expect("validated telemetry request");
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
                match result {
                    Ok(Ok((status, body))) if status == http::StatusCode::OK => {
                        if serde_json::from_slice::<serde_json::Value>(&body)
                            .ok()
                            .and_then(|v| v.get("accepted").and_then(|n| n.as_u64()))
                            == Some(count)
                        {
                            self.metrics.accepted.fetch_add(count, Ordering::Relaxed);
                        } else {
                            self.metrics.unknown.fetch_add(count, Ordering::Relaxed);
                        }
                        resolved = true;
                        break;
                    }
                    Ok(Ok((status, _))) if status.is_client_error() => {
                        if ambiguous {
                            self.metrics.unknown.fetch_add(count, Ordering::Relaxed);
                        } else {
                            self.metrics.lost.fetch_add(count, Ordering::Relaxed);
                        }
                        resolved = true;
                        break;
                    }
                    _ => ambiguous = true,
                }
                if attempt < 2 {
                    tokio::time::sleep(Duration::from_millis(100 * (attempt + 1))).await;
                }
            }
            if !resolved {
                self.metrics.unknown.fetch_add(count, Ordering::Relaxed);
            }
            inflight.count = 0;
        }
    }
}
