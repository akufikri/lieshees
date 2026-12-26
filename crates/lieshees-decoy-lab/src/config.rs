use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecoyLabConfig {
    pub bind: SocketAddr,
    pub hostname: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default = "default_session_ttl_secs")]
    pub session_ttl_secs: u64,
    #[serde(default = "default_max_sessions")]
    pub max_sessions: usize,
    #[serde(default = "default_max_requests_per_session")]
    pub max_requests_per_session: usize,
    #[serde(default = "default_max_concurrent_requests")]
    pub max_concurrent_requests: usize,
    #[serde(default = "default_max_body_bytes")]
    pub max_body_bytes: usize,
    #[serde(default = "default_request_timeout_ms")]
    pub request_timeout_ms: u64,
    #[serde(default)]
    pub telemetry: Option<TelemetryConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TelemetryConfig {
    pub url: String,
    pub token_path: PathBuf,
}

fn default_enabled() -> bool {
    true
}

fn default_session_ttl_secs() -> u64 {
    60
}

fn default_max_sessions() -> usize {
    8
}

fn default_max_requests_per_session() -> usize {
    16
}

fn default_max_concurrent_requests() -> usize {
    4
}

fn default_max_body_bytes() -> usize {
    8192
}

fn default_request_timeout_ms() -> u64 {
    2000
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid config JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}

impl DecoyLabConfig {
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)?;
        let config: Self = serde_json::from_str(&text)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if !self.bind.ip().is_loopback() {
            return Err(ConfigError::Invalid(
                "bind must be a loopback address".into(),
            ));
        }
        if lieshees_core::canonical_hostname(&self.hostname)
            .ok()
            .as_deref()
            != Some(self.hostname.as_str())
        {
            return Err(ConfigError::Invalid(
                "hostname must be a canonical lowercase hostname".into(),
            ));
        }
        if !self.hostname.ends_with(".test") || self.hostname == ".test" {
            return Err(ConfigError::Invalid(
                "hostname must use the reserved .test suffix".into(),
            ));
        }
        if !(1..=300).contains(&self.session_ttl_secs) {
            return Err(ConfigError::Invalid(
                "session_ttl_secs must be between 1 and 300".into(),
            ));
        }
        if !(1..=64).contains(&self.max_sessions) {
            return Err(ConfigError::Invalid(
                "max_sessions must be between 1 and 64".into(),
            ));
        }
        if !(1..=128).contains(&self.max_requests_per_session) {
            return Err(ConfigError::Invalid(
                "max_requests_per_session must be between 1 and 128".into(),
            ));
        }
        if !(1..=32).contains(&self.max_concurrent_requests) {
            return Err(ConfigError::Invalid(
                "max_concurrent_requests must be between 1 and 32".into(),
            ));
        }
        if !(1..=65536).contains(&self.max_body_bytes) {
            return Err(ConfigError::Invalid(
                "max_body_bytes must be between 1 and 65536".into(),
            ));
        }
        if !(50..=10000).contains(&self.request_timeout_ms) {
            return Err(ConfigError::Invalid(
                "request_timeout_ms must be between 50 and 10000".into(),
            ));
        }
        if let Some(telemetry) = &self.telemetry {
            if telemetry.token_path.as_os_str().is_empty() {
                return Err(ConfigError::Invalid(
                    "telemetry.token_path must not be empty".into(),
                ));
            }
            validate_telemetry_url(&telemetry.url)?;
        }
        Ok(())
    }
}

fn validate_telemetry_url(url: &str) -> Result<(), ConfigError> {
    let uri: http::Uri = url
        .parse()
        .map_err(|_| ConfigError::Invalid("invalid telemetry.url".into()))?;
    let host = uri.host().and_then(|value| {
        value
            .trim_matches(&['[', ']'][..])
            .parse::<std::net::IpAddr>()
            .ok()
    });
    if uri.scheme_str() != Some("http")
        || !host.is_some_and(|ip| ip.is_loopback())
        || uri.authority().is_none_or(|a| a.as_str().contains('@'))
        || uri.path_and_query().map(|p| p.as_str()) != Some("/internal/telemetry/events")
    {
        return Err(ConfigError::Invalid(
            "telemetry.url must be an HTTP loopback IP URL ending in /internal/telemetry/events"
                .into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> DecoyLabConfig {
        DecoyLabConfig {
            bind: "127.0.0.1:18090".parse().unwrap(),
            hostname: "decoy.test".into(),
            enabled: true,
            session_ttl_secs: 60,
            max_sessions: 8,
            max_requests_per_session: 16,
            max_concurrent_requests: 4,
            max_body_bytes: 8192,
            request_timeout_ms: 2000,
            telemetry: None,
        }
    }

    #[test]
    fn accepts_bounded_loopback_test_configuration() {
        valid().validate().unwrap();
    }

    #[test]
    fn rejects_production_hosts_non_loopback_binds_and_unbounded_limits() {
        for bad_host in ["example.com", "DECOY.test", "localhost", "decoy.example"] {
            let mut c = valid();
            c.hostname = bad_host.into();
            assert!(c.validate().is_err(), "host {bad_host}");
        }
        for bad_bind in ["0.0.0.0:18090", "192.0.2.1:18090"] {
            let mut c = valid();
            c.bind = bad_bind.parse().unwrap();
            assert!(c.validate().is_err(), "bind {bad_bind}");
        }
        let mut c = valid();
        c.max_sessions = 65;
        assert!(c.validate().is_err());
        let mut c = valid();
        c.session_ttl_secs = 0;
        assert!(c.validate().is_err());
        let mut c = valid();
        c.max_body_bytes = 65537;
        assert!(c.validate().is_err());
    }

    #[test]
    fn telemetry_must_be_loopback_and_end_at_the_existing_receiver() {
        let mut c = valid();
        c.telemetry = Some(TelemetryConfig {
            url: "http://127.0.0.1:8081/internal/telemetry/events".into(),
            token_path: "token".into(),
        });
        c.validate().unwrap();
        for bad in [
            "https://127.0.0.1:8081/internal/telemetry/events",
            "http://192.0.2.10:8081/internal/telemetry/events",
            "http://127.0.0.1:8081/internal/telemetry/other",
            "http://user@127.0.0.1:8081/internal/telemetry/events",
        ] {
            c.telemetry.as_mut().unwrap().url = bad.into();
            assert!(c.validate().is_err(), "url {bad}");
        }
    }
}
