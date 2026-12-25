use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

const MAX_KEYS: usize = 16_384;

/// Bounded sliding-window limiter for public challenge issuance. Times are
/// stored in memory only; no raw IP address is persisted to the database.
pub struct WindowRateLimiter {
    limit: u32,
    window: Duration,
    entries: std::sync::Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl WindowRateLimiter {
    pub fn new(limit: u32, window_secs: u64) -> Self {
        Self {
            limit: limit.max(1),
            window: Duration::from_secs(window_secs.max(1)),
            entries: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// Check and record one request. Returns `Err(retry_after_secs)` when the
    /// key already reached the limit; denied requests are not recorded.
    pub fn check_and_record(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let cutoff = now.checked_sub(self.window).unwrap_or(now);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(times) = map.get_mut(key) {
            while times.front().is_some_and(|time| *time <= cutoff) {
                times.pop_front();
            }
            if times.len() >= self.limit as usize {
                let retry = times
                    .front()
                    .map(|oldest| {
                        let elapsed = now.saturating_duration_since(*oldest);
                        let remaining = self.window.saturating_sub(elapsed);
                        (remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)).max(1)
                    })
                    .unwrap_or(1);
                return Err(retry);
            }
            times.push_back(now);
            return Ok(());
        }
        if map.len() >= MAX_KEYS {
            map.retain(|_, times| {
                while times.front().is_some_and(|time| *time <= cutoff) {
                    times.pop_front();
                }
                !times.is_empty()
            });
            if map.len() >= MAX_KEYS {
                if let Some(oldest_key) = map
                    .iter()
                    .min_by_key(|(_, times)| times.front().copied())
                    .map(|(key, _)| key.clone())
                {
                    map.remove(&oldest_key);
                }
            }
        }
        let mut times = VecDeque::with_capacity(self.limit as usize);
        times.push_back(now);
        map.insert(key.to_owned(), times);
        Ok(())
    }
}

#[derive(Default)]
struct Entry {
    failures: Vec<Instant>,
    last_seen: Option<Instant>,
}

/// Bounded in-memory failed-login limiter keyed by username + IP.
pub struct LoginRateLimiter {
    max_failures: u32,
    window: Duration,
    entries: std::sync::Mutex<HashMap<String, Entry>>,
}

impl LoginRateLimiter {
    pub fn new(max_failures: u32, window_secs: u64) -> Self {
        Self {
            max_failures: max_failures.max(1),
            window: Duration::from_secs(window_secs.max(1)),
            entries: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn prune(entry: &mut Entry, cutoff: Instant) {
        entry.failures.retain(|t| *t > cutoff);
    }

    /// Returns `Err(retry_after_secs)` when the key is currently blocked.
    pub fn check(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let cutoff = now.checked_sub(self.window).unwrap_or(now);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get_mut(key) {
            Self::prune(entry, cutoff);
            entry.last_seen = Some(now);
            if entry.failures.len() >= self.max_failures as usize {
                let oldest = entry.failures[0];
                let elapsed = now.saturating_duration_since(oldest);
                let remaining = self.window.saturating_sub(elapsed);
                let secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
                return Err(secs.max(1));
            }
        }
        Ok(())
    }

    pub fn record_failure(&self, key: &str) {
        let now = Instant::now();
        let cutoff = now.checked_sub(self.window).unwrap_or(now);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !map.contains_key(key) && map.len() >= MAX_KEYS {
            // Drop expired entries first; if still full, evict the least
            // recently seen key.
            map.retain(|_, entry| {
                Self::prune(entry, cutoff);
                !entry.failures.is_empty()
            });
            if map.len() >= MAX_KEYS {
                if let Some(oldest_key) = map
                    .iter()
                    .min_by_key(|(_, entry)| entry.last_seen)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest_key);
                }
            }
        }
        let entry = map.entry(key.to_owned()).or_default();
        Self::prune(entry, cutoff);
        entry.failures.push(now);
        entry.last_seen = Some(now);
    }

    pub fn clear(&self, key: &str) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_limiter_tracks_issuance_without_recording_denied_requests() {
        let limiter = WindowRateLimiter::new(2, 60);
        assert!(limiter.check_and_record("ip:127.0.0.1").is_ok());
        assert!(limiter.check_and_record("ip:127.0.0.1").is_ok());
        let retry = limiter.check_and_record("ip:127.0.0.1").unwrap_err();
        assert!((1..=60).contains(&retry));
        assert!(limiter.check_and_record("session:other").is_ok());
    }

    #[test]
    fn blocks_after_max_failures_and_recovers() {
        let limiter = LoginRateLimiter::new(2, 1);
        assert!(limiter.check("u|ip").is_ok());
        limiter.record_failure("u|ip");
        assert!(limiter.check("u|ip").is_ok());
        limiter.record_failure("u|ip");
        let retry = limiter.check("u|ip").unwrap_err();
        assert_eq!(retry, 1);
        // Other keys are unaffected.
        assert!(limiter.check("other|ip").is_ok());
        limiter.clear("u|ip");
        assert!(limiter.check("u|ip").is_ok());
    }
}
