//! Explainable request scoring with bounded per-domain/route counters (#54).

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::challenge::path_matches;

pub const DEFAULT_SCORE_TTL_SECS: u64 = 60;
pub const DEFAULT_SCORE_DECAY_HALF_LIFE_SECS: u64 = 30;
pub const DEFAULT_REPEAT_THRESHOLD: f64 = 0.5;
pub const MAX_SCORE_TTL_SECS: u64 = 3600;
pub const MAX_RISK_ENTRIES: usize = 4096;
pub const MAX_REASON_IDS: usize = 8;
pub const MAX_REASON_ID_LEN: usize = 64;
pub const MAX_ROUTE_LABEL_LEN: usize = 64;

pub const REASON_METHOD_NON_READ: &str = "method-non-read";
pub const REASON_MISSING_ACCEPT: &str = "missing-accept";
pub const REASON_MISSING_USER_AGENT: &str = "missing-user-agent";
pub const REASON_REPEAT_RISK: &str = "repeat-risk";

fn default_score_ttl_secs() -> u64 {
    DEFAULT_SCORE_TTL_SECS
}

fn default_score_decay_half_life_secs() -> u64 {
    DEFAULT_SCORE_DECAY_HALF_LIFE_SECS
}

fn default_repeat_threshold() -> f64 {
    DEFAULT_REPEAT_THRESHOLD
}

/// Per-domain scoring knobs; defaults preserve legacy request-risk weights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoringRule {
    #[serde(default = "default_score_ttl_secs")]
    pub ttl_secs: u64,
    #[serde(default = "default_score_decay_half_life_secs")]
    pub decay_half_life_secs: u64,
    #[serde(default = "default_repeat_threshold")]
    pub repeat_threshold: f64,
}

impl Default for ScoringRule {
    fn default() -> Self {
        Self {
            ttl_secs: DEFAULT_SCORE_TTL_SECS,
            decay_half_life_secs: DEFAULT_SCORE_DECAY_HALF_LIFE_SECS,
            repeat_threshold: DEFAULT_REPEAT_THRESHOLD,
        }
    }
}

impl ScoringRule {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_SCORE_TTL_SECS).contains(&self.ttl_secs) {
            return Err(format!(
                "scoring.ttl_secs must be between 1 and {MAX_SCORE_TTL_SECS}"
            ));
        }
        if self.decay_half_life_secs == 0 || self.decay_half_life_secs > self.ttl_secs {
            return Err("scoring.decay_half_life_secs must be between 1 and ttl_secs".into());
        }
        if !self.repeat_threshold.is_finite() || !(0.0..=1.0).contains(&self.repeat_threshold) {
            return Err("scoring.repeat_threshold must be between 0 and 1".into());
        }
        Ok(())
    }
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

#[derive(Debug, Clone, PartialEq)]
pub struct RiskEvaluation {
    pub state: RiskState,
    pub score: Option<f64>,
    pub reason_ids: Vec<String>,
}

impl RiskEvaluation {
    pub fn not_evaluated() -> Self {
        Self {
            state: RiskState::NotEvaluated,
            score: None,
            reason_ids: Vec::new(),
        }
    }
}

pub fn is_valid_route_label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ROUTE_LABEL_LEN
        && value.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

pub fn is_valid_reason_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REASON_ID_LEN
        && value.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

/// Derive a stable bounded label from an approved policy route scope.
pub fn route_label_for_scope(scope: &str) -> String {
    let mut label = String::new();
    for segment in scope.trim_matches('/').split('/') {
        if segment.is_empty() {
            continue;
        }
        let piece = if segment == "*" {
            "wildcard".to_owned()
        } else {
            segment
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '.' })
                .collect::<String>()
                .trim_matches('.')
                .to_owned()
        };
        if piece.is_empty() {
            continue;
        }
        if !label.is_empty() {
            label.push('.');
        }
        label.push_str(&piece);
    }
    if label.is_empty() {
        return "root".to_owned();
    }
    if label.len() > MAX_ROUTE_LABEL_LEN || !is_valid_route_label(&label) {
        let digest = Sha256::digest(scope.as_bytes());
        let prefix: String = digest
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        return format!("scope-{prefix}");
    }
    label
}

/// First matching approved scope label, or `other` when none matches.
pub fn route_label_for_path(scopes: &[String], canonical_path: &str) -> String {
    scopes
        .iter()
        .find(|scope| path_matches(scope, canonical_path))
        .map(|scope| route_label_for_scope(scope))
        .unwrap_or_else(|| "other".to_owned())
}

struct RiskEntry {
    risk: f64,
    last_ms: u64,
}

/// Bounded normalized request signals; no raw path, header value or identity.
pub struct RequestSignals<'a> {
    pub method: &'a str,
    pub route_label: &'a str,
    pub accept_missing: bool,
    pub user_agent_missing: bool,
    pub now_ms: u64,
}

/// Bounded in-memory counters keyed by domain and route label.
#[derive(Default)]
pub struct RiskEngine {
    entries: HashMap<(String, String), RiskEntry>,
    order: VecDeque<(String, String)>,
}

impl RiskEngine {
    pub fn evaluate(
        &mut self,
        rule: &ScoringRule,
        hostname: &str,
        signals: &RequestSignals<'_>,
    ) -> RiskEvaluation {
        let key = (hostname.to_owned(), signals.route_label.to_owned());
        let prior = self.decayed_prior(&key, rule, signals.now_ms);
        let mut points: u32 = 0;
        let mut reason_ids = Vec::new();
        if !matches!(signals.method, "GET" | "HEAD" | "OPTIONS") {
            points += 400;
            reason_ids.push(REASON_METHOD_NON_READ.to_owned());
        }
        if signals.accept_missing {
            points += 300;
            reason_ids.push(REASON_MISSING_ACCEPT.to_owned());
        }
        if signals.user_agent_missing {
            points += 300;
            reason_ids.push(REASON_MISSING_USER_AGENT.to_owned());
        }
        if points > 0 && prior >= rule.repeat_threshold {
            points += 200;
            reason_ids.push(REASON_REPEAT_RISK.to_owned());
        }
        let score = f64::from(points.min(1000)) / 1000.0;
        let stored = (prior + score).min(1.0);
        if score > 0.0 || prior > 0.0 {
            self.insert(key, stored, signals.now_ms, rule);
        }
        RiskEvaluation {
            state: RiskState::Evaluated,
            score: Some(score),
            reason_ids,
        }
    }

    fn decayed_prior(&mut self, key: &(String, String), rule: &ScoringRule, now_ms: u64) -> f64 {
        let Some(entry) = self.entries.get(key) else {
            return 0.0;
        };
        let age_ms = now_ms.saturating_sub(entry.last_ms);
        if age_ms > rule.ttl_secs.saturating_mul(1000) {
            self.entries.remove(key);
            return 0.0;
        }
        let half_life_ms = (rule.decay_half_life_secs.saturating_mul(1000)).max(1) as f64;
        entry.risk * 0.5_f64.powf(age_ms as f64 / half_life_ms)
    }

    fn insert(&mut self, key: (String, String), risk: f64, now_ms: u64, rule: &ScoringRule) {
        if !self.entries.contains_key(&key) {
            if self.entries.len() >= MAX_RISK_ENTRIES {
                self.evict(now_ms, rule);
                while self.entries.len() >= MAX_RISK_ENTRIES {
                    let Some(oldest) = self.order.pop_front() else {
                        break;
                    };
                    self.entries.remove(&oldest);
                }
            }
            self.order.push_back(key.clone());
        }
        self.entries.insert(
            key,
            RiskEntry {
                risk,
                last_ms: now_ms,
            },
        );
    }

    fn evict(&mut self, now_ms: u64, rule: &ScoringRule) {
        let ttl_ms = rule.ttl_secs.saturating_mul(1000);
        self.entries
            .retain(|_, entry| now_ms.saturating_sub(entry.last_ms) <= ttl_ms);
        let keys: std::collections::HashSet<_> = self.entries.keys().cloned().collect();
        self.order.retain(|key| keys.contains(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::challenge::canonicalize_request_path;

    #[test]
    fn scoring_rule_defaults_and_bounds() {
        let rule = ScoringRule::default();
        assert_eq!(rule.ttl_secs, 60);
        assert_eq!(rule.decay_half_life_secs, 30);
        assert_eq!(rule.repeat_threshold, 0.5);
        rule.validate().unwrap();

        let mut bad = rule.clone();
        bad.ttl_secs = 0;
        assert!(bad.validate().is_err());
        let mut bad = rule.clone();
        bad.decay_half_life_secs = 61;
        assert!(bad.validate().is_err());
        let mut bad = rule;
        bad.repeat_threshold = 1.5;
        assert!(bad.validate().is_err());
    }

    fn signals<'a>(
        method: &'a str,
        route_label: &'a str,
        accept_missing: bool,
        user_agent_missing: bool,
        now_ms: u64,
    ) -> RequestSignals<'a> {
        RequestSignals {
            method,
            route_label,
            accept_missing,
            user_agent_missing,
            now_ms,
        }
    }

    #[test]
    fn normal_request_scores_zero_with_no_reasons() {
        let rule = ScoringRule::default();
        let mut engine = RiskEngine::default();
        let result = engine.evaluate(&rule, "a.test", &signals("GET", "other", false, false, 0));
        assert_eq!(result.state, RiskState::Evaluated);
        assert_eq!(result.score, Some(0.0));
        assert!(result.reason_ids.is_empty());
    }

    #[test]
    fn multi_signal_request_is_explainable_and_reproducible() {
        let rule = ScoringRule::default();
        let mut engine = RiskEngine::default();
        let result = engine.evaluate(
            &rule,
            "a.test",
            &signals("POST", "protected", true, true, 0),
        );
        assert_eq!(result.score, Some(1.0));
        assert_eq!(
            result.reason_ids,
            vec![
                REASON_METHOD_NON_READ,
                REASON_MISSING_ACCEPT,
                REASON_MISSING_USER_AGENT
            ]
        );
        let mut replay = RiskEngine::default();
        assert_eq!(
            replay.evaluate(
                &rule,
                "a.test",
                &signals("POST", "protected", true, true, 0)
            ),
            result
        );
    }

    #[test]
    fn counters_decay_trigger_repeat_reason_and_expire_with_ttl() {
        let rule = ScoringRule {
            ttl_secs: 60,
            decay_half_life_secs: 30,
            repeat_threshold: 0.5,
        };
        let mut engine = RiskEngine::default();
        let first = engine.evaluate(
            &rule,
            "a.test",
            &signals("POST", "protected", true, false, 0),
        );
        assert_eq!(first.score, Some(0.7));
        assert!(!first.reason_ids.contains(&REASON_REPEAT_RISK.to_owned()));
        let second = engine.evaluate(
            &rule,
            "a.test",
            &signals("POST", "protected", true, false, 0),
        );
        assert!(second.reason_ids.contains(&REASON_REPEAT_RISK.to_owned()));
        assert_eq!(second.score, Some(0.9));

        let later = engine.evaluate(
            &rule,
            "a.test",
            &signals("POST", "protected", true, false, 120_000),
        );
        assert_eq!(later.score, Some(0.7));
        assert!(!later.reason_ids.contains(&REASON_REPEAT_RISK.to_owned()));

        let other_route =
            engine.evaluate(&rule, "a.test", &signals("POST", "other", true, false, 0));
        assert_eq!(other_route.score, Some(0.7));
        assert!(!other_route
            .reason_ids
            .contains(&REASON_REPEAT_RISK.to_owned()));
    }

    #[test]
    fn route_labels_come_from_approved_scopes_with_other_fallback() {
        assert_eq!(route_label_for_scope("/protected/*"), "protected.wildcard");
        assert_eq!(
            route_label_for_scope("/Account/Settings"),
            "account.settings"
        );
        assert_eq!(route_label_for_scope("/"), "root");
        let huge = format!("/{}", "a".repeat(120));
        let label = route_label_for_scope(&huge);
        assert!(is_valid_route_label(&label));
        assert!(label.starts_with("scope-"));

        let scopes = vec!["/protected/*".to_owned()];
        let path = canonicalize_request_path("/protected/action").unwrap();
        assert_eq!(route_label_for_path(&scopes, &path), "protected.wildcard");
        let path = canonicalize_request_path("/public").unwrap();
        assert_eq!(route_label_for_path(&scopes, &path), "other");
    }

    #[test]
    fn reason_and_route_bounds_are_enforced() {
        assert!(is_valid_reason_id("missing-accept"));
        assert!(!is_valid_reason_id("Missing Accept"));
        assert!(!is_valid_reason_id(&"a".repeat(65)));
        assert!(is_valid_route_label("protected.wildcard"));
        assert!(!is_valid_route_label("Protected"));
        assert!(!is_valid_route_label(""));
    }
}
