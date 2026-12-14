//! Maps Grok Build's billing response to Rota's usage meters.

use serde_json::Value;

use crate::usage::{Usage, UsageLimit};

/// A billing number: `{"val": cents}` where the cents may be a number or, from proto3
/// JSON, a string. A missing or `{}` value is zero.
fn cents(v: Option<&Value>) -> f64 {
    match v.and_then(|v| v.get("val")) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// The usage meters and the plan name. Without a `config` (team-managed usage, or an
/// error body) there's no meter, but the plan can still be known.
pub fn from_billing(v: &Value, fetched_at: i64) -> (Usage, Option<String>) {
    let plan = v.get("subscriptionTier").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
    let mut limits = vec![];
    if let Some(config) = v.get("config").filter(|c| c.is_object()) {
        let limit = cents(config.get("monthlyLimit"));
        let percent = match config.get("creditUsagePercent").and_then(Value::as_f64) {
            Some(p) => p,
            None if limit > 0.0 => cents(config.get("used")) / limit * 100.0,
            None => 0.0,
        }
        .clamp(0.0, 100.0);
        let (kind, group) = match config.pointer("/currentPeriod/periodType").and_then(Value::as_str) {
            Some("USAGE_PERIOD_TYPE_WEEKLY") => ("grok_weekly", "weekly"),
            Some("USAGE_PERIOD_TYPE_MONTHLY") => ("grok_monthly", "monthly"),
            _ => ("grok_usage", "usage"),
        };
        let resets_at = config
            .pointer("/currentPeriod/end")
            .or_else(|| config.get("billingPeriodEnd"))
            .and_then(Value::as_str)
            .map(String::from);
        limits.push(UsageLimit { kind: kind.into(), group: group.into(), percent, severity: None, resets_at });
    }
    let extra_usage_enabled = v.get("onDemandEnabled").and_then(Value::as_bool).unwrap_or(false);
    (Usage { limits, extra_usage_enabled, fetched_at, reset_credits: None }, plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn weekly_meter_with_plan_and_reset() {
        let v = json!({"config": {"creditUsagePercent": 37.5, "currentPeriod": {"periodType": "USAGE_PERIOD_TYPE_WEEKLY", "end": "2026-12-09T00:00:00Z"},
            "billingPeriodEnd": "2026-12-31T00:00:00Z"}, "onDemandEnabled": true, "subscriptionTier": "SuperGrok"});
        let (u, plan) = from_billing(&v, 9);
        assert_eq!(plan.as_deref(), Some("SuperGrok"));
        assert!(u.extra_usage_enabled);
        assert_eq!(u.fetched_at, 9);
        assert_eq!(u.limits.len(), 1);
        let l = &u.limits[0];
        assert_eq!((l.kind.as_str(), l.group.as_str(), l.percent), ("grok_weekly", "weekly", 37.5));
        assert_eq!(l.resets_at.as_deref(), Some("2026-12-09T00:00:00Z"));
    }

    #[test]
    fn monthly_meter_falls_back_to_the_billing_period_end() {
        let v = json!({"config": {"creditUsagePercent": 250, "currentPeriod": {"periodType": "USAGE_PERIOD_TYPE_MONTHLY"}, "billingPeriodEnd": "2026-12-31T00:00:00Z"}});
        let l = &from_billing(&v, 0).0.limits[0];
        assert_eq!((l.kind.as_str(), l.percent), ("grok_monthly", 100.0));
        assert_eq!(l.resets_at.as_deref(), Some("2026-12-31T00:00:00Z"));
    }

    #[test]
    fn percent_comes_from_cents_when_missing() {
        let v = json!({"config": {"monthlyLimit": {"val": 2000}, "used": {"val": "500"}}});
        let l = &from_billing(&v, 0).0.limits[0];
        assert_eq!((l.kind.as_str(), l.group.as_str(), l.percent), ("grok_usage", "usage", 25.0));
        assert_eq!(l.resets_at, None);
    }

    #[test]
    fn empty_cents_mean_zero() {
        let v = json!({"config": {"monthlyLimit": {"val": 2000}, "used": {}}});
        assert_eq!(from_billing(&v, 0).0.limits[0].percent, 0.0);
        let v = json!({"config": {"monthlyLimit": {}, "used": {"val": 5}}});
        assert_eq!(from_billing(&v, 0).0.limits[0].percent, 0.0);
    }

    #[test]
    fn no_config_means_no_meter() {
        let (u, plan) = from_billing(&json!({"subscriptionTier": "Free"}), 0);
        assert!(u.limits.is_empty());
        assert_eq!(plan.as_deref(), Some("Free"));
        assert!(from_billing(&json!({}), 0).0.limits.is_empty());
    }
}
