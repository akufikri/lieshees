use std::collections::HashMap;
use std::time::{Duration, Instant};

const MAX_KEYS: usize = 16_384;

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
