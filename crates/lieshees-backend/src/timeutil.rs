use time::format_description::FormatItem;
use time::macros::format_description;
use time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};

use crate::error::BackendError;

/// Fixed-width RFC 3339 UTC timestamp with nanoseconds so string ordering is
/// chronological.
const TS_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]Z");

pub fn now_utc() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

pub fn format_ts(dt: OffsetDateTime) -> String {
    dt.to_offset(UtcOffset::UTC)
        .format(TS_FORMAT)
        .expect("fixed timestamp format always formats")
}

pub fn now_rfc3339() -> String {
    format_ts(now_utc())
}

pub fn parse_ts(value: &str) -> Result<OffsetDateTime, BackendError> {
    PrimitiveDateTime::parse(value, TS_FORMAT)
        .map(PrimitiveDateTime::assume_utc)
        .map_err(|e| BackendError::Validation(format!("invalid timestamp '{value}': {e}")))
}

pub fn after_secs(now: OffsetDateTime, secs: u64) -> OffsetDateTime {
    now + time::Duration::seconds(secs.min(i64::MAX as u64) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_round_trip_and_sort() {
        let earlier = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let later = earlier + time::Duration::seconds(1);
        let a = format_ts(earlier);
        let b = format_ts(later);
        assert!(a < b);
        assert_eq!(parse_ts(&a).unwrap(), earlier);
        assert!(parse_ts("not a timestamp").is_err());
    }
}
