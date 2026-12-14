use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimit {
    /// e.g. "session", "weekly_all", "weekly_opus"
    pub kind: String,
    /// e.g. "session", "weekly"
    pub group: String,
    /// 0-100
    pub percent: f64,
    /// "normal", "warning", ... as Anthropic reports it
    pub severity: Option<String>,
    /// ISO 8601
    pub resets_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub limits: Vec<UsageLimit>,
    pub extra_usage_enabled: bool,
    pub fetched_at: i64,
    /// Codex's banked resets. Missing in accounts saved before Rota showed them.
    #[serde(default)]
    pub reset_credits: Option<ResetCredits>,
}

/// Resets the account has banked. Each one puts the limits back to 100% once.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResetCredits {
    pub available: u32,
    /// When each available reset runs out, ISO 8601, soonest first. Empty when the list
    /// couldn't be read.
    #[serde(default)]
    pub expires: Vec<String>,
}

impl Usage {
    /// Parse `/api/oauth/usage`. Prefers the `limits` list; falls back to the older
    /// `five_hour` / `seven_day*` fields.
    pub fn from_api(v: &Value, fetched_at: i64) -> Self {
        let mut limits: Vec<UsageLimit> = v
            .get("limits")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|l| {
                        Some(UsageLimit {
                            kind: l.get("kind")?.as_str()?.into(),
                            group: l.get("group").and_then(Value::as_str).unwrap_or("other").into(),
                            percent: l.get("percent").and_then(Value::as_f64).unwrap_or(0.0),
                            severity: l.get("severity").and_then(Value::as_str).map(String::from),
                            resets_at: l.get("resets_at").and_then(Value::as_str).map(String::from),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        if limits.is_empty() {
            for (key, kind, group) in [
                ("five_hour", "session", "session"),
                ("seven_day", "weekly_all", "weekly"),
                ("seven_day_opus", "weekly_opus", "weekly"),
                ("seven_day_sonnet", "weekly_sonnet", "weekly"),
            ] {
                if let Some(w) = v.get(key).filter(|w| w.is_object()) {
                    limits.push(UsageLimit {
                        kind: kind.into(),
                        group: group.into(),
                        percent: w.get("utilization").and_then(Value::as_f64).unwrap_or(0.0),
                        severity: None,
                        resets_at: w.get("resets_at").and_then(Value::as_str).map(String::from),
                    });
                }
            }
        }

        let extra_usage_enabled = v
            .pointer("/extra_usage/is_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        Self { limits, extra_usage_enabled, fetched_at, reset_credits: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_limits_list() {
        let v = json!({"limits":[{"kind":"session","group":"session","percent":12,"severity":"normal","resets_at":"2026-11-27T12:40:00Z"}],"extra_usage":{"is_enabled":true}});
        let u = Usage::from_api(&v, 5);
        assert_eq!(u.limits.len(), 1);
        assert_eq!(u.limits[0].percent, 12.0);
        assert!(u.extra_usage_enabled);
    }

    #[test]
    fn falls_back_to_window_fields() {
        let v = json!({"five_hour":{"utilization":40.0,"resets_at":"x"},"seven_day":{"utilization":3.0},"seven_day_opus":null});
        let u = Usage::from_api(&v, 0);
        assert_eq!(u.limits.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(), ["session", "weekly_all"]);
    }

    #[test]
    fn usage_saved_before_reset_credits_still_loads() {
        let old = json!({"limits": [{"kind": "codex_5h", "group": "session", "percent": 5.0, "severity": null, "resetsAt": null}],
            "extraUsageEnabled": false, "fetchedAt": 7});
        let u: Usage = serde_json::from_value(old).unwrap();
        assert_eq!((u.fetched_at, u.reset_credits), (7, None));
        let with = json!({"limits": [], "extraUsageEnabled": false, "fetchedAt": 1, "resetCredits": {"available": 2}});
        let u: Usage = serde_json::from_value(with).unwrap();
        assert_eq!(u.reset_credits, Some(ResetCredits { available: 2, expires: vec![] }));
    }
}
