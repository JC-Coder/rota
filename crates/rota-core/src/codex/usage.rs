//! Maps Codex's `wham/usage` response to Rota's usage meters.

use chrono::{DateTime, SecondsFormat};
use serde_json::Value;

use crate::usage::{Usage, UsageLimit};

const FIVE_HOURS: i64 = 18_000;
const WEEK: i64 = 604_800;
const MONTH: i64 = 2_592_000;

/// A window's name comes from its length, since the response doesn't name them.
fn kind_for(window_seconds: Option<i64>) -> (&'static str, &'static str) {
    match window_seconds {
        Some(FIVE_HOURS) => ("codex_5h", "session"),
        Some(WEEK) => ("codex_weekly", "weekly"),
        Some(MONTH) => ("codex_monthly", "monthly"),
        _ => ("codex_usage", "usage"),
    }
}

fn limit(window: &Value, fetched_at: i64) -> Option<UsageLimit> {
    if !window.is_object() {
        return None;
    }
    let (kind, group) = kind_for(window.get("limit_window_seconds").and_then(Value::as_i64));
    let reset_ms = window
        .get("reset_at")
        .and_then(Value::as_i64)
        .map(|s| s * 1000)
        .or_else(|| window.get("reset_after_seconds").and_then(Value::as_i64).map(|s| fetched_at + s * 1000));
    let resets_at = reset_ms
        .and_then(DateTime::from_timestamp_millis)
        .map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true));
    Some(UsageLimit {
        kind: kind.into(),
        group: group.into(),
        percent: window.get("used_percent").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 100.0),
        severity: None,
        resets_at,
    })
}

/// "plus" becomes "Plus", "self_serve_business_usage_based" becomes "Self Serve Business Usage Based".
pub fn plan_label(plan_type: &str) -> Option<String> {
    let words: Vec<String> = plan_type
        .split(['_', '-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect()).unwrap_or_default()
        })
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The usage meters and the plan name. Without a `rate_limit` there's no meter, but the
/// plan can still be known.
pub fn from_wham(v: &Value, fetched_at: i64) -> (Usage, Option<String>) {
    let plan = v.get("plan_type").and_then(Value::as_str).and_then(plan_label);
    let limits = ["primary_window", "secondary_window"]
        .iter()
        .filter_map(|k| limit(v.pointer(&format!("/rate_limit/{k}"))?, fetched_at))
        .collect();
    (Usage { limits, extra_usage_enabled: false, fetched_at }, plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plus_has_a_five_hour_and_a_weekly_window() {
        let v = json!({"plan_type": "plus", "email": "a@b.c", "rate_limit": {
            "primary_window": {"used_percent": 12.5, "limit_window_seconds": 18000, "reset_after_seconds": 100, "reset_at": 1_800_000_000},
            "secondary_window": {"used_percent": 40, "limit_window_seconds": 604800, "reset_after_seconds": 200, "reset_at": 1_800_100_000}}});
        let (u, plan) = from_wham(&v, 9);
        assert_eq!(plan.as_deref(), Some("Plus"));
        assert_eq!(u.fetched_at, 9);
        assert!(!u.extra_usage_enabled);
        assert_eq!(u.limits.len(), 2);
        let (a, b) = (&u.limits[0], &u.limits[1]);
        assert_eq!((a.kind.as_str(), a.group.as_str(), a.percent), ("codex_5h", "session", 12.5));
        assert_eq!(a.resets_at.as_deref(), Some("2027-01-15T08:00:00Z"));
        assert_eq!((b.kind.as_str(), b.group.as_str(), b.percent), ("codex_weekly", "weekly", 40.0));
        assert_eq!(b.resets_at.as_deref(), Some("2027-01-16T11:46:40Z"));
    }

    #[test]
    fn go_has_one_thirty_day_window() {
        let v = json!({"plan_type": "go", "rate_limit": {
            "primary_window": {"used_percent": 3, "limit_window_seconds": 2592000, "reset_after_seconds": 60, "reset_at": 1_800_000_000},
            "secondary_window": null}});
        let (u, plan) = from_wham(&v, 0);
        assert_eq!(plan.as_deref(), Some("Go"));
        assert_eq!(u.limits.len(), 1);
        assert_eq!((u.limits[0].kind.as_str(), u.limits[0].group.as_str()), ("codex_monthly", "monthly"));
    }

    #[test]
    fn no_rate_limit_means_no_meter_but_keeps_the_plan() {
        let (u, plan) = from_wham(&json!({"plan_type": "pro"}), 0);
        assert!(u.limits.is_empty());
        assert_eq!(plan.as_deref(), Some("Pro"));
        assert!(from_wham(&json!({"rate_limit": null}), 0).0.limits.is_empty());
        assert_eq!(from_wham(&json!({}), 0).1, None);
    }

    #[test]
    fn unknown_window_lengths_and_missing_reset_times() {
        let v = json!({"rate_limit": {"primary_window": {"used_percent": 250, "limit_window_seconds": 3600, "reset_after_seconds": 30}}});
        let (u, _) = from_wham(&v, 1_000_000);
        let l = &u.limits[0];
        assert_eq!((l.kind.as_str(), l.group.as_str(), l.percent), ("codex_usage", "usage", 100.0));
        assert_eq!(l.resets_at.as_deref(), Some("1970-01-01T00:17:10Z"));
    }
}
