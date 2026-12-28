use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use http::HeaderValue;
use lieshees_core::inspection::{InspectionConfig, InspectionSourceMode};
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
    #[serde(default)]
    pub challenge_backend_url: Option<String>,
    #[serde(default)]
    pub challenge_frame_ancestors: Vec<String>,
    #[serde(default)]
    pub telemetry_url: Option<String>,
    #[serde(default)]
    pub telemetry_token_path: Option<PathBuf>,
    #[serde(default)]
    pub telemetry_spool_path: Option<PathBuf>,
    #[serde(default)]
    pub security_headers: SecurityHeadersConfig,
    #[serde(default)]
    pub inspection: InspectionConfig,
    #[serde(default)]
    pub inspection_pseudonym_key_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecurityHeadersConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub hsts_max_age_secs: u64,
    #[serde(default)]
    pub hsts_include_subdomains: bool,
    #[serde(default)]
    pub permissions_policy: Option<String>,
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
        if let Some(origin) = &self.challenge_backend_url {
            let normalized = lieshees_core::validate_upstream(origin)
                .map_err(|e| ConfigError::Invalid(format!("invalid challenge_backend_url: {e}")))?;
            if &normalized != origin {
                return Err(ConfigError::Invalid(
                    "challenge_backend_url must be a clean http(s) origin".into(),
                ));
            }
        }
        if self
            .telemetry_spool_path
            .as_ref()
            .is_some_and(|p| p.as_os_str().is_empty())
            || (self.telemetry_spool_path.is_some() && self.telemetry_url.is_none())
        {
            return Err(ConfigError::Invalid(
                "telemetry_spool_path requires telemetry configuration and a nonempty path".into(),
            ));
        }
        match (&self.telemetry_url, &self.telemetry_token_path) {
            (None, None) => {}
            (Some(url), Some(path)) if !path.as_os_str().is_empty() => {
                let uri: http::Uri = url
                    .parse()
                    .map_err(|_| ConfigError::Invalid("invalid telemetry_url".into()))?;
                let host = uri.host().and_then(|h| {
                    h.trim_matches(&['[', ']'][..])
                        .parse::<std::net::IpAddr>()
                        .ok()
                });
                if uri.scheme_str() != Some("http")
                    || !host.is_some_and(|ip| ip.is_loopback())
                    || uri.authority().is_none_or(|a| a.as_str().contains('@'))
                    || uri.path_and_query().map(|p| p.as_str())
                        != Some("/internal/telemetry/events")
                {
                    return Err(ConfigError::Invalid("telemetry_url must be an HTTP loopback IP URL ending in /internal/telemetry/events".into()));
                }
            }
            _ => {
                return Err(ConfigError::Invalid(
                    "telemetry_url and telemetry_token_path must both be set".into(),
                ))
            }
        }
        if self.challenge_frame_ancestors.len() > 16 {
            return Err(ConfigError::Invalid(
                "challenge_frame_ancestors must contain at most 16 origins".into(),
            ));
        }
        for ancestor in &self.challenge_frame_ancestors {
            let normalized = lieshees_core::validate_upstream(ancestor).map_err(|e| {
                ConfigError::Invalid(format!("invalid challenge_frame_ancestors entry: {e}"))
            })?;
            if &normalized != ancestor {
                return Err(ConfigError::Invalid(
                    "challenge_frame_ancestors entries must be clean origins".into(),
                ));
            }
        }
        if self.security_headers.hsts_max_age_secs > 63_072_000 {
            return Err(ConfigError::Invalid(
                "security_headers.hsts_max_age_secs must be between 0 and 63072000".into(),
            ));
        }
        if self.security_headers.hsts_include_subdomains
            && self.security_headers.hsts_max_age_secs == 0
        {
            return Err(ConfigError::Invalid(
                "security_headers.hsts_include_subdomains requires hsts_max_age_secs > 0".into(),
            ));
        }
        if let Some(policy) = &self.security_headers.permissions_policy {
            if policy.is_empty() || policy.len() > 512 {
                return Err(ConfigError::Invalid(
                    "security_headers.permissions_policy must be 1..=512 characters".into(),
                ));
            }
            HeaderValue::from_str(policy).map_err(|_| {
                ConfigError::Invalid(
                    "security_headers.permissions_policy must be a valid header value".into(),
                )
            })?;
        }
        if let Some(tls) = &self.tls {
            if tls.cert_path.as_os_str().is_empty() || tls.key_path.as_os_str().is_empty() {
                return Err(ConfigError::Invalid(
                    "tls cert_path and key_path must be set".into(),
                ));
            }
        }
        self.inspection
            .validate()
            .map_err(|e| ConfigError::Invalid(format!("inspection: {e}")))?;
        if self.inspection.enabled
            && self.inspection.source_mode == InspectionSourceMode::Pseudonymous
            && self
                .inspection_pseudonym_key_path
                .as_ref()
                .is_none_or(|path| path.as_os_str().is_empty())
        {
            return Err(ConfigError::Invalid(
                "inspection_pseudonym_key_path is required when inspection is enabled".into(),
            ));
        }
        if self
            .inspection_pseudonym_key_path
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            return Err(ConfigError::Invalid(
                "inspection_pseudonym_key_path must not be empty when configured".into(),
            ));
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
            challenge_backend_url: None,
            challenge_frame_ancestors: Vec::new(),
            telemetry_url: None,
            telemetry_token_path: None,
            telemetry_spool_path: None,
            security_headers: SecurityHeadersConfig::default(),
            inspection: InspectionConfig::default(),
            inspection_pseudonym_key_path: None,
        }
    }

    #[test]
    fn accepts_defaults() {
        valid_config().validate().unwrap();
    }

    #[test]
    fn validates_security_header_bounds() {
        let mut c = valid_config();
        c.security_headers = SecurityHeadersConfig {
            enabled: true,
            hsts_max_age_secs: 31_536_000,
            hsts_include_subdomains: true,
            permissions_policy: Some("camera=(), microphone=()".into()),
        };
        c.validate().unwrap();

        c.security_headers.hsts_max_age_secs = 63_072_001;
        assert!(c.validate().is_err());

        c.security_headers.hsts_max_age_secs = 0;
        assert!(c.validate().is_err());

        c.security_headers.hsts_include_subdomains = false;
        c.security_headers.permissions_policy = Some("bad\nvalue".into());
        assert!(c.validate().is_err());
        c.security_headers.permissions_policy = Some(String::new());
        assert!(c.validate().is_err());
    }

    #[test]
    fn telemetry_is_opt_in_and_only_accepts_loopback_literal() {
        let mut c = valid_config();
        c.validate().unwrap();
        c.telemetry_url = Some("http://127.0.0.1:8081/internal/telemetry/events".into());
        assert!(c.validate().is_err());
        c.telemetry_token_path = Some(PathBuf::from("token"));
        c.validate().unwrap();
        for url in [
            "http://localhost:8081/internal/telemetry/events",
            "http://192.0.2.1:8081/internal/telemetry/events",
            "http://127.0.0.1:8081/internal/telemetry/events?secret=x",
            "http://user@127.0.0.1:8081/internal/telemetry/events",
        ] {
            c.telemetry_url = Some(url.into());
            assert!(c.validate().is_err(), "{url}");
        }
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

        let mut c = valid_config();
        c.challenge_backend_url = Some("ftp://127.0.0.1:8081".into());
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.challenge_backend_url = Some("http://127.0.0.1:8081/path".into());
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.challenge_frame_ancestors = vec!["https://example.test".into()];
        c.validate().unwrap();
        c.challenge_frame_ancestors = vec!["javascript:alert(1)".into()];
        assert!(c.validate().is_err());

        let mut c = valid_config();
        c.inspection.enabled = true;
        c.inspection.source_mode = InspectionSourceMode::Pseudonymous;
        c.inspection.pseudonym_key_id = Some("insp-v1".into());
        c.inspection.retention.days = Some(30);
        c.inspection.geoip.city_db_path = Some(PathBuf::from("/tmp/city.mmdb"));
        c.inspection.geoip.asn_db_path = Some(PathBuf::from("/tmp/asn.mmdb"));
        assert!(c.validate().is_err());
        c.inspection_pseudonym_key_path = Some(PathBuf::from("/tmp/inspection.key"));
        c.validate().unwrap();
        c.inspection.geoip.max_age_days = 0;
        assert!(c.validate().is_err());
        c.inspection.geoip.max_age_days = 45;
        c.inspection_pseudonym_key_path = Some(PathBuf::new());
        assert!(c.validate().is_err());
    }
}
