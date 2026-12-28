use lieshees_core::challenge::{
    validate_scope_pattern, ChallengeRule, ChallengeTrigger, Difficulty, MAX_SCOPE_PATTERNS,
};
use lieshees_core::scoring::ScoringRule;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::BackendError;

pub const DEFAULT_CHALLENGE_DIFFICULTY: Difficulty = Difficulty::Standard;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum PolicyDocument {
    Observe {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scoring: Option<ScoringRule>,
    },
    Challenge {
        challenge: ChallengePolicy,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scoring: Option<ScoringRule>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengePolicy {
    pub trigger: ChallengeTrigger,
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_threshold: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<Difficulty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<u8>,
}

impl ChallengePolicy {
    pub fn rule(&self) -> ChallengeRule {
        ChallengeRule {
            trigger: self.trigger,
            paths: self.paths.clone(),
            risk_threshold: self.risk_threshold,
        }
    }

    pub fn difficulty(&self) -> Difficulty {
        self.difficulty.unwrap_or(DEFAULT_CHALLENGE_DIFFICULTY)
    }
}

impl PolicyDocument {
    pub fn challenge_policy(&self) -> Option<&ChallengePolicy> {
        match self {
            Self::Observe { .. } => None,
            Self::Challenge { challenge, .. } => Some(challenge),
        }
    }

    pub fn challenge_rule(&self) -> Option<ChallengeRule> {
        self.challenge_policy().map(ChallengePolicy::rule)
    }

    pub fn scoring_rule(&self) -> Option<&ScoringRule> {
        match self {
            Self::Observe { scoring } | Self::Challenge { scoring, .. } => scoring.as_ref(),
        }
    }
}

fn validation(message: impl Into<String>) -> BackendError {
    BackendError::Validation(message.into())
}

/// Validate and normalize a policy document. Observe policy remains exactly
/// `{"mode":"observe"}`; challenge policies require an explicit bounded rule.
pub fn validate_policy_document(document: &Value) -> Result<Value, BackendError> {
    let parsed = parse_policy_document(document)?;
    serde_json::to_value(parsed)
        .map_err(|e| BackendError::Internal(format!("policy serialization failed: {e}")))
}

pub fn parse_policy_document(document: &Value) -> Result<PolicyDocument, BackendError> {
    let object = document
        .as_object()
        .ok_or_else(|| validation("policy document must be a JSON object"))?;
    let mode = object
        .get("mode")
        .ok_or_else(|| validation("policy document requires 'mode'"))?;
    let Some(mode) = mode.as_str() else {
        return Err(validation("policy mode must be a string"));
    };
    match mode {
        "observe" => {
            for key in object.keys() {
                if key != "mode" && key != "scoring" {
                    return Err(validation(format!("unsupported policy field '{key}'")));
                }
            }
            let scoring = parse_scoring_policy(object.get("scoring"))?;
            Ok(PolicyDocument::Observe { scoring })
        }
        "challenge" => {
            for key in object.keys() {
                if key != "mode" && key != "challenge" && key != "scoring" {
                    return Err(validation(format!("unsupported policy field '{key}'")));
                }
            }
            let challenge_value = object
                .get("challenge")
                .ok_or_else(|| validation("challenge policy requires 'challenge'"))?;
            let challenge = parse_challenge_policy(challenge_value)?;
            let scoring = parse_scoring_policy(object.get("scoring"))?;
            Ok(PolicyDocument::Challenge { challenge, scoring })
        }
        other => Err(validation(format!("unsupported policy mode '{other}'"))),
    }
}

fn parse_scoring_policy(value: Option<&Value>) -> Result<Option<ScoringRule>, BackendError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let scoring: ScoringRule = serde_json::from_value(value.clone())
        .map_err(|e| validation(format!("invalid scoring policy: {e}")))?;
    scoring.validate().map_err(validation)?;
    Ok(Some(scoring))
}

fn parse_challenge_policy(value: &Value) -> Result<ChallengePolicy, BackendError> {
    let object = value
        .as_object()
        .ok_or_else(|| validation("challenge policy must be a JSON object"))?;
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "trigger" | "paths" | "risk_threshold" | "difficulty" | "variant"
        ) {
            return Err(validation(format!(
                "unsupported challenge policy field '{key}'"
            )));
        }
    }
    let trigger = match object.get("trigger") {
        Some(Value::String(value)) if value == "managed" => ChallengeTrigger::Managed,
        Some(Value::String(value)) if value == "always" => ChallengeTrigger::Always,
        Some(Value::String(value)) => {
            return Err(validation(format!(
                "unsupported challenge trigger '{value}' (expected 'managed' or 'always')"
            )))
        }
        Some(_) => return Err(validation("challenge trigger must be a string")),
        None => return Err(validation("challenge policy requires 'trigger'")),
    };
    let paths_value = object
        .get("paths")
        .ok_or_else(|| validation("challenge policy requires 'paths'"))?;
    let paths_array = paths_value
        .as_array()
        .ok_or_else(|| validation("challenge paths must be an array"))?;
    if paths_array.is_empty() || paths_array.len() > MAX_SCOPE_PATTERNS {
        return Err(validation(format!(
            "challenge paths must contain 1..={MAX_SCOPE_PATTERNS} patterns"
        )));
    }
    let mut paths = Vec::with_capacity(paths_array.len());
    for value in paths_array {
        let Some(path) = value.as_str() else {
            return Err(validation("challenge paths must be strings"));
        };
        validate_scope_pattern(path)
            .map_err(|e| validation(format!("invalid challenge path: {e}")))?;
        paths.push(path.to_owned());
    }
    let risk_threshold = match object.get("risk_threshold") {
        None => None,
        Some(Value::Number(number)) => {
            let value = number
                .as_f64()
                .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
                .ok_or_else(|| validation("challenge risk_threshold must be between 0 and 1"))?;
            Some(value)
        }
        Some(_) => {
            return Err(validation("challenge risk_threshold must be a number"));
        }
    };
    let difficulty = match object.get("difficulty") {
        None => None,
        Some(Value::String(value)) if value == "easy" => Some(Difficulty::Easy),
        Some(Value::String(value)) if value == "standard" => Some(Difficulty::Standard),
        Some(Value::String(value)) => {
            return Err(validation(format!(
                "unsupported challenge difficulty '{value}'"
            )))
        }
        Some(_) => return Err(validation("challenge difficulty must be a string")),
    };
    let variant = match object.get("variant") {
        None => None,
        Some(Value::Number(number)) => {
            let value = number
                .as_u64()
                .filter(|value| *value < 8)
                .ok_or_else(|| validation("challenge variant must be an integer 0..=7"))?;
            Some(value as u8)
        }
        Some(_) => return Err(validation("challenge variant must be an integer 0..=7")),
    };
    let policy = ChallengePolicy {
        trigger,
        paths,
        risk_threshold,
        difficulty,
        variant,
    };
    policy.rule().validate().map_err(validation)?;
    Ok(policy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn observe_policy_stays_exact() {
        assert_eq!(
            validate_policy_document(&json!({"mode": "observe"})).unwrap(),
            json!({"mode": "observe"})
        );
        assert!(validate_policy_document(&json!({"mode": "observe", "extra": 1})).is_err());
        assert!(validate_policy_document(&json!({"mode": "other"})).is_err());

        let scored = json!({"mode": "observe", "scoring": {"ttl_secs": 120}});
        let parsed = parse_policy_document(&scored).unwrap();
        let rule = parsed.scoring_rule().unwrap();
        assert_eq!(rule.ttl_secs, 120);
        assert_eq!(rule.decay_half_life_secs, 30);
        assert!(
            validate_policy_document(&json!({"mode": "observe", "scoring": {"ttl_secs": 0}}))
                .is_err()
        );
        assert!(
            validate_policy_document(&json!({"mode": "observe", "scoring": {"extra": true}}))
                .is_err()
        );
    }

    #[test]
    fn validates_challenge_policy_fields() {
        let doc = json!({
            "mode": "challenge",
            "challenge": {
                "trigger": "managed",
                "paths": ["/checkout/*", "/account/settings"],
                "risk_threshold": 0.4,
                "difficulty": "easy",
                "variant": 7
            }
        });
        let normalized = validate_policy_document(&doc).unwrap();
        let parsed = parse_policy_document(&normalized).unwrap();
        let challenge = parsed.challenge_policy().unwrap();
        assert_eq!(challenge.difficulty(), Difficulty::Easy);
        assert_eq!(challenge.variant, Some(7));
        assert_eq!(challenge.rule().paths.len(), 2);

        let mut bad_scope = doc.clone();
        bad_scope["challenge"]["paths"] = json!(["relative"]);
        assert!(validate_policy_document(&bad_scope).is_err());

        let mut bad_threshold = doc.clone();
        bad_threshold["challenge"]["risk_threshold"] = json!(1.5);
        assert!(validate_policy_document(&bad_threshold).is_err());

        let mut bad_variant = doc.clone();
        bad_variant["challenge"]["variant"] = json!(8);
        assert!(validate_policy_document(&bad_variant).is_err());

        let mut extra = doc.clone();
        extra["challenge"]["extra"] = json!(true);
        assert!(validate_policy_document(&extra).is_err());

        let mut empty_paths = doc;
        empty_paths["challenge"]["paths"] = json!([]);
        assert!(validate_policy_document(&empty_paths).is_err());
    }
}
