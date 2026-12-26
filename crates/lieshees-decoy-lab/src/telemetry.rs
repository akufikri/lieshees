use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use http::HeaderValue;
use serde::Serialize;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::sync::mpsc;

use crate::config::TelemetryConfig;

const CAPACITY: usize = 64;
const BATCH: usize = 32;

#[derive(Clone)]
pub struct TelemetryHandle {
    tx: mpsc::Sender<Event>,
    dropped: Arc<AtomicU64>,
}

impl TelemetryHandle {
    pub fn record(&self, hostname: &str, outcome: &'static str) {
        let occurred_at = match OffsetDateTime::now_utc().format(&Rfc3339) {
            Ok(value) => value,
            Err(_) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        let event = Event {
            id: uuid::Uuid::new_v4().to_string(),
            occurred_at,
            hostname: hostname.to_owned(),
            method: "OTHER",
            route_label: "other",
            status_class: None,
            duration_ms: None,
            outcome,
            snapshot_version: 0,
        };
        if self.tx.try_send(event).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

#[derive(Serialize)]
struct Event {
    id: String,
    occurred_at: String,
    hostname: String,
    method: &'static str,
    route_label: &'static str,
    status_class: Option<u8>,
    duration_ms: Option<u64>,
    outcome: &'static str,
    snapshot_version: u64,
}

pub fn start(
    config: &TelemetryConfig,
) -> Result<(TelemetryHandle, tokio::task::JoinHandle<()>), String> {
    let file = std::fs::File::open(&config.token_path)
        .map_err(|_| "cannot open telemetry token file".to_owned())?;
    let mut bytes = Vec::new();
    file.take(258)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read telemetry token".to_owned())?;
    let token = std::str::from_utf8(&bytes)
        .map_err(|_| "invalid telemetry token".to_owned())?
        .trim();
    if !(32..=256).contains(&token.len()) || !token.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err("invalid telemetry token".into());
    }
    let token = HeaderValue::from_str(token).map_err(|_| "invalid telemetry token".to_owned())?;
    let url = reqwest::Url::parse(&config.url).map_err(|_| "invalid telemetry URL".to_owned())?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "cannot initialize telemetry sender".to_owned())?;
    let (tx, mut rx) = mpsc::channel::<Event>(CAPACITY);
    let dropped = Arc::new(AtomicU64::new(0));
    let handle = TelemetryHandle {
        tx,
        dropped: dropped.clone(),
    };
    let task = tokio::spawn(async move {
        while let Some(first) = rx.recv().await {
            let mut events = Vec::with_capacity(BATCH);
            events.push(first);
            while events.len() < BATCH {
                match rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(
                        mpsc::error::TryRecvError::Empty | mpsc::error::TryRecvError::Disconnected,
                    ) => {
                        break;
                    }
                }
            }
            let result = client
                .post(url.clone())
                .header("x-lieshees-telemetry-token", token.clone())
                .json(&serde_json::json!({ "events": events }))
                .send()
                .await;
            match result {
                Ok(response) if response.status().is_success() => {}
                Ok(_) | Err(_) => {
                    // The lab keeps serving synthetic content when telemetry is down.
                    dropped.fetch_add(events.len() as u64, Ordering::Relaxed);
                }
            }
        }
    });
    Ok((handle, task))
}
