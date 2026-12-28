pub mod challenge;
pub mod geoip;
pub mod inspection;
pub mod scoring;

use std::collections::HashMap;
use std::net::IpAddr;

use ed25519_dalek::VerifyingKey;
use serde::Deserialize;
use thiserror::Error;
use time::OffsetDateTime;
use url::Url;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicySnapshotDoc {
    version: u64,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
    domains: Vec<DomainDoc>,
    #[serde(default)]
    clearance_keys: Vec<ClearanceKeyDoc>,
    #[serde(default)]
    challenge_exemptions: challenge::ChallengeExemptions,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearanceKeyDoc {
    kid: String,
    algorithm: String,
    public_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct DomainDoc {
    hostname: String,
    upstream: String,
    #[serde(default)]
    challenge: Option<challenge::ChallengeRule>,
    #[serde(default)]
    scoring: Option<scoring::ScoringRule>,
}

/// Validated, immutable Guard policy snapshot.
#[derive(Debug, Clone)]
pub struct ValidatedSnapshot {
    version: u64,
    expires_at: OffsetDateTime,
    routes: HashMap<String, String>,
    challenges: HashMap<String, challenge::ChallengeRule>,
    scoring: HashMap<String, scoring::ScoringRule>,
    clearance_keys: HashMap<String, VerifyingKey>,
    challenge_exemptions: challenge::ChallengeExemptions,
}

impl ValidatedSnapshot {
    pub fn parse(json: &str) -> Result<Self, SnapshotError> {
        let doc: PolicySnapshotDoc = serde_json::from_str(json).map_err(SnapshotError::Json)?;
        if doc.version == 0 {
            return Err(SnapshotError::Invalid("version must be >= 1"));
        }
        doc.challenge_exemptions
            .validate()
            .map_err(SnapshotError::Challenge)?;
        if doc.domains.is_empty() {
            return Err(SnapshotError::Invalid("domains must not be empty"));
        }

        let mut routes = HashMap::with_capacity(doc.domains.len());
        let mut challenges = HashMap::new();
        let mut scoring = HashMap::new();
        for domain in doc.domains {
            let host =
                canonical_hostname(&domain.hostname).map_err(|source| SnapshotError::Hostname {
                    hostname: domain.hostname.clone(),
                    source,
                })?;
            if host != domain.hostname {
                return Err(SnapshotError::Hostname {
                    hostname: domain.hostname,
                    source: HostError::NonCanonical,
                });
            }
            let origin = validate_upstream(&domain.upstream)?;
            if let Some(rule) = domain.challenge {
                rule.validate().map_err(SnapshotError::Challenge)?;
                challenges.insert(host.clone(), rule);
            }
            if let Some(rule) = domain.scoring {
                rule.validate().map_err(SnapshotError::Scoring)?;
                scoring.insert(host.clone(), rule);
            }
            if routes.insert(host.clone(), origin).is_some() {
                return Err(SnapshotError::DuplicateHost(host));
            }
        }
        let mut clearance_keys = HashMap::new();
        for key in doc.clearance_keys {
            if key.kid.is_empty() || key.kid.len() > 64 {
                return Err(SnapshotError::Challenge(
                    "clearance key id must be 1..=64 characters".into(),
                ));
            }
            if key.algorithm != "Ed25519" {
                return Err(SnapshotError::Challenge(format!(
                    "unsupported clearance algorithm '{}'",
                    key.algorithm
                )));
            }
            let verifying_key = challenge::parse_clearance_public_key(&key.public_key)
                .map_err(|_| SnapshotError::Challenge("invalid clearance public key".into()))?;
            if clearance_keys
                .insert(key.kid.clone(), verifying_key)
                .is_some()
            {
                return Err(SnapshotError::Challenge(format!(
                    "duplicate clearance key id '{}'",
                    key.kid
                )));
            }
        }
        if !challenges.is_empty() && clearance_keys.is_empty() {
            return Err(SnapshotError::Challenge(
                "challenge policies require at least one clearance key".into(),
            ));
        }
        if !challenges.is_empty() && !clearance_keys.contains_key(challenge::CLEARANCE_KEY_ID) {
            return Err(SnapshotError::Challenge(format!(
                "challenge policies require key id '{}'",
                challenge::CLEARANCE_KEY_ID
            )));
        }

        Ok(Self {
            version: doc.version,
            expires_at: doc.expires_at,
            routes,
            challenges,
            scoring,
            clearance_keys,
            challenge_exemptions: doc.challenge_exemptions,
        })
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn expires_at(&self) -> OffsetDateTime {
        self.expires_at
    }

    pub fn is_expired(&self, now: OffsetDateTime) -> bool {
        self.expires_at <= now
    }

    pub fn upstream_for(&self, canonical_host: &str) -> Option<&str> {
        self.routes.get(canonical_host).map(String::as_str)
    }

    pub fn challenge_for(&self, canonical_host: &str) -> Option<&challenge::ChallengeRule> {
        self.challenges.get(canonical_host)
    }

    pub fn scoring_for(&self, canonical_host: &str) -> Option<&scoring::ScoringRule> {
        self.scoring.get(canonical_host)
    }

    pub fn clearance_keys(&self) -> &HashMap<String, VerifyingKey> {
        &self.clearance_keys
    }

    pub fn challenge_exemptions(&self) -> &challenge::ChallengeExemptions {
        &self.challenge_exemptions
    }

    pub fn contains_host(&self, canonical_host: &str) -> bool {
        self.routes.contains_key(canonical_host)
    }

    pub fn domain_count(&self) -> usize {
        self.routes.len()
    }
}

#[derive(Debug, Error)]
pub enum SnapshotError {
    #[error("invalid snapshot JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid snapshot: {0}")]
    Invalid(&'static str),
    #[error("invalid hostname {hostname}: {source}")]
    Hostname {
        hostname: String,
        #[source]
        source: HostError,
    },
    #[error("duplicate hostname: {0}")]
    DuplicateHost(String),
    #[error("invalid upstream for snapshot: {0}")]
    Upstream(String),
    #[error("invalid challenge configuration: {0}")]
    Challenge(String),
    #[error("invalid scoring configuration: {0}")]
    Scoring(String),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HostError {
    #[error("host header missing")]
    Missing,
    #[error("host is empty")]
    Empty,
    #[error("host is too long")]
    TooLong,
    #[error("invalid port")]
    InvalidPort,
    #[error("invalid hostname")]
    Invalid,
    #[error("hostname contains non-ASCII characters")]
    NonAscii,
    #[error("IP literals are not domain names")]
    IpLiteral,
    #[error("hostname is not canonical lowercase without trailing dot or port")]
    NonCanonical,
}

/// Canonicalize a DNS hostname (no port): lowercase, strip one trailing dot,
/// validate labels, reject IP literals and non-ASCII input.
pub fn canonical_hostname(raw: &str) -> Result<String, HostError> {
    use std::net::Ipv6Addr;

    if raw.is_empty() {
        return Err(HostError::Empty);
    }
    if !raw.is_ascii() {
        return Err(HostError::NonAscii);
    }
    let host = raw.strip_suffix('.').unwrap_or(raw);
    if host.is_empty() || host.contains(':') {
        return Err(HostError::Invalid);
    }
    let host = host.to_ascii_lowercase();
    if host.len() > 253 {
        return Err(HostError::TooLong);
    }
    if host.parse::<IpAddr>().is_ok() || host.parse::<Ipv6Addr>().is_ok() {
        return Err(HostError::IpLiteral);
    }

    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(HostError::Invalid);
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(HostError::Invalid);
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(HostError::Invalid);
        }
    }
    Ok(host)
}

/// Canonicalize an HTTP Host header value, accepting an optional numeric port.
pub fn canonicalize_host_header(raw: &str) -> Result<String, HostError> {
    if raw.is_empty() {
        return Err(HostError::Empty);
    }
    let host_part = if let Some((host, port)) = raw.split_once(':') {
        if port.is_empty() || port.contains(':') || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(HostError::InvalidPort);
        }
        match port.parse::<u16>() {
            Ok(0) | Err(_) => return Err(HostError::InvalidPort),
            Ok(_) => {}
        }
        host
    } else {
        raw
    };
    canonical_hostname(host_part)
}

/// Validate an upstream base URL and return its origin (`scheme://authority`).
pub fn validate_upstream(raw: &str) -> Result<String, SnapshotError> {
    let url = Url::parse(raw).map_err(|e| SnapshotError::Upstream(e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(SnapshotError::Upstream(
            "scheme must be http or https".into(),
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SnapshotError::Upstream("userinfo is not allowed".into()));
    }
    if url.host_str().is_none() {
        return Err(SnapshotError::Upstream("host is required".into()));
    }
    if url.query().is_some() {
        return Err(SnapshotError::Upstream("query is not allowed".into()));
    }
    if url.fragment().is_some() {
        return Err(SnapshotError::Upstream("fragment is not allowed".into()));
    }
    if !matches!(url.path(), "" | "/") {
        return Err(SnapshotError::Upstream("path must be empty or /".into()));
    }
    Ok(format!("{}://{}", url.scheme(), url.authority()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot_json(version: u64, expires_at: &str, domains: &str) -> String {
        format!(r#"{{"version":{version},"expires_at":"{expires_at}","domains":[{domains}]}}"#)
    }

    #[test]
    fn canonicalizes_host_header() {
        assert_eq!(
            canonicalize_host_header("Example.COM.:8080").unwrap(),
            "example.com"
        );
        assert_eq!(canonicalize_host_header("a.test").unwrap(), "a.test");
        assert_eq!(
            canonicalize_host_header("localhost:80").unwrap(),
            "localhost"
        );
    }

    #[test]
    fn rejects_bad_hosts() {
        for bad in [
            "",
            ".example.com",
            "example..com",
            "-bad.com",
            "bad-.com",
            "bad_host.com",
            "user@example.com",
            "example.com/path",
            "127.0.0.1",
            "example.com:",
            "example.com:0",
            "example.com:99999",
            "example.com:1:2",
            "exa mple.com",
            "[::1]",
        ] {
            assert!(
                canonicalize_host_header(bad).is_err(),
                "should reject {bad:?}"
            );
        }
        assert!(matches!(
            canonicalize_host_header("héllo.com"),
            Err(HostError::NonAscii)
        ));
        assert_eq!(canonical_hostname("bad..host"), Err(HostError::Invalid));
    }

    #[test]
    fn validates_snapshot_and_upstream() {
        let json = snapshot_json(
            1,
            "2099-01-01T00:00:00Z",
            r#"{"hostname":"a.test","upstream":"http://127.0.0.1:9001"}"#,
        );
        let snap = ValidatedSnapshot::parse(&json).unwrap();
        assert_eq!(snap.version(), 1);
        assert_eq!(snap.domain_count(), 1);
        assert_eq!(snap.upstream_for("a.test"), Some("http://127.0.0.1:9001"));
        assert_eq!(snap.upstream_for("b.test"), None);
        assert_eq!(
            snap.challenge_exemptions(),
            &challenge::ChallengeExemptions::default()
        );
        let custom = r#"{"version":1,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001"}],"challenge_exemptions":{"extensions":["css"],"paths":["/health/*"]}}"#;
        let snap = ValidatedSnapshot::parse(custom).unwrap();
        assert_eq!(snap.challenge_exemptions().extensions, vec!["css"]);
        assert_eq!(snap.challenge_exemptions().paths, vec!["/health/*"]);
        let invalid = r#"{"version":1,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001"}],"challenge_exemptions":{"extensions":["js"],"paths":["relative"]}}"#;
        assert!(ValidatedSnapshot::parse(invalid).is_err());

        for bad_upstream in [
            "ftp://127.0.0.1:9001",
            "http://user:pass@127.0.0.1:9001",
            "http://127.0.0.1:9001/base",
            "http://127.0.0.1:9001/?q=1",
            "http://127.0.0.1:9001/#frag",
            "not a url",
        ] {
            let domains = format!(r#"{{"hostname":"a.test","upstream":"{bad_upstream}"}}"#);
            let json = snapshot_json(1, "2099-01-01T00:00:00Z", &domains);
            assert!(
                ValidatedSnapshot::parse(&json).is_err(),
                "should reject upstream {bad_upstream:?}"
            );
        }
    }

    #[test]
    fn rejects_non_canonical_duplicate_unknown_and_empty_snapshots() {
        let non_canonical = snapshot_json(
            1,
            "2099-01-01T00:00:00Z",
            r#"{"hostname":"A.test","upstream":"http://127.0.0.1:9001"}"#,
        );
        assert!(ValidatedSnapshot::parse(&non_canonical).is_err());

        let duplicate = snapshot_json(
            1,
            "2099-01-01T00:00:00Z",
            r#"{"hostname":"a.test","upstream":"http://127.0.0.1:9001"},{"hostname":"a.test","upstream":"http://127.0.0.1:9002"}"#,
        );
        assert!(matches!(
            ValidatedSnapshot::parse(&duplicate),
            Err(SnapshotError::DuplicateHost(_))
        ));

        let unknown_field = r#"{"version":1,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001","extra":1}]}"#;
        assert!(ValidatedSnapshot::parse(unknown_field).is_err());

        let empty = snapshot_json(1, "2099-01-01T00:00:00Z", "");
        assert!(ValidatedSnapshot::parse(&empty).is_err());

        let zero_version = snapshot_json(
            0,
            "2099-01-01T00:00:00Z",
            r#"{"hostname":"a.test","upstream":"http://127.0.0.1:9001"}"#,
        );
        assert!(ValidatedSnapshot::parse(&zero_version).is_err());
    }

    #[test]
    fn validates_challenge_rules_and_clearance_keys() {
        let seed = challenge::derive_clearance_seed(&[7u8; 32]);
        let public_key = challenge::clearance_public_key_b64(&seed);
        let json = format!(
            r#"{{"version":2,"expires_at":"2099-01-01T00:00:00Z","domains":[{{"hostname":"a.test","upstream":"http://127.0.0.1:9001","challenge":{{"trigger":"managed","paths":["/protected/*"],"risk_threshold":0.5}}}}],"clearance_keys":[{{"kid":"clearance-v1","algorithm":"Ed25519","public_key":"{public_key}"}}]}}"#
        );
        let snap = ValidatedSnapshot::parse(&json).unwrap();
        let rule = snap.challenge_for("a.test").unwrap();
        assert_eq!(rule.paths, vec!["/protected/*"]);
        assert!(snap.clearance_keys().contains_key("clearance-v1"));

        let scored = r#"{"version":2,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001","scoring":{"ttl_secs":120,"decay_half_life_secs":30,"repeat_threshold":0.4}}]}"#;
        let snap = ValidatedSnapshot::parse(scored).unwrap();
        let scoring = snap.scoring_for("a.test").unwrap();
        assert_eq!(scoring.ttl_secs, 120);
        assert_eq!(scoring.repeat_threshold, 0.4);
        let bad_scoring = r#"{"version":2,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001","scoring":{"ttl_secs":0}}]}"#;
        assert!(ValidatedSnapshot::parse(bad_scoring).is_err());

        let missing_keys = r#"{"version":2,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001","challenge":{"trigger":"always","paths":["/*"]}}]}"#;
        assert!(ValidatedSnapshot::parse(missing_keys).is_err());

        let bad_key = r#"{"version":2,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001","challenge":{"trigger":"always","paths":["/*"]}}],"clearance_keys":[{"kid":"clearance-v1","algorithm":"Ed25519","public_key":"not-a-key"}]}"#;
        assert!(ValidatedSnapshot::parse(bad_key).is_err());

        let bad_scope = r#"{"version":2,"expires_at":"2099-01-01T00:00:00Z","domains":[{"hostname":"a.test","upstream":"http://127.0.0.1:9001","challenge":{"trigger":"always","paths":["relative"]}}],"clearance_keys":[]}"#;
        assert!(ValidatedSnapshot::parse(bad_scope).is_err());
    }

    #[test]
    fn expiry_is_inclusive() {
        let json = snapshot_json(
            1,
            "2030-01-01T00:00:00Z",
            r#"{"hostname":"a.test","upstream":"http://127.0.0.1:9001"}"#,
        );
        let snap = ValidatedSnapshot::parse(&json).unwrap();
        let expires = snap.expires_at();
        assert!(!snap.is_expired(expires - time::Duration::seconds(1)));
        assert!(snap.is_expired(expires));
        assert!(snap.is_expired(expires + time::Duration::seconds(1)));
    }
}
