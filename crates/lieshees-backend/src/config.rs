use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use lieshees_core::challenge::ChallengeExemptions;
use lieshees_core::inspection::InspectionConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BackendConfig {
    #[serde(default = "default_bind")]
    pub bind: SocketAddr,
    pub db_path: PathBuf,
    pub snapshot_path: PathBuf,
    pub master_key_path: PathBuf,
    #[serde(default)]
    pub telemetry_token_path: Option<PathBuf>,
    #[serde(default = "default_master_key_id")]
    pub master_key_id: String,
    #[serde(default = "default_snapshot_ttl_secs")]
    pub snapshot_ttl_secs: u64,
    #[serde(default = "default_snapshot_refresh_secs")]
    pub snapshot_refresh_secs: u64,
    #[serde(default = "default_session_ttl_secs")]
    pub session_ttl_secs: u64,
    #[serde(default = "default_argon2_memory_kib")]
    pub argon2_memory_kib: u32,
    #[serde(default = "default_argon2_iterations")]
    pub argon2_iterations: u32,
    #[serde(default = "default_argon2_parallelism")]
    pub argon2_parallelism: u32,
    #[serde(default = "default_login_max_failures")]
    pub login_max_failures: u32,
    #[serde(default = "default_login_window_secs")]
    pub login_window_secs: u64,
    #[serde(default = "default_secure_cookies")]
    pub secure_cookies: bool,
    #[serde(default)]
    pub static_dir: Option<PathBuf>,
    #[serde(default = "default_challenge_ttl_secs")]
    pub challenge_ttl_secs: u64,
    #[serde(default = "default_clearance_ttl_secs")]
    pub clearance_ttl_secs: u64,
    #[serde(default = "default_challenge_max_moves")]
    pub challenge_max_moves: u64,
    #[serde(default = "default_challenge_max_invalid_attempts")]
    pub challenge_max_invalid_attempts: u32,
    #[serde(default = "default_challenge_issue_per_session")]
    pub challenge_issue_per_session: u32,
    #[serde(default = "default_challenge_issue_per_ip")]
    pub challenge_issue_per_ip: u32,
    #[serde(default = "default_challenge_issue_window_secs")]
    pub challenge_issue_window_secs: u64,
    #[serde(default = "default_challenge_cleanup_interval_secs")]
    pub challenge_cleanup_interval_secs: u64,
    #[serde(default)]
    pub challenge_exemptions: ChallengeExemptions,
    #[serde(default)]
    pub inspection: InspectionConfig,
}

fn default_challenge_ttl_secs() -> u64 {
    300
}

fn default_clearance_ttl_secs() -> u64 {
    90
}

fn default_challenge_max_moves() -> u64 {
    60
}

fn default_challenge_max_invalid_attempts() -> u32 {
    5
}

fn default_challenge_issue_per_session() -> u32 {
    10
}

fn default_challenge_issue_per_ip() -> u32 {
    30
}

fn default_challenge_issue_window_secs() -> u64 {
    60
}

fn default_challenge_cleanup_interval_secs() -> u64 {
    60
}

fn default_bind() -> SocketAddr {
    "127.0.0.1:8081".parse().expect("valid default bind")
}

fn default_master_key_id() -> String {
    "k1".to_owned()
}

fn default_snapshot_ttl_secs() -> u64 {
    600
}

fn default_snapshot_refresh_secs() -> u64 {
    60
}

fn default_session_ttl_secs() -> u64 {
    43_200
}

fn default_argon2_memory_kib() -> u32 {
    65_536
}

fn default_argon2_iterations() -> u32 {
    3
}

fn default_argon2_parallelism() -> u32 {
    1
}

fn default_login_max_failures() -> u32 {
    5
}

fn default_login_window_secs() -> u64 {
    900
}

fn default_secure_cookies() -> bool {
    true
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to read config: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid config JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}

impl BackendConfig {
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)?;
        let config: BackendConfig = serde_json::from_str(&text)?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let ip = self.bind.ip();
        let is_private = match ip {
            std::net::IpAddr::V4(v4) => v4.is_private(),
            std::net::IpAddr::V6(_) => false,
        };
        if !(ip.is_loopback() || is_private) {
            return Err(ConfigError::Invalid(
                "bind must be a loopback or private address".into(),
            ));
        }
        if self.telemetry_token_path.is_some() && !ip.is_loopback() {
            return Err(ConfigError::Invalid(
                "telemetry requires a loopback bind".into(),
            ));
        }
        if self.db_path.as_os_str().is_empty()
            || self.snapshot_path.as_os_str().is_empty()
            || self.master_key_path.as_os_str().is_empty()
        {
            return Err(ConfigError::Invalid(
                "db_path, snapshot_path and master_key_path must not be empty".into(),
            ));
        }
        if self.db_path == self.snapshot_path {
            return Err(ConfigError::Invalid(
                "db_path and snapshot_path must be different".into(),
            ));
        }
        validate_key_id(&self.master_key_id)?;
        if !(1..=86_400).contains(&self.snapshot_ttl_secs) {
            return Err(ConfigError::Invalid(
                "snapshot_ttl_secs must be between 1 and 86400".into(),
            ));
        }
        if self.snapshot_refresh_secs == 0 || self.snapshot_refresh_secs >= self.snapshot_ttl_secs {
            return Err(ConfigError::Invalid(
                "snapshot_refresh_secs must be >= 1 and less than snapshot_ttl_secs".into(),
            ));
        }
        if !(60..=2_592_000).contains(&self.session_ttl_secs) {
            return Err(ConfigError::Invalid(
                "session_ttl_secs must be between 60 and 2592000".into(),
            ));
        }
        if !(8..=1_048_576).contains(&self.argon2_memory_kib) {
            return Err(ConfigError::Invalid(
                "argon2_memory_kib must be between 8 and 1048576".into(),
            ));
        }
        if !(1..=20).contains(&self.argon2_iterations) {
            return Err(ConfigError::Invalid(
                "argon2_iterations must be between 1 and 20".into(),
            ));
        }
        if !(1..=8).contains(&self.argon2_parallelism) {
            return Err(ConfigError::Invalid(
                "argon2_parallelism must be between 1 and 8".into(),
            ));
        }
        if self.argon2_memory_kib < 8 * self.argon2_parallelism {
            return Err(ConfigError::Invalid(
                "argon2_memory_kib must be at least 8 * argon2_parallelism".into(),
            ));
        }
        if !(1..=100).contains(&self.login_max_failures) {
            return Err(ConfigError::Invalid(
                "login_max_failures must be between 1 and 100".into(),
            ));
        }
        if !(1..=86_400).contains(&self.login_window_secs) {
            return Err(ConfigError::Invalid(
                "login_window_secs must be between 1 and 86400".into(),
            ));
        }
        if !(30..=300).contains(&self.challenge_ttl_secs) {
            return Err(ConfigError::Invalid(
                "challenge_ttl_secs must be between 30 and 300".into(),
            ));
        }
        if !(10..=120).contains(&self.clearance_ttl_secs)
            || self.clearance_ttl_secs >= self.challenge_ttl_secs
        {
            return Err(ConfigError::Invalid(
                "clearance_ttl_secs must be between 10 and 120 and less than challenge_ttl_secs"
                    .into(),
            ));
        }
        if !(24..=1000).contains(&self.challenge_max_moves) {
            return Err(ConfigError::Invalid(
                "challenge_max_moves must be between 24 and 1000".into(),
            ));
        }
        if !(1..=100).contains(&self.challenge_max_invalid_attempts) {
            return Err(ConfigError::Invalid(
                "challenge_max_invalid_attempts must be between 1 and 100".into(),
            ));
        }
        if !(1..=10_000).contains(&self.challenge_issue_per_session)
            || !(1..=10_000).contains(&self.challenge_issue_per_ip)
        {
            return Err(ConfigError::Invalid(
                "challenge issue limits must be between 1 and 10000".into(),
            ));
        }
        if !(1..=3600).contains(&self.challenge_issue_window_secs) {
            return Err(ConfigError::Invalid(
                "challenge_issue_window_secs must be between 1 and 3600".into(),
            ));
        }
        self.challenge_exemptions
            .validate()
            .map_err(|e| ConfigError::Invalid(format!("challenge_exemptions: {e}")))?;
        self.inspection
            .validate()
            .map_err(|e| ConfigError::Invalid(format!("inspection: {e}")))?;
        if !(1..=3600).contains(&self.challenge_cleanup_interval_secs) {
            return Err(ConfigError::Invalid(
                "challenge_cleanup_interval_secs must be between 1 and 3600".into(),
            ));
        }
        if let Some(static_dir) = &self.static_dir {
            if static_dir.as_os_str().is_empty() {
                return Err(ConfigError::Invalid(
                    "static_dir must not be empty when configured".into(),
                ));
            }
            if !static_dir.is_dir() {
                return Err(ConfigError::Invalid(format!(
                    "static_dir '{}' must be an existing directory",
                    static_dir.display()
                )));
            }
        }
        Ok(())
    }
}

fn validate_key_id(key_id: &str) -> Result<(), ConfigError> {
    if key_id.is_empty() || key_id.len() > 64 {
        return Err(ConfigError::Invalid(
            "master_key_id must be 1..=64 characters".into(),
        ));
    }
    if !key_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ConfigError::Invalid(
            "master_key_id may only contain ASCII alphanumerics, '-' and '_'".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_config() -> serde_json::Value {
        serde_json::json!({
            "db_path": "/tmp/lieshees-test/db.sqlite",
            "snapshot_path": "/tmp/lieshees-test/snapshot.json",
            "master_key_path": "/tmp/lieshees-test/master.key"
        })
    }

    #[test]
    fn applies_defaults() {
        let config: BackendConfig = serde_json::from_value(base_config()).unwrap();
        config.validate().unwrap();
        assert_eq!(config.bind, "127.0.0.1:8081".parse().unwrap());
        assert_eq!(config.master_key_id, "k1");
        assert_eq!(config.snapshot_ttl_secs, 600);
        assert_eq!(config.snapshot_refresh_secs, 60);
        assert_eq!(config.session_ttl_secs, 43_200);
        assert_eq!(config.argon2_memory_kib, 65_536);
        assert_eq!(config.argon2_iterations, 3);
        assert_eq!(config.argon2_parallelism, 1);
        assert_eq!(config.login_max_failures, 5);
        assert_eq!(config.login_window_secs, 900);
        assert!(config.secure_cookies);
        assert!(config.static_dir.is_none());
        assert_eq!(config.challenge_ttl_secs, 300);
        assert_eq!(config.clearance_ttl_secs, 90);
        assert_eq!(config.challenge_max_moves, 60);
        assert_eq!(config.challenge_max_invalid_attempts, 5);
        assert_eq!(config.challenge_issue_per_session, 10);
        assert_eq!(config.challenge_issue_per_ip, 30);
        assert_eq!(config.challenge_issue_window_secs, 60);
        assert_eq!(config.challenge_cleanup_interval_secs, 60);
        assert_eq!(config.challenge_exemptions, ChallengeExemptions::default());
        assert_eq!(config.inspection, InspectionConfig::default());
        assert!(!config.inspection.enabled);
    }

    #[test]
    fn validates_inspection_config() {
        let mut value = base_config();
        value["inspection"] = serde_json::json!({"enabled": true});
        let config: BackendConfig = serde_json::from_value(value.clone()).unwrap();
        assert!(config.validate().is_err());

        value["inspection"] = serde_json::json!({
            "enabled": true,
            "source_mode": "identified",
            "retention": {"days": 7}
        });
        let config: BackendConfig = serde_json::from_value(value.clone()).unwrap();
        assert!(config.validate().is_err());

        value["inspection"] = serde_json::json!({
            "enabled": true,
            "source_mode": "pseudonymous",
            "pseudonym_key_id": "insp-v1",
            "trusted_proxies": ["127.0.0.1", "::1"],
            "retention": {"days": 30, "max_records": 5000}
        });
        let config: BackendConfig = serde_json::from_value(value.clone()).unwrap();
        config.validate().unwrap();

        value["inspection"] = serde_json::json!({
            "enabled": false,
            "trusted_proxies": ["not-an-ip"]
        });
        assert!(serde_json::from_value::<BackendConfig>(value).is_err());
    }

    #[test]
    fn rejects_unknown_fields() {
        let mut value = base_config();
        value["extra"] = serde_json::json!(true);
        let result: Result<BackendConfig, _> = serde_json::from_value(value);
        assert!(result.is_err());
    }

    #[test]
    fn rejects_public_bind() {
        let mut value = base_config();
        value["bind"] = serde_json::json!("0.0.0.0:8081");
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());
        let mut value = base_config();
        value["bind"] = serde_json::json!("192.0.2.10:8081");
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());
    }

    #[test]
    fn validates_ranges() {
        let mut value = base_config();
        value["snapshot_ttl_secs"] = serde_json::json!(10);
        value["snapshot_refresh_secs"] = serde_json::json!(10);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["snapshot_ttl_secs"] = serde_json::json!(600);
        value["snapshot_refresh_secs"] = serde_json::json!(0);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["argon2_memory_kib"] = serde_json::json!(4);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["login_max_failures"] = serde_json::json!(0);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["master_key_id"] = serde_json::json!("bad key id");
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["challenge_ttl_secs"] = serde_json::json!(301);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["clearance_ttl_secs"] = serde_json::json!(300);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        let mut value = base_config();
        value["challenge_max_moves"] = serde_json::json!(16);
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());
    }

    #[test]
    fn validates_challenge_exemptions() {
        let mut value = base_config();
        value["challenge_exemptions"] = serde_json::json!({
            "extensions": ["css"],
            "paths": ["/health/*"]
        });
        let config: BackendConfig = serde_json::from_value(value.clone()).unwrap();
        config.validate().unwrap();
        assert_eq!(config.challenge_exemptions.extensions, vec!["css"]);

        for bad in [
            serde_json::json!({"extensions": [".js"], "paths": []}),
            serde_json::json!({"extensions": ["JS"], "paths": []}),
            serde_json::json!({"extensions": [], "paths": ["relative"]}),
            serde_json::json!({"extensions": ["x".repeat(17)], "paths": []}),
            serde_json::json!({
                "extensions": (0..65).map(|i| format!("e{i}")).collect::<Vec<_>>(),
                "paths": []
            }),
            serde_json::json!({
                "extensions": [],
                "paths": (0..33).map(|i| format!("/p{i}")).collect::<Vec<_>>()
            }),
            serde_json::json!({"extensions": [], "paths": [], "extra": true}),
        ] {
            value["challenge_exemptions"] = bad;
            let config: Result<BackendConfig, _> = serde_json::from_value(value.clone());
            assert!(config
                .as_ref()
                .map(|c| c.validate().is_err())
                .unwrap_or(true));
        }
    }

    #[test]
    fn validates_static_dir_when_configured() {
        let dir =
            std::env::temp_dir().join(format!("lieshees-static-config-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut value = base_config();
        value["static_dir"] = serde_json::json!(dir.to_string_lossy());
        let config: BackendConfig = serde_json::from_value(value.clone()).unwrap();
        config.validate().unwrap();

        value["static_dir"] = serde_json::json!(dir.join("missing").to_string_lossy());
        let config: BackendConfig = serde_json::from_value(value.clone()).unwrap();
        assert!(config.validate().is_err());

        let file = dir.join("index.html");
        std::fs::write(&file, "hello").unwrap();
        value["static_dir"] = serde_json::json!(file.to_string_lossy());
        let config: BackendConfig = serde_json::from_value(value).unwrap();
        assert!(config.validate().is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
