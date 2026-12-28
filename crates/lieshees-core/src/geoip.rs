//! Offline MMDB geo/ASN enrichment for inspection context (#81).

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use maxminddb::{geoip2, Reader};
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::inspection::{
    is_private_or_reserved, EnrichmentStatus, GeoContext, MAX_ASN_ORG_LEN, MAX_CITY_LEN,
    MAX_DB_BUILD_LEN, MAX_ENRICHMENT_SOURCE_LEN, MAX_REGION_LEN,
};

pub const DEFAULT_MAX_AGE_DAYS: u32 = 45;
pub const MAX_AGE_DAYS: u32 = 365;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoIpConfig {
    #[serde(default)]
    pub city_db_path: Option<PathBuf>,
    #[serde(default)]
    pub asn_db_path: Option<PathBuf>,
    #[serde(default)]
    pub city_ipv6_db_path: Option<PathBuf>,
    #[serde(default)]
    pub asn_ipv6_db_path: Option<PathBuf>,
    #[serde(default = "default_max_age_days")]
    pub max_age_days: u32,
    #[serde(default)]
    pub source_label: Option<String>,
}

impl Default for GeoIpConfig {
    fn default() -> Self {
        Self {
            city_db_path: None,
            asn_db_path: None,
            city_ipv6_db_path: None,
            asn_ipv6_db_path: None,
            max_age_days: DEFAULT_MAX_AGE_DAYS,
            source_label: None,
        }
    }
}

fn default_max_age_days() -> u32 {
    DEFAULT_MAX_AGE_DAYS
}

impl GeoIpConfig {
    pub fn any_configured(&self) -> bool {
        self.city_db_path.is_some()
            || self.asn_db_path.is_some()
            || self.city_ipv6_db_path.is_some()
            || self.asn_ipv6_db_path.is_some()
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_AGE_DAYS).contains(&self.max_age_days) {
            return Err(format!(
                "inspection.geoip.max_age_days must be between 1 and {MAX_AGE_DAYS}"
            ));
        }
        let mut seen = HashSet::new();
        for path in [
            &self.city_db_path,
            &self.asn_db_path,
            &self.city_ipv6_db_path,
            &self.asn_ipv6_db_path,
        ]
        .into_iter()
        .flatten()
        {
            if path.as_os_str().is_empty() {
                return Err("inspection.geoip database paths must not be empty".into());
            }
            if !seen.insert(path.clone()) {
                return Err(
                    "inspection.geoip database paths must be distinct; configure separate city and ASN files"
                        .into(),
                );
            }
        }
        if let Some(label) = &self.source_label {
            if label.is_empty()
                || label.len() > MAX_ENRICHMENT_SOURCE_LEN
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+'))
            {
                return Err(format!(
                    "inspection.geoip.source_label must be 1..={MAX_ENRICHMENT_SOURCE_LEN} ASCII letters, digits, '.', '_', '-' or '+'"
                ));
            }
        }
        Ok(())
    }
}

struct LoadedDb {
    reader: Reader<Vec<u8>>,
    ip_version: u16,
    build_epoch: u64,
    database_type: String,
}

enum DbSlot {
    NotConfigured,
    Loaded(Box<LoadedDb>),
    Missing,
    Failed,
}

enum DbView<'a> {
    NotConfigured,
    Missing,
    Failed,
    Loaded(&'a LoadedDb),
}

pub struct OfflineGeoIp {
    city_v4: DbSlot,
    asn_v4: DbSlot,
    city_v6: DbSlot,
    asn_v6: DbSlot,
    max_age_days: u32,
    source_label: Option<String>,
    any_configured: bool,
}

impl OfflineGeoIp {
    pub fn load(config: &GeoIpConfig) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            city_v4: load_slot(config.city_db_path.as_deref()),
            asn_v4: load_slot(config.asn_db_path.as_deref()),
            city_v6: load_slot(config.city_ipv6_db_path.as_deref()),
            asn_v6: load_slot(config.asn_ipv6_db_path.as_deref()),
            max_age_days: config.max_age_days,
            source_label: config.source_label.clone(),
            any_configured: config.any_configured(),
        })
    }

    pub fn lookup(&self, ip: IpAddr, now: OffsetDateTime) -> GeoContext {
        let ip = canonicalize_ip(ip);
        if is_private_or_reserved(ip) {
            return empty_context(EnrichmentStatus::PrivateOrReserved, now);
        }
        if !self.any_configured {
            return empty_context(EnrichmentStatus::NotAttempted, now);
        }
        let ipv6 = ip.is_ipv6();
        let city_slot = self.select_slot(ipv6, &self.city_v6, &self.city_v4);
        let asn_slot = self.select_slot(ipv6, &self.asn_v6, &self.asn_v4);
        if matches!(city_slot, DbView::Failed) || matches!(asn_slot, DbView::Failed) {
            return empty_context(EnrichmentStatus::LookupFailed, now);
        }
        if !matches!(city_slot, DbView::Loaded(_)) || !matches!(asn_slot, DbView::Loaded(_)) {
            return empty_context(EnrichmentStatus::MissingDb, now);
        }
        let (DbView::Loaded(city_db), DbView::Loaded(asn_db)) = (city_slot, asn_slot) else {
            unreachable!("loaded slots checked above");
        };
        let (source, build) = provenance(self.source_label.as_deref(), city_db, asn_db);
        if self.is_stale(city_db, now) || self.is_stale(asn_db, now) {
            return empty_context_with_provenance(EnrichmentStatus::StaleDb, now, source, build);
        }
        let city_record = match city_db.reader.lookup(ip) {
            Ok(result) => match result.decode::<geoip2::City>() {
                Ok(record) => record,
                Err(_) => return failed_context(now, source, build),
            },
            Err(_) => return failed_context(now, source, build),
        };
        let Some(city) = city_record else {
            return empty_context_with_provenance(EnrichmentStatus::Unknown, now, source, build);
        };
        let country_code = city
            .country
            .iso_code
            .filter(|code| code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()))
            .map(str::to_owned);
        let Some(country_code) = country_code else {
            return empty_context_with_provenance(EnrichmentStatus::Unknown, now, source, build);
        };
        let region = city
            .subdivisions
            .first()
            .and_then(|subdivision| {
                subdivision
                    .names
                    .english
                    .or(subdivision.iso_code)
                    .map(str::to_owned)
            })
            .and_then(|value| sanitize_text(&value, MAX_REGION_LEN));
        let city_name = city
            .city
            .names
            .english
            .and_then(|value| sanitize_text(value, MAX_CITY_LEN));
        let asn_record = match asn_db.reader.lookup(ip) {
            Ok(result) => match result.decode::<geoip2::Asn>() {
                Ok(record) => record,
                Err(_) => return failed_context(now, source, build),
            },
            Err(_) => return failed_context(now, source, build),
        };
        let (asn, asn_org) = match asn_record {
            Some(record) => (
                record.autonomous_system_number,
                record
                    .autonomous_system_organization
                    .and_then(|value| sanitize_text(value, MAX_ASN_ORG_LEN)),
            ),
            None => (None, None),
        };
        GeoContext {
            status: EnrichmentStatus::Ok,
            country_code: Some(country_code),
            region,
            city: city_name,
            asn,
            asn_org,
            enrichment_source: source,
            db_build: build,
            looked_up_at: Some(now),
        }
    }

    fn select_slot<'a>(&'a self, ipv6: bool, v6: &'a DbSlot, v4: &'a DbSlot) -> DbView<'a> {
        let primary = if ipv6 { v6 } else { v4 };
        match primary {
            DbSlot::NotConfigured => {
                let fallback = if ipv6 { v4 } else { v6 };
                if let DbSlot::Loaded(db) = fallback {
                    if db.ip_version == 6 {
                        return DbView::Loaded(db.as_ref());
                    }
                }
                DbView::NotConfigured
            }
            DbSlot::Loaded(db) => DbView::Loaded(db.as_ref()),
            DbSlot::Missing => DbView::Missing,
            DbSlot::Failed => DbView::Failed,
        }
    }

    fn is_stale(&self, db: &LoadedDb, now: OffsetDateTime) -> bool {
        let now_secs = now.unix_timestamp();
        if db.build_epoch > i64::MAX as u64 {
            return true;
        }
        let age = now_secs.saturating_sub(db.build_epoch as i64);
        age > i64::from(self.max_age_days) * 86_400
    }
}

fn load_slot(path: Option<&Path>) -> DbSlot {
    let Some(path) = path else {
        return DbSlot::NotConfigured;
    };
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return DbSlot::Failed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return DbSlot::Missing,
        Err(_) => return DbSlot::Failed,
    }
    match Reader::open_readfile(path) {
        Ok(reader) => {
            let meta = reader.metadata();
            let ip_version = meta.ip_version;
            let build_epoch = meta.build_epoch;
            let database_type = meta.database_type.clone();
            DbSlot::Loaded(Box::new(LoadedDb {
                reader,
                ip_version,
                build_epoch,
                database_type,
            }))
        }
        Err(_) => DbSlot::Failed,
    }
}

fn provenance(
    source_label: Option<&str>,
    city: &LoadedDb,
    asn: &LoadedDb,
) -> (Option<String>, Option<String>) {
    let raw_source = source_label
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}+{}", city.database_type, asn.database_type));
    let source = sanitize_identifier(&raw_source, MAX_ENRICHMENT_SOURCE_LEN);
    let build = sanitize_text(
        &format!(
            "city={};asn={}",
            build_stamp(city.build_epoch),
            build_stamp(asn.build_epoch)
        ),
        MAX_DB_BUILD_LEN,
    );
    (source, build)
}

fn build_stamp(epoch: u64) -> String {
    i64::try_from(epoch)
        .ok()
        .and_then(|secs| OffsetDateTime::from_unix_timestamp(secs).ok())
        .and_then(|timestamp| timestamp.format(&Rfc3339).ok())
        .unwrap_or_else(|| format!("epoch:{epoch}"))
}

fn sanitize_identifier(value: &str, max_len: usize) -> Option<String> {
    let cleaned: String = value
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(max_len).collect())
}

fn sanitize_text(value: &str, max_len: usize) -> Option<String> {
    let mut out = String::new();
    for c in value.chars() {
        let c = if c.is_ascii_graphic() || c == ' ' {
            c
        } else {
            '?'
        };
        if out.len() + c.len_utf8() > max_len {
            break;
        }
        out.push(c);
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn empty_context(status: EnrichmentStatus, now: OffsetDateTime) -> GeoContext {
    GeoContext {
        status,
        country_code: None,
        region: None,
        city: None,
        asn: None,
        asn_org: None,
        enrichment_source: None,
        db_build: None,
        looked_up_at: Some(now),
    }
}

fn empty_context_with_provenance(
    status: EnrichmentStatus,
    now: OffsetDateTime,
    source: Option<String>,
    build: Option<String>,
) -> GeoContext {
    GeoContext {
        status,
        country_code: None,
        region: None,
        city: None,
        asn: None,
        asn_org: None,
        enrichment_source: source,
        db_build: build,
        looked_up_at: Some(now),
    }
}

fn failed_context(
    now: OffsetDateTime,
    source: Option<String>,
    build: Option<String>,
) -> GeoContext {
    empty_context_with_provenance(EnrichmentStatus::LookupFailed, now, source, build)
}

fn canonicalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        v4 => v4,
    }
}

fn is_non_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_non_public_v4(v4),
        IpAddr::V6(v6) => is_non_public_v6(v6),
    }
}

fn is_non_public_v4(v4: Ipv4Addr) -> bool {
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

fn is_non_public_v6(v6: Ipv6Addr) -> bool {
    let segments = v6.segments();
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || v6.to_ipv4_mapped().is_some_and(is_non_public_v4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmdb_writer::ipnet::IpNet;
    use mmdb_writer::{IpVersion, Writer};
    use serde::Serialize;
    use std::time::{Duration as StdDuration, UNIX_EPOCH};
    use tempfile::TempDir;

    const BUILD_EPOCH: u64 = 1_799_000_000;
    const NOW_EPOCH: i64 = 1_799_400_000;

    #[derive(Serialize)]
    struct FixtureAsn<'a> {
        autonomous_system_number: u32,
        autonomous_system_organization: &'a str,
    }

    fn write_db<T: Serialize>(
        path: &Path,
        database_type: &str,
        version: IpVersion,
        build_epoch: u64,
        networks: &[(&str, T)],
    ) {
        let mut writer = Writer::builder(database_type)
            .ip_version(version)
            .build_epoch(UNIX_EPOCH + StdDuration::from_secs(build_epoch))
            .build();
        for (network, record) in networks {
            writer
                .insert(network.parse::<IpNet>().unwrap(), record)
                .unwrap();
        }
        std::fs::write(path, writer.to_bytes().unwrap()).unwrap();
    }

    fn city_record(city: &str, region: &str) -> serde_json::Value {
        serde_json::json!({
            "country": {"iso_code": "US"},
            "subdivisions": [{"iso_code": "CA", "names": {"en": region}}],
            "city": {"names": {"en": city}}
        })
    }

    fn asn_record(asn: u32, org: &str) -> FixtureAsn<'_> {
        FixtureAsn {
            autonomous_system_number: asn,
            autonomous_system_organization: org,
        }
    }

    fn fixtures() -> (TempDir, GeoIpConfig) {
        let dir = TempDir::new().unwrap();
        let city = dir.path().join("city.mmdb");
        let asn = dir.path().join("asn.mmdb");
        let city6 = dir.path().join("city6.mmdb");
        let asn6 = dir.path().join("asn6.mmdb");
        write_db(
            &city,
            "Test-City",
            IpVersion::V4,
            BUILD_EPOCH,
            &[("1.1.1.0/24", city_record("Example City", "California"))],
        );
        write_db(
            &asn,
            "Test-ASN",
            IpVersion::V4,
            BUILD_EPOCH,
            &[("1.1.1.0/24", asn_record(64_500, "Example Network"))],
        );
        write_db(
            &city6,
            "Test-City",
            IpVersion::V6,
            BUILD_EPOCH,
            &[("2606:4700::/32", city_record("Example City", "California"))],
        );
        write_db(
            &asn6,
            "Test-ASN",
            IpVersion::V6,
            BUILD_EPOCH,
            &[("2606:4700::/32", asn_record(64_500, "Example Network"))],
        );
        let config = GeoIpConfig {
            city_db_path: Some(city),
            asn_db_path: Some(asn),
            city_ipv6_db_path: Some(city6),
            asn_ipv6_db_path: Some(asn6),
            max_age_days: 45,
            source_label: None,
        };
        (dir, config)
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(NOW_EPOCH).unwrap()
    }

    #[test]
    fn config_validates_bounds_and_distinct_paths() {
        let config = GeoIpConfig::default();
        config.validate().unwrap();
        assert!(!config.any_configured());

        let mut bad = config.clone();
        bad.max_age_days = 0;
        assert!(bad.validate().is_err());
        bad.max_age_days = MAX_AGE_DAYS + 1;
        assert!(bad.validate().is_err());
        let mut duplicate = GeoIpConfig {
            city_db_path: Some(PathBuf::from("/tmp/db.mmdb")),
            asn_db_path: Some(PathBuf::from("/tmp/db.mmdb")),
            ..GeoIpConfig::default()
        };
        assert!(duplicate.validate().is_err());
        duplicate.asn_db_path = Some(PathBuf::from(""));
        assert!(duplicate.validate().is_err());

        let bad_label = GeoIpConfig {
            source_label: Some("IP2Location LITE".into()),
            ..GeoIpConfig::default()
        };
        assert!(bad_label.validate().is_err());
        let good_label = GeoIpConfig {
            source_label: Some("ip2location-lite".into()),
            ..GeoIpConfig::default()
        };
        good_label.validate().unwrap();
    }

    #[test]
    fn known_ipv4_and_ipv6_fixtures_return_bounded_fields() {
        let (_dir, config) = fixtures();
        let geo = OfflineGeoIp::load(&config).unwrap();
        for ip in ["1.1.1.1", "2606:4700::1"] {
            let ip: IpAddr = ip.parse().unwrap();
            let context = geo.lookup(ip, now());
            context.validate().unwrap();
            assert_eq!(context.status, EnrichmentStatus::Ok);
            assert_eq!(context.country_code.as_deref(), Some("US"));
            assert_eq!(context.region.as_deref(), Some("California"));
            assert_eq!(context.city.as_deref(), Some("Example City"));
            assert_eq!(context.asn, Some(64_500));
            assert_eq!(context.asn_org.as_deref(), Some("Example Network"));
            assert_eq!(
                context.enrichment_source.as_deref(),
                Some("test-city+test-asn")
            );
            assert!(context
                .db_build
                .as_deref()
                .is_some_and(|value| value.starts_with("city=") && value.contains(";asn=")));
            assert_eq!(context.looked_up_at, Some(now()));
            let serialized = serde_json::to_string(&context).unwrap();
            assert!(!serialized.contains(&ip.to_string()));
        }
    }

    #[test]
    fn private_reserved_and_unknown_sources_are_explicit() {
        let (_dir, config) = fixtures();
        let geo = OfflineGeoIp::load(&config).unwrap();
        for ip in [
            "10.0.0.1",
            "127.0.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "192.0.2.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "2001:db8::1",
            "::ffff:10.0.0.1",
        ] {
            let context = geo.lookup(ip.parse().unwrap(), now());
            context.validate().unwrap();
            assert_eq!(context.status, EnrichmentStatus::PrivateOrReserved, "{ip}");
            assert!(context.country_code.is_none());
        }
        let unknown = geo.lookup("8.8.8.8".parse().unwrap(), now());
        unknown.validate().unwrap();
        assert_eq!(unknown.status, EnrichmentStatus::Unknown);
        assert!(unknown.country_code.is_none());
    }

    #[test]
    fn missing_corrupt_and_stale_databases_do_not_break_lookup() {
        let (_dir, config) = fixtures();
        let missing = GeoIpConfig {
            city_db_path: Some(PathBuf::from("/tmp/lieshees-does-not-exist-city.mmdb")),
            asn_db_path: Some(PathBuf::from("/tmp/lieshees-does-not-exist-asn.mmdb")),
            ..GeoIpConfig::default()
        };
        let geo = OfflineGeoIp::load(&missing).unwrap();
        assert_eq!(
            geo.lookup("1.1.1.1".parse().unwrap(), now()).status,
            EnrichmentStatus::MissingDb
        );

        let dir = TempDir::new().unwrap();
        let corrupt = dir.path().join("corrupt.mmdb");
        std::fs::write(&corrupt, b"not an mmdb file").unwrap();
        let corrupt_config = GeoIpConfig {
            city_db_path: Some(corrupt.clone()),
            asn_db_path: Some(corrupt),
            ..GeoIpConfig::default()
        };
        assert!(corrupt_config.validate().is_err());
        let corrupt_city = dir.path().join("corrupt-city.mmdb");
        std::fs::write(&corrupt_city, b"not an mmdb file").unwrap();
        let corrupt_ok = GeoIpConfig {
            city_db_path: Some(corrupt_city),
            asn_db_path: config.asn_db_path.clone(),
            ..GeoIpConfig::default()
        };
        let geo = OfflineGeoIp::load(&corrupt_ok).unwrap();
        assert_eq!(
            geo.lookup("1.1.1.1".parse().unwrap(), now()).status,
            EnrichmentStatus::LookupFailed
        );

        let mut stale_config = config.clone();
        stale_config.max_age_days = 1;
        let geo = OfflineGeoIp::load(&stale_config).unwrap();
        assert_eq!(
            geo.lookup("1.1.1.1".parse().unwrap(), now()).status,
            EnrichmentStatus::StaleDb
        );

        let unconfigured = OfflineGeoIp::load(&GeoIpConfig::default()).unwrap();
        assert_eq!(
            unconfigured
                .lookup("1.1.1.1".parse().unwrap(), now())
                .status,
            EnrichmentStatus::NotAttempted
        );
    }
}
