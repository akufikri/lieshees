//! Opt-in inbound inspection contract (#79); baseline events stay nine fields.

use std::collections::HashSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::geoip::GeoIpConfig;

pub const INSPECTION_SCHEMA_VERSION: u16 = 1;
pub const MAX_TRUSTED_PROXIES: usize = 64;
pub const MAX_FORWARDED_HOPS: usize = 32;
pub const MAX_ROUTE_LABEL_LEN: usize = 64;
pub const MAX_REASON_IDS: usize = 8;
pub const MAX_REASON_ID_LEN: usize = 64;
pub const MAX_REGION_LEN: usize = 64;
pub const MAX_CITY_LEN: usize = 96;
pub const MAX_ASN_ORG_LEN: usize = 128;
pub const MAX_ENRICHMENT_SOURCE_LEN: usize = 32;
pub const MAX_DB_BUILD_LEN: usize = 64;
pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const MAX_RETENTION_RECORDS: u64 = 10_000_000;
pub const MAX_RISK_SCORE: u16 = 1000;

const SOURCE_KEY_LEN: usize = 64;
const MIN_PSEUDONYM_SECRET_LEN: usize = 32;

/// Source handling mode; `identified` raw-IP persistence is gated on #7 and #60.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionSourceMode {
    #[default]
    None,
    Pseudonymous,
    Identified,
}

impl InspectionSourceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pseudonymous => "pseudonymous",
            Self::Identified => "identified",
        }
    }
}

/// Installation-wide retention hooks for inspection records.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectionRetention {
    #[serde(default)]
    pub days: Option<u32>,
    #[serde(default)]
    pub max_records: Option<u64>,
}

/// Opt-in inspection configuration. Defaults preserve baseline behavior.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectionConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub source_mode: InspectionSourceMode,
    /// Exact proxy peer addresses; CIDR ranges are not supported.
    #[serde(default)]
    pub trusted_proxies: Vec<IpAddr>,
    #[serde(default)]
    pub pseudonym_key_id: Option<String>,
    #[serde(default)]
    pub retention: InspectionRetention,
    #[serde(default)]
    pub geoip: GeoIpConfig,
}

impl Default for InspectionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source_mode: InspectionSourceMode::None,
            trusted_proxies: Vec::new(),
            pseudonym_key_id: None,
            retention: InspectionRetention::default(),
            geoip: GeoIpConfig::default(),
        }
    }
}

impl InspectionConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.trusted_proxies.len() > MAX_TRUSTED_PROXIES {
            return Err(format!(
                "inspection.trusted_proxies must contain at most {MAX_TRUSTED_PROXIES} entries"
            ));
        }
        let mut seen = HashSet::new();
        for proxy in &self.trusted_proxies {
            if !seen.insert(*proxy) {
                return Err(format!(
                    "inspection.trusted_proxies contains duplicate address {proxy}"
                ));
            }
        }
        if self.source_mode == InspectionSourceMode::Identified {
            return Err(
                "inspection.source_mode 'identified' is gated on encryption, access and retention controls (#7, #60)"
                    .into(),
            );
        }
        if self.enabled && self.source_mode == InspectionSourceMode::None {
            return Err(
                "inspection.source_mode must be pseudonymous when inspection.enabled is true"
                    .into(),
            );
        }
        if let Some(key_id) = &self.pseudonym_key_id {
            validate_key_id("inspection.pseudonym_key_id", key_id)?;
        }
        if self.enabled && self.source_mode == InspectionSourceMode::Pseudonymous {
            if self.pseudonym_key_id.is_none() {
                return Err("inspection.pseudonym_key_id is required in pseudonymous mode".into());
            }
            if self.retention.days.is_none() && self.retention.max_records.is_none() {
                return Err(
                    "inspection.retention must set days or max_records when inspection is enabled"
                        .into(),
                );
            }
        }
        if let Some(days) = self.retention.days {
            if !(1..=MAX_RETENTION_DAYS).contains(&days) {
                return Err(format!(
                    "inspection.retention.days must be between 1 and {MAX_RETENTION_DAYS}"
                ));
            }
        }
        if let Some(max_records) = self.retention.max_records {
            if !(1..=MAX_RETENTION_RECORDS).contains(&max_records) {
                return Err(format!(
                    "inspection.retention.max_records must be between 1 and {MAX_RETENTION_RECORDS}"
                ));
            }
        }
        self.geoip.validate()?;
        Ok(())
    }
}

/// Where the accepted source address came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceAddressOrigin {
    Peer,
    ForwardedChain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedSource {
    pub ip: IpAddr,
    pub origin: SourceAddressOrigin,
}

/// Resolve client source; trust forwarding only from `trusted_proxies`, else fall back to peer.
pub fn resolve_source_ip(
    peer: IpAddr,
    forwarded_for: Option<&str>,
    trusted_proxies: &[IpAddr],
) -> ResolvedSource {
    let peer = canonicalize_ip(peer);
    if !trusted_proxies.contains(&peer) {
        return ResolvedSource {
            ip: peer,
            origin: SourceAddressOrigin::Peer,
        };
    }
    let Some(header) = forwarded_for else {
        return ResolvedSource {
            ip: peer,
            origin: SourceAddressOrigin::Peer,
        };
    };
    let hops = parse_forwarded_chain(header);
    let Some(mut hops) = hops else {
        return ResolvedSource {
            ip: peer,
            origin: SourceAddressOrigin::Peer,
        };
    };
    hops.reverse();
    let mut current = peer;
    let mut forwarded = false;
    for hop in hops {
        if !trusted_proxies.contains(&current) {
            break;
        }
        current = canonicalize_ip(hop);
        forwarded = true;
    }
    ResolvedSource {
        ip: current,
        origin: if forwarded {
            SourceAddressOrigin::ForwardedChain
        } else {
            SourceAddressOrigin::Peer
        },
    }
}

fn parse_forwarded_chain(header: &str) -> Option<Vec<IpAddr>> {
    if header.is_empty() || header.len() > 1024 {
        return None;
    }
    let mut hops = Vec::new();
    for token in header.split(',') {
        if hops.len() >= MAX_FORWARDED_HOPS {
            return None;
        }
        let token = token.trim();
        if token.is_empty() {
            return None;
        }
        hops.push(token.parse::<IpAddr>().ok()?);
    }
    Some(hops)
}

/// True for private, loopback, link-local, documentation, multicast, CGNAT and reserved ranges.
pub fn is_private_or_reserved(ip: IpAddr) -> bool {
    match canonicalize_ip(ip) {
        IpAddr::V4(v4) => is_private_or_reserved_v4(v4),
        IpAddr::V6(v6) => is_private_or_reserved_v6(v6),
    }
}

fn is_private_or_reserved_v4(v4: Ipv4Addr) -> bool {
    let octets = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_multicast()
        || v4.is_unspecified()
        || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        || (octets[0] == 198 && matches!(octets[1], 18 | 19))
}

fn is_private_or_reserved_v6(v6: Ipv6Addr) -> bool {
    let segments = v6.segments();
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || v6.to_ipv4_mapped().is_some_and(is_private_or_reserved_v4)
}

fn canonicalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(Ipv6Addr::from(v6.octets())),
        },
        v4 => v4,
    }
}

/// Derive a non-reversible HMAC-SHA256 source key; rotation changes `pseudonym_key_id`.
pub fn pseudonymous_source_key(secret: &[u8], key_id: &str, ip: IpAddr) -> Result<String, String> {
    if secret.len() < MIN_PSEUDONYM_SECRET_LEN {
        return Err(format!(
            "pseudonymous key secret must be at least {MIN_PSEUDONYM_SECRET_LEN} bytes"
        ));
    }
    validate_key_id("pseudonym key id", key_id)?;
    let ip = canonicalize_ip(ip);
    let mut message = Vec::with_capacity(64 + key_id.len());
    message.extend_from_slice(b"lieshees-inspection-source-v1:");
    message.extend_from_slice(key_id.as_bytes());
    message.push(0);
    match ip {
        IpAddr::V4(v4) => {
            message.push(4);
            message.extend_from_slice(&v4.octets());
        }
        IpAddr::V6(v6) => {
            message.push(6);
            message.extend_from_slice(&v6.octets());
        }
    }
    let digest = hmac_sha256(secret, &message);
    Ok(hex(&digest))
}

fn validate_key_id(field: &str, key_id: &str) -> Result<(), String> {
    if key_id.is_empty() || key_id.len() > 64 {
        return Err(format!("{field} must be 1..=64 characters"));
    }
    if !key_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(format!(
            "{field} may only contain ASCII alphanumerics, '-' and '_'"
        ));
    }
    Ok(())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut key_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        key_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    let mut outer = Sha256::new();
    let mut outer_pad = [0u8; BLOCK];
    for (index, byte) in key_block.iter().enumerate() {
        inner.update([*byte ^ 0x36]);
        outer_pad[index] = *byte ^ 0x5c;
    }
    inner.update(data);
    let inner_hash = inner.finalize();
    outer.update(outer_pad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(*byte >> 4) as usize] as char);
        out.push(DIGITS[(*byte & 0x0f) as usize] as char);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RouteLabel(String);

impl RouteLabel {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let valid = !raw.is_empty()
            && raw.len() <= MAX_ROUTE_LABEL_LEN
            && raw.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
            });
        if !valid {
            return Err(format!(
                "route label must be 1..={MAX_ROUTE_LABEL_LEN} lowercase ASCII letters, digits, '-', '_' or '.'"
            ));
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn other() -> Self {
        Self("other".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RouteLabel {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<RouteLabel> for String {
    fn from(value: RouteLabel) -> Self {
        value.0
    }
}

impl fmt::Display for RouteLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ReasonId(String);

impl ReasonId {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let valid = !raw.is_empty()
            && raw.len() <= MAX_REASON_ID_LEN
            && raw.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
            });
        if !valid {
            return Err(format!(
                "reason id must be 1..={MAX_REASON_ID_LEN} lowercase ASCII letters, digits, '-', '_' or '.'"
            ));
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ReasonId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ReasonId> for String {
    fn from(value: ReasonId) -> Self {
        value.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientClass {
    Browser,
    Automation,
    Script,
    Other,
    Unknown,
}

impl ClientClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Automation => "automation",
            Self::Script => "script",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    Resolved,
    PrivateOrReserved,
    Missing,
    Unknown,
}

impl SourceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::PrivateOrReserved => "private_or_reserved",
            Self::Missing => "missing",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnrichmentStatus {
    Ok,
    PrivateOrReserved,
    MissingDb,
    StaleDb,
    LookupFailed,
    NotAttempted,
    Unknown,
}

impl EnrichmentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::PrivateOrReserved => "private_or_reserved",
            Self::MissingDb => "missing_db",
            Self::StaleDb => "stale_db",
            Self::LookupFailed => "lookup_failed",
            Self::NotAttempted => "not_attempted",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoContext {
    pub status: EnrichmentStatus,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub asn: Option<u32>,
    #[serde(default)]
    pub asn_org: Option<String>,
    #[serde(default)]
    pub enrichment_source: Option<String>,
    #[serde(default)]
    pub db_build: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub looked_up_at: Option<OffsetDateTime>,
}

impl GeoContext {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(country) = &self.country_code {
            if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err("geo.country_code must be two uppercase ASCII letters".into());
            }
        }
        validate_bounded_text("geo.region", self.region.as_deref(), MAX_REGION_LEN)?;
        validate_bounded_text("geo.city", self.city.as_deref(), MAX_CITY_LEN)?;
        validate_bounded_text("geo.asn_org", self.asn_org.as_deref(), MAX_ASN_ORG_LEN)?;
        validate_bounded_text(
            "geo.enrichment_source",
            self.enrichment_source.as_deref(),
            MAX_ENRICHMENT_SOURCE_LEN,
        )?;
        validate_bounded_text("geo.db_build", self.db_build.as_deref(), MAX_DB_BUILD_LEN)?;
        if self.status != EnrichmentStatus::Ok
            && (self.country_code.is_some()
                || self.region.is_some()
                || self.city.is_some()
                || self.asn.is_some()
                || self.asn_org.is_some())
        {
            return Err(
                "geo fields must be absent unless geo.status is ok; use an explicit status for gaps"
                    .into(),
            );
        }
        if self.status == EnrichmentStatus::Ok && self.country_code.is_none() {
            return Err("geo.country_code is required when geo.status is ok".into());
        }
        Ok(())
    }
}

fn validate_bounded_text(field: &str, value: Option<&str>, max_len: usize) -> Result<(), String> {
    if let Some(value) = value {
        if value.is_empty() || value.len() > max_len {
            return Err(format!("{field} must be 1..={max_len} characters"));
        }
        if !value.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
            return Err(format!("{field} must contain printable ASCII only"));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskState {
    Evaluated,
    NotEvaluated,
    Unknown,
}

impl RiskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Evaluated => "evaluated",
            Self::NotEvaluated => "not_evaluated",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskContext {
    pub state: RiskState,
    #[serde(default)]
    pub score: Option<u16>,
    #[serde(default)]
    pub reason_ids: Vec<ReasonId>,
}

impl RiskContext {
    pub fn validate(&self) -> Result<(), String> {
        if self.reason_ids.len() > MAX_REASON_IDS {
            return Err(format!(
                "risk.reason_ids must contain at most {MAX_REASON_IDS} entries"
            ));
        }
        let mut seen = HashSet::new();
        for reason in &self.reason_ids {
            if !seen.insert(reason.as_str()) {
                return Err(format!(
                    "risk reason id '{}' is duplicated",
                    reason.as_str()
                ));
            }
        }
        match self.state {
            RiskState::Evaluated => {
                let Some(score) = self.score else {
                    return Err("risk.score is required when risk.state is evaluated".into());
                };
                if score > MAX_RISK_SCORE {
                    return Err(format!("risk.score must be between 0 and {MAX_RISK_SCORE}"));
                }
                if score > 0 && self.reason_ids.is_empty() {
                    return Err(
                        "risk.reason_ids must contain at least one reason when score is above 0"
                            .into(),
                    );
                }
            }
            RiskState::NotEvaluated | RiskState::Unknown => {
                if self.score.is_some() || !self.reason_ids.is_empty() {
                    return Err(
                        "risk.score and risk.reason_ids must be absent unless risk.state is evaluated"
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }
}

/// Bounded inspection record linked to one baseline event row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectionObservation {
    pub schema_version: u16,
    pub event_id: String,
    pub source_mode: InspectionSourceMode,
    pub source_status: SourceStatus,
    #[serde(default)]
    pub pseudonym_key_id: Option<String>,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub client_class: Option<ClientClass>,
    pub route_label: RouteLabel,
    #[serde(default)]
    pub risk: Option<RiskContext>,
    #[serde(default)]
    pub geo: Option<GeoContext>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub retain_until: Option<OffsetDateTime>,
}

impl InspectionObservation {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != INSPECTION_SCHEMA_VERSION {
            return Err(format!(
                "inspection schema_version must be {INSPECTION_SCHEMA_VERSION}"
            ));
        }
        validate_uuid(&self.event_id)?;
        match self.source_mode {
            InspectionSourceMode::None => {
                return Err("inspection records require an enabled source mode".into())
            }
            InspectionSourceMode::Identified => {
                return Err(
                    "inspection source mode 'identified' is gated on encryption, access and retention controls (#7, #60)"
                        .into(),
                )
            }
            InspectionSourceMode::Pseudonymous => {}
        }
        if let Some(key_id) = &self.pseudonym_key_id {
            validate_key_id("inspection.pseudonym_key_id", key_id)?;
        }
        match self.source_status {
            SourceStatus::Resolved => {
                let Some(key) = &self.source_key else {
                    return Err("source_key is required when source_status is resolved".into());
                };
                if key.len() != SOURCE_KEY_LEN
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                {
                    return Err(format!(
                        "source_key must be {SOURCE_KEY_LEN} lowercase hex characters"
                    ));
                }
                if self.pseudonym_key_id.is_none() {
                    return Err(
                        "pseudonym_key_id is required when source_status is resolved".into(),
                    );
                }
            }
            SourceStatus::PrivateOrReserved | SourceStatus::Missing | SourceStatus::Unknown => {
                if self.source_key.is_some() || self.pseudonym_key_id.is_some() {
                    return Err(
                        "source_key and pseudonym_key_id must be absent unless source_status is resolved"
                            .into(),
                    );
                }
            }
        }
        if let Some(risk) = &self.risk {
            risk.validate().map_err(|e| format!("risk: {e}"))?;
        }
        if let Some(geo) = &self.geo {
            geo.validate().map_err(|e| format!("geo: {e}"))?;
        }
        Ok(())
    }
}

fn validate_uuid(value: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return Err("event_id must be a canonical UUID".into());
    }
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return Err("event_id must be a canonical UUID".into());
            }
        } else if !byte.is_ascii_hexdigit() {
            return Err("event_id must be a canonical UUID".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_disabled_and_validates() {
        let config = InspectionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.source_mode, InspectionSourceMode::None);
        config.validate().unwrap();
    }

    #[test]
    fn config_rejects_identified_and_incomplete_pseudonymous() {
        let mut config = InspectionConfig {
            enabled: true,
            source_mode: InspectionSourceMode::Identified,
            ..InspectionConfig::default()
        };
        assert!(config.validate().is_err());

        config.source_mode = InspectionSourceMode::Pseudonymous;
        assert!(config.validate().is_err());
        config.pseudonym_key_id = Some("insp-v1".into());
        assert!(config.validate().is_err());
        config.retention.days = Some(30);
        config.validate().unwrap();

        config.source_mode = InspectionSourceMode::None;
        assert!(config.validate().is_err());
    }

    #[test]
    fn config_bounds_trusted_proxies_and_retention() {
        let mut config = InspectionConfig {
            trusted_proxies: vec!["127.0.0.1".parse().unwrap(), "127.0.0.1".parse().unwrap()],
            ..InspectionConfig::default()
        };
        assert!(config.validate().is_err());
        config.trusted_proxies = (0..=MAX_TRUSTED_PROXIES)
            .map(|i| format!("10.0.0.{}", i + 1).parse().unwrap())
            .collect();
        assert!(config.validate().is_err());

        let mut config = InspectionConfig::default();
        config.retention.days = Some(0);
        assert!(config.validate().is_err());
        config.retention.days = Some(MAX_RETENTION_DAYS + 1);
        assert!(config.validate().is_err());
        config.retention.days = None;
        config.retention.max_records = Some(0);
        assert!(config.validate().is_err());
        config.retention.max_records = Some(MAX_RETENTION_RECORDS + 1);
        assert!(config.validate().is_err());
    }

    #[test]
    fn resolver_ignores_forwarding_headers_from_untrusted_peer() {
        let peer: IpAddr = "192.0.2.10".parse().unwrap();
        let resolved = resolve_source_ip(peer, Some("203.0.113.5"), &[]);
        assert_eq!(resolved.ip, peer);
        assert_eq!(resolved.origin, SourceAddressOrigin::Peer);
    }

    #[test]
    fn resolver_walks_trusted_proxy_chain() {
        let trusted = vec!["10.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap()];
        let peer: IpAddr = "10.0.0.2".parse().unwrap();
        let resolved = resolve_source_ip(peer, Some("203.0.113.5, 10.0.0.1"), &trusted);
        assert_eq!(resolved.ip, "203.0.113.5".parse::<IpAddr>().unwrap());
        assert_eq!(resolved.origin, SourceAddressOrigin::ForwardedChain);

        let spoofed = resolve_source_ip(peer, Some("203.0.113.5, 198.51.100.7"), &trusted);
        assert_eq!(spoofed.ip, "198.51.100.7".parse::<IpAddr>().unwrap());
        assert_eq!(spoofed.origin, SourceAddressOrigin::ForwardedChain);
    }

    #[test]
    fn resolver_handles_ipv6_and_malformed_headers() {
        let trusted = vec!["2001:db8::1".parse().unwrap()];
        let peer: IpAddr = "2001:db8::1".parse().unwrap();
        let resolved = resolve_source_ip(peer, Some("2001:db8::2"), &trusted);
        assert_eq!(resolved.ip, "2001:db8::2".parse::<IpAddr>().unwrap());
        assert_eq!(resolved.origin, SourceAddressOrigin::ForwardedChain);

        let all_trusted = resolve_source_ip(peer, Some("2001:db8::3"), &trusted);
        assert_eq!(all_trusted.ip, "2001:db8::3".parse::<IpAddr>().unwrap());

        let mapped: IpAddr = "::ffff:203.0.113.9".parse().unwrap();
        let resolved = resolve_source_ip(mapped, Some("203.0.113.5"), &[]);
        assert_eq!(resolved.ip, "203.0.113.9".parse::<IpAddr>().unwrap());

        let malformed = resolve_source_ip(peer, Some("not-an-ip"), &trusted);
        assert_eq!(malformed.ip, peer);
        assert_eq!(malformed.origin, SourceAddressOrigin::Peer);

        let oversized = resolve_source_ip(
            peer,
            Some(&vec!["198.51.100.7"; MAX_FORWARDED_HOPS + 1].join(",")),
            &trusted,
        );
        assert_eq!(oversized.ip, peer);
        assert_eq!(oversized.origin, SourceAddressOrigin::Peer);
    }

    #[test]
    fn hmac_matches_rfc_4231_case_2() {
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex(&mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn pseudonymous_key_is_stable_opaque_and_rotates() {
        let secret = [7u8; 32];
        let ip: IpAddr = "203.0.113.5".parse().unwrap();
        let key = pseudonymous_source_key(&secret, "insp-v1", ip).unwrap();
        assert_eq!(key.len(), SOURCE_KEY_LEN);
        assert!(!key.contains("203.0.113.5"));
        assert_eq!(
            key,
            pseudonymous_source_key(&secret, "insp-v1", ip).unwrap()
        );
        assert_ne!(
            key,
            pseudonymous_source_key(&secret, "insp-v2", ip).unwrap()
        );
        assert!(pseudonymous_source_key(&[0u8; 16], "insp-v1", ip).is_err());
        assert!(pseudonymous_source_key(&secret, "bad id", ip).is_err());
    }

    #[test]
    fn observation_accepts_valid_and_rejects_forbidden_payloads() {
        let valid = InspectionObservation {
            schema_version: INSPECTION_SCHEMA_VERSION,
            event_id: "123e4567-e89b-12d3-a456-426614174000".into(),
            source_mode: InspectionSourceMode::Pseudonymous,
            source_status: SourceStatus::Resolved,
            pseudonym_key_id: Some("insp-v1".into()),
            source_key: Some("a".repeat(64)),
            client_class: Some(ClientClass::Automation),
            route_label: RouteLabel::parse("products").unwrap(),
            risk: Some(RiskContext {
                state: RiskState::Evaluated,
                score: Some(42),
                reason_ids: vec![ReasonId::parse("scanner-pattern").unwrap()],
            }),
            geo: Some(GeoContext {
                status: EnrichmentStatus::Ok,
                country_code: Some("ID".into()),
                region: Some("JK".into()),
                city: Some("Jakarta".into()),
                asn: Some(64500),
                asn_org: Some("Example Network".into()),
                enrichment_source: Some("local-dbip".into()),
                db_build: Some("2026-12".into()),
                looked_up_at: Some(OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap()),
            }),
            retain_until: Some(OffsetDateTime::from_unix_timestamp(1_770_000_000).unwrap()),
        };
        valid.validate().unwrap();

        let json = serde_json::to_string(&valid).unwrap();
        for forbidden in [
            "path",
            "query",
            "cookies",
            "authorization",
            "headers",
            "body",
            "user_agent",
            "source_ip",
        ] {
            let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
            value[forbidden] = serde_json::json!("MARKER");
            let parsed: Result<InspectionObservation, _> = serde_json::from_value(value);
            assert!(parsed.is_err(), "forbidden field {forbidden} was accepted");
        }
    }

    #[test]
    fn observation_preserves_unknown_vs_missing_and_explicit_gaps() {
        let base = InspectionObservation {
            schema_version: INSPECTION_SCHEMA_VERSION,
            event_id: "123e4567-e89b-12d3-a456-426614174000".into(),
            source_mode: InspectionSourceMode::Pseudonymous,
            source_status: SourceStatus::Missing,
            pseudonym_key_id: None,
            source_key: None,
            client_class: None,
            route_label: RouteLabel::other(),
            risk: None,
            geo: None,
            retain_until: None,
        };
        base.validate().unwrap();
        assert!(base.client_class.is_none());
        assert!(base.geo.is_none());

        let unknown_geo = InspectionObservation {
            geo: Some(GeoContext {
                status: EnrichmentStatus::Unknown,
                country_code: None,
                region: None,
                city: None,
                asn: None,
                asn_org: None,
                enrichment_source: None,
                db_build: None,
                looked_up_at: None,
            }),
            ..base.clone()
        };
        unknown_geo.validate().unwrap();

        let fabricated = InspectionObservation {
            geo: Some(GeoContext {
                status: EnrichmentStatus::MissingDb,
                country_code: Some("ID".into()),
                region: None,
                city: None,
                asn: None,
                asn_org: None,
                enrichment_source: None,
                db_build: None,
                looked_up_at: None,
            }),
            ..base.clone()
        };
        assert!(fabricated.validate().is_err());

        let not_evaluated = InspectionObservation {
            risk: Some(RiskContext {
                state: RiskState::NotEvaluated,
                score: Some(0),
                reason_ids: Vec::new(),
            }),
            ..base.clone()
        };
        assert!(not_evaluated.validate().is_err());

        let resolved_without_key = InspectionObservation {
            source_status: SourceStatus::Resolved,
            ..base
        };
        assert!(resolved_without_key.validate().is_err());
    }

    #[test]
    fn observation_rejects_identified_and_private_geo_values() {
        let observation = InspectionObservation {
            schema_version: INSPECTION_SCHEMA_VERSION,
            event_id: "123e4567-e89b-12d3-a456-426614174000".into(),
            source_mode: InspectionSourceMode::Identified,
            source_status: SourceStatus::Missing,
            pseudonym_key_id: None,
            source_key: None,
            client_class: None,
            route_label: RouteLabel::other(),
            risk: None,
            geo: None,
            retain_until: None,
        };
        assert!(observation.validate().is_err());

        let geo = GeoContext {
            status: EnrichmentStatus::PrivateOrReserved,
            country_code: None,
            region: None,
            city: None,
            asn: None,
            asn_org: None,
            enrichment_source: None,
            db_build: None,
            looked_up_at: None,
        };
        geo.validate().unwrap();
    }
}
