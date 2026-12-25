use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardConfig {
    pub bind: SocketAddr,
    pub status_bind: SocketAddr,
    pub snapshot_path: PathBuf,
    #[serde(default)]
    pub tls: Option<TlsFiles>,
    #[serde(default = "default_max_body_bytes")]
    pub max_body_bytes: usize,
    #[serde(default = "default_max_header_bytes")]
    pub max_header_bytes: usize,
    #[serde(default = "default_max_headers")]
    pub max_headers: usize,
    #[serde(default = "default_max_concurrent_requests")]
    pub max_concurrent_requests: usize,
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,
    #[serde(default = "default_header_read_timeout_ms")]
    pub header_read_timeout_ms: u64,
    #[serde(default = "default_upstream_timeout_ms")]
    pub upstream_timeout_ms: u64,
    #[serde(default = "default_snapshot_poll_ms")]
    pub snapshot_poll_ms: u64,
    #[serde(default = "default_shutdown_grace_ms")]
    pub shutdown_grace_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsFiles {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
}

fn default_max_body_bytes() -> usize {
    1 << 20
}

fn default_max_header_bytes() -> usize {
    16 << 10
}

fn default_max_headers() -> usize {
    100
}

fn default_max_concurrent_requests() -> usize {
    512
}

fn default_max_connections() -> usize {
    2048
}

fn default_header_read_timeout_ms() -> u64 {
    10_000
}

fn default_upstream_timeout_ms() -> u64 {
    15_000
}

fn default_snapshot_poll_ms() -> u64 {
    1_000
}

fn default_shutdown_grace_ms() -> u64 {
    10_000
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

impl GuardConfig {
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)?;
        let config: GuardConfig = serde_json::from_str(&text)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.bind == self.status_bind && self.bind.port() != 0 {
            return Err(ConfigError::Invalid(
                "bind and status_bind must be different".into(),
            ));
        }
        if !(8192..=131_072).contains(&self.max_header_bytes) {
            return Err(ConfigError::Invalid(
                "max_header_bytes must be between 8192 and 131072".into(),
            ));
        }
        if self.max_headers == 0 || self.max_headers > 1024 {
            return Err(ConfigError::Invalid(
                "max_headers must be between 1 and 1024".into(),
            ));
        }
        if self.max_body_bytes == 0 || self.max_body_bytes > 64 << 20 {
            return Err(ConfigError::Invalid(
                "max_body_bytes must be between 1 and 67108864".into(),
            ));
        }
        if self.max_concurrent_requests == 0 {
            return Err(ConfigError::Invalid(
                "max_concurrent_requests must be > 0".into(),
            ));
        }
        if self.max_connections == 0 {
            return Err(ConfigError::Invalid("max_connections must be > 0".into()));
        }
        if self.header_read_timeout_ms == 0
            || self.upstream_timeout_ms == 0
            || self.shutdown_grace_ms == 0
        {
            return Err(ConfigError::Invalid("timeouts must be > 0".into()));
        }
        if self.snapshot_poll_ms < 10 {
            return Err(ConfigError::Invalid(
                "snapshot_poll_ms must be >= 10".into(),
            ));
        }
        if let Some(tls) = &self.tls {
            if tls.cert_path.as_os_str().is_empty() || tls.key_path.as_os_str().is_empty() {
                return Err(ConfigError::Invalid(
                    "tls cert_path and key_path must be set".into(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_config() -> GuardConfig {
        GuardConfig {
            bind: "127.0.0.1:8080".parse().unwrap(),
            status_bind: "127.0.0.1:9090".parse().unwrap(),
            snapshot_path: PathBuf::from("snapshot.json"),
            tls: None,
            max_body_bytes: default_max_body_bytes(),
            max_header_bytes: default_max_header_bytes(),
            max_headers: default_max_headers(),
            max_concurrent_requests: default_max_concurrent_requests(),
            max_connections: default_max_connections(),
            header_read_timeout_ms: default_header_read_timeout_ms(),
            upstream_timeout_ms: default_upstream_timeout_ms(),
            snapshot_poll_ms: default_snapshot_poll_ms(),
            shutdown_grace_ms: default_shutdown_grace_ms(),
        }
    }

    #[test]
    fn accepts_defaults() {
        valid_config().validate().unwrap();
    }

    #[test]
    fn rejects_unsafe_limits() {
        let mut c = valid_config();
        c.max_body_bytes = 0;
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.max_header_bytes = 1024;
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.max_headers = 0;
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.max_concurrent_requests = 0;
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.bind = c.status_bind;
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.snapshot_poll_ms = 1;
        assert!(c.validate().is_err());
    }
}
