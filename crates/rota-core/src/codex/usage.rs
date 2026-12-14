//! Maps Codex's `wham/usage` response to Rota's usage meters.

use chrono::{DateTime, SecondsFormat};
use serde_json::Value;

use crate::usage::{ResetCredits, Usage, UsageLimit};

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
    let reset_credits = v
        .pointer("/rate_limit_reset_credits/available_count")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
        .map(|n| ResetCredits { available: u32::try_from(n).unwrap_or(u32::MAX), expires: vec![] });
    (Usage { limits, extra_usage_enabled: false, fetched_at, reset_credits }, plan)
}

/// When each available reset in a `rate-limit-reset-credits` list runs out, soonest first.
/// Credits in any other status, or without an expiry, are left out.
pub fn reset_expiries(v: &Value) -> Vec<String> {
    let mut out: Vec<(Option<i64>, String)> = v
        .get("credits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("status").and_then(Value::as_str) == Some("available"))
        .filter_map(|c| c.get("expires_at")?.as_str())
        .map(|s| (DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis()), s.to_string()))
        .collect();
    // Dates that don't parse go last, in text order.
    out.sort_by(|a, b| (a.0.is_none(), a.0, &a.1).cmp(&(b.0.is_none(), b.0, &b.1)));
    out.into_iter().map(|(_, s)| s).collect()
}

/// What happened when a banked reset was used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetResult {
    Reset,
    NothingToReset,
    NoCredit,
    AlreadyRedeemed,
}

impl ResetResult {
    /// Reads the `code` in a consume response. `None` for a code Rota doesn't know.
    pub fn from_consume(v: &Value) -> Option<Self> {
        Some(match v.get("code")?.as_str()? {
            "reset" => Self::Reset,
            "nothing_to_reset" => Self::NothingToReset,
            "no_credit" => Self::NoCredit,
            "already_redeemed" => Self::AlreadyRedeemed,
            _ => return None,
        })
    }

    /// What to tell the person.
    pub fn message(self) -> &'static str {
        match self {
            Self::Reset => "Limits back to 100%",
            Self::NothingToReset => "Nothing to reset yet",
            Self::NoCredit => "No resets left",
            Self::AlreadyRedeemed => "That reset was already used",
        }
    }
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

    #[test]
    fn banked_resets_come_from_the_usage_count() {
        let v = json!({"rate_limit_reset_credits": {"available_count": 2, "applicable_available_count": 2}});
        assert_eq!(from_wham(&v, 0).0.reset_credits, Some(ResetCredits { available: 2, expires: vec![] }));
        assert_eq!(from_wham(&json!({"rate_limit_reset_credits": {"available_count": 0}}), 0).0.reset_credits, None);
        assert_eq!(from_wham(&json!({"rate_limit_reset_credits": null}), 0).0.reset_credits, None);
        assert_eq!(from_wham(&json!({"plan_type": "plus"}), 0).0.reset_credits, None);
    }

    #[test]
    fn reset_list_keeps_available_credits_soonest_first() {
        let v = json!({"available_count": 3, "total_earned_count": 9, "credits": [
            {"id": "a", "reset_type": "codex_rate_limits", "status": "available", "granted_at": "2026-12-01T00:00:00Z", "expires_at": "2027-01-20T10:00:00.123456Z"},
            {"id": "b", "reset_type": "codex_rate_limits", "status": "redeemed", "granted_at": "2026-12-01T00:00:00Z", "expires_at": "2026-12-15T00:00:00Z"},
            {"id": "c", "reset_type": "codex_rate_limits", "status": "available", "granted_at": "2026-12-01T00:00:00Z", "expires_at": "2026-12-20T09:00:00+01:00", "title": "t"},
            {"id": "d", "reset_type": "codex_rate_limits", "status": "available", "granted_at": "2026-12-01T00:00:00Z", "expires_at": null},
            {"id": "e", "reset_type": "codex_rate_limits", "status": "available", "granted_at": "2026-12-01T00:00:00Z"},
            {"id": "f", "reset_type": "other", "status": "redeeming", "granted_at": "x", "expires_at": "2026-12-16T00:00:00Z"},
            {"id": "g", "reset_type": "other", "status": "some_new_status", "granted_at": "x", "expires_at": "2026-12-16T00:00:00Z"},
            {"id": "h", "status": "available", "expires_at": "not a date"}]});
        assert_eq!(reset_expiries(&v), ["2026-12-20T09:00:00+01:00", "2027-01-20T10:00:00.123456Z", "not a date"]);
        assert!(reset_expiries(&json!({})).is_empty());
        assert!(reset_expiries(&json!({"credits": null})).is_empty());
    }

    #[test]
    fn every_consume_code_maps_to_a_plain_result() {
        let r = |code: &str| ResetResult::from_consume(&json!({"code": code, "windows_reset": 2}));
        assert_eq!(r("reset").map(ResetResult::message), Some("Limits back to 100%"));
        assert_eq!(r("nothing_to_reset").map(ResetResult::message), Some("Nothing to reset yet"));
        assert_eq!(r("no_credit").map(ResetResult::message), Some("No resets left"));
        assert_eq!(r("already_redeemed").map(ResetResult::message), Some("That reset was already used"));
        assert_eq!(r("something_new"), None);
        assert_eq!(ResetResult::from_consume(&json!({"windows_reset": 1})), None);
    }
}
