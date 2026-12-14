//! Decides which notifications are due. Every alert has a key naming exactly what it's
//! about (the account, the limit and that limit's window, or the login's expiry), and
//! [`Notified`] remembers sent keys, so each one goes out once.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::error::{Error, Result};
use crate::rota::AccountView;
use crate::settings::Settings;
use crate::store::Tool;
use crate::usage::UsageLimit;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Usage older than this is too stale to warn about (e.g. right after start-up).
const FRESH_FOR: i64 = HOUR;
const FORGET_AFTER: i64 = 14 * DAY;

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub key: String,
    pub title: String,
    pub body: String,
}

pub fn due(accounts: &[AccountView], settings: &Settings, now: i64) -> Vec<Alert> {
    let mut out = vec![];
    for live in accounts.iter().filter(|v| v.is_live) {
        usage_alerts(live, accounts, settings, now, &mut out);
    }
    if settings.notify_login {
        for v in accounts {
            login_alert(v, settings, now, &mut out);
        }
    }
    out
}

fn usage_alerts(live: &AccountView, all: &[AccountView], settings: &Settings, now: i64, out: &mut Vec<Alert>) {
    let a = &live.account;
    let Some(usage) = a.last_usage.as_ref().filter(|u| now - u.fetched_at <= FRESH_FOR) else { return };
    let threshold = settings.usage_threshold as f64;
    let name = settings.shown(&a.name);
    for l in &usage.limits {
        let resets = l.resets_at.as_deref().and_then(parse_iso_ms);
        if resets.is_some_and(|t| t <= now) {
            continue;
        }
        let window = l.resets_at.as_deref().unwrap_or("");
        let when = resets.map(|t| format!("It resets {}.", in_time(t - now))).unwrap_or_default();
        let best = most_room(all, a.tool, now).filter(|(_, p)| *p < threshold);
        if settings.notify_limit && l.percent >= 100.0 {
            let tip = best
                .map(|(n, p)| format!(" Switch to {} ({p:.0}% used) from the Rota menu.", settings.shown(&n)))
                .unwrap_or_default();
            out.push(Alert {
                key: format!("limit:{}:{}:{window}", a.id, l.kind),
                title: format!("{name} hit {}", limit_name(l)),
                body: format!("{when}{tip}").trim().to_string(),
            });
        } else if settings.notify_usage && l.percent >= threshold && l.percent < 100.0 {
            let tip = best.map(|(n, p)| format!(" {} has the most room ({p:.0}% used).", settings.shown(&n))).unwrap_or_default();
            out.push(Alert {
                key: format!("usage:{}:{}:{window}", a.id, l.kind),
                title: format!("{name} is at {:.0}% of {}", l.percent, limit_name(l)),
                body: format!("{when}{tip}").trim().to_string(),
            });
        }
    }
}

/// The idle account of the same tool with the lowest peak usage that can still be
/// switched to.
fn most_room(all: &[AccountView], tool: Tool, now: i64) -> Option<(String, f64)> {
    all.iter()
        .filter(|v| v.account.tool == tool && !v.is_live && v.account.refresh_expires_at.is_none_or(|t| t > now))
        .filter_map(|v| {
            let u = v.account.last_usage.as_ref()?;
            Some((v.account.name.clone(), u.limits.iter().map(|l| l.percent).fold(0.0, f64::max)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn login_alert(v: &AccountView, settings: &Settings, now: i64, out: &mut Vec<Alert>) {
    let a = &v.account;
    let Some(t) = a.refresh_expires_at else { return };
    let name = settings.shown(&a.name);
    let left = t - now;
    let (stage, title, body) = if left <= 0 {
        ("expired", format!("{name} is signed out"), "Its login ran out. Open Rota and choose Sign in to use it again.".to_string())
    } else if left <= DAY {
        ("1d", format!("{name} needs a new sign-in today"), "Its login runs out within a day. Open Rota and choose Sign in again.".to_string())
    } else if left <= 5 * DAY {
        let days = left / DAY;
        (
            "5d",
            format!("{name} needs a new sign-in soon"),
            format!("Its login runs out in {days} {}. Open Rota and choose Sign in again.", if days == 1 { "day" } else { "days" }),
        )
    } else {
        return;
    };
    out.push(Alert { key: format!("login:{}:{stage}:{t}", a.id), title, body });
}

fn limit_name(l: &UsageLimit) -> &'static str {
    match l.kind.as_str() {
        "session" => "its session limit",
        "weekly_all" => "its weekly limit",
        "weekly_opus" => "its weekly Opus limit",
        "weekly_sonnet" => "its weekly Sonnet limit",
        "weekly_scoped" => "a weekly model limit",
        "grok_weekly" => "its weekly limit",
        "grok_monthly" => "its monthly limit",
        "grok_usage" => "its usage limit",
        "codex_5h" => "its 5-hour limit",
        "codex_weekly" => "its weekly limit",
        "codex_monthly" => "its monthly limit",
        "codex_usage" => "its usage limit",
        _ => "a usage limit",
    }
}

fn in_time(ms: i64) -> String {
    let mins = (ms + MINUTE - 1) / MINUTE;
    if mins < 60 {
        format!("in {mins}m")
    } else if ms < DAY {
        format!("in {}h {}m", mins / 60, mins % 60)
    } else {
        let days = (ms + DAY / 2) / DAY;
        format!("in {days} {}", if days == 1 { "day" } else { "days" })
    }
}

/// Parse an ISO 8601 timestamp like `2026-11-27T15:00:00.123+01:00` to ms since epoch.
pub fn parse_iso_ms(s: &str) -> Option<i64> {
    let num = |from: usize, to: usize| s.get(from..to)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, sec) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let mut rest = s.get(19..)?;
    let mut frac_ms = 0;
    if let Some(r) = rest.strip_prefix('.') {
        let digits = r.len() - r.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        frac_ms = format!("{:0<3}", &r[..digits.min(3)]).parse().ok()?;
        rest = &r[digits..];
    }
    let offset_min = match rest {
        "" | "Z" | "z" => 0,
        o if o.len() == 6 && (o.starts_with('+') || o.starts_with('-')) => {
            let sign = if o.starts_with('-') { -1 } else { 1 };
            sign * (o.get(1..3)?.parse::<i64>().ok()? * 60 + o.get(4..6)?.parse::<i64>().ok()?)
        }
        _ => return None,
    };
    let secs = days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec - offset_min * 60;
    Some(secs * 1000 + frac_ms)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The alerts already sent, kept in `notified.json` so a restart doesn't repeat them.
#[derive(Debug, Clone)]
pub struct Notified {
    path: PathBuf,
}

impl Notified {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_path() -> Result<PathBuf> {
        Ok(dirs::data_dir().ok_or(Error::NoHome)?.join("Rota").join("notified.json"))
    }

    /// Keep only alerts not sent before and remember them as sent.
    pub fn take_new(&self, alerts: Vec<Alert>, now: i64) -> Result<Vec<Alert>> {
        let mut sent: HashMap<String, i64> = std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let before = sent.len();
        sent.retain(|_, at| now - *at < FORGET_AFTER);
        let fresh: Vec<Alert> = alerts.into_iter().filter(|a| !sent.contains_key(&a.key)).collect();
        if fresh.is_empty() && sent.len() == before {
            return Ok(fresh);
        }
        for a in &fresh {
            sent.insert(a.key.clone(), now);
        }
        let bytes = serde_json::to_vec_pretty(&sent).expect("a map always serializes");
        crate::live::atomic_write(&self.path, &bytes)?;
        Ok(fresh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Account;
    use crate::usage::Usage;

    const NOW: i64 = 1_800_000_000_000;

    fn iso(ms: i64) -> String {
        let (secs, frac) = (ms.div_euclid(1000), ms.rem_euclid(1000));
        let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
        // civil_from_days, the inverse of days_from_civil.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{frac:03}Z", rem / 3600, rem % 3600 / 60, rem % 60)
    }

    fn view(name: &str, live: bool, limits: &[(&str, f64)], refresh_in: Option<i64>) -> AccountView {
        AccountView {
            account: Account {
                id: name.to_lowercase(),
                tool: Tool::Claude,
                name: name.into(),
                color: "teal".into(),
                account_uuid: name.into(),
                email: format!("{name}@x.com"),
                org_name: None,
                plan: None,
                oauth_account: serde_json::json!({}),
                login_expires_at: None,
                refresh_expires_at: refresh_in.map(|d| NOW + d),
                last_usage: Some(Usage {
                    limits: limits
                        .iter()
                        .map(|(kind, percent)| UsageLimit {
                            kind: (*kind).into(),
                            group: "session".into(),
                            percent: *percent,
                            severity: None,
                            resets_at: Some(iso(NOW + 2 * HOUR)),
                        })
                        .collect(),
                    extra_usage_enabled: false,
                    fetched_at: NOW - MINUTE,
                    reset_credits: None,
                }),
                added_at: 0,
            },
            is_live: live,
        }
    }

    /// Keys without the window/expiry part, which holds a timestamp.
    fn keys(alerts: &[Alert]) -> Vec<String> {
        alerts.iter().map(|a| a.key.splitn(4, ':').take(3).collect::<Vec<_>>().join(":")).collect()
    }

    #[test]
    fn parses_iso_timestamps() {
        assert_eq!(parse_iso_ms("1970-01-02T00:00:00.250Z"), Some(DAY + 250));
        assert_eq!(parse_iso_ms("2026-11-27T16:00:00+01:00"), parse_iso_ms("2026-11-27T15:00:00Z"));
        assert_eq!(parse_iso_ms("2026-11-27T15:00:00.123456+00:00"), parse_iso_ms("2026-11-27T15:00:00.123Z"));
        let leap = parse_iso_ms("2024-03-01T00:00:00Z").unwrap() - parse_iso_ms("2024-02-28T00:00:00Z").unwrap();
        assert_eq!(leap, 2 * DAY);
        assert_eq!(parse_iso_ms(&iso(NOW + 1234)), Some(NOW + 1234));
        assert_eq!(parse_iso_ms("soon"), None);
    }

    #[test]
    fn warns_about_the_live_account_once_per_window() {
        let dir = tempfile::tempdir().unwrap();
        let notified = Notified::new(dir.path().join("notified.json"));
        let accounts = [view("Work", true, &[("session", 84.0), ("weekly_all", 30.0)], None), view("Home", false, &[("session", 12.0)], None)];

        let alerts = due(&accounts, &Settings::default(), NOW);
        assert_eq!(keys(&alerts), ["usage:work:session"]);
        assert_eq!(alerts[0].title, "Work is at 84% of its session limit");
        assert_eq!(alerts[0].body, "It resets in 2h 0m. Home has the most room (12% used).");

        assert_eq!(notified.take_new(alerts.clone(), NOW).unwrap().len(), 1);
        assert!(notified.take_new(alerts, NOW + MINUTE).unwrap().is_empty());
    }

    #[test]
    fn limit_hit_suggests_a_usable_account() {
        let accounts = [
            view("Work", true, &[("session", 100.0)], None),
            view("Old", false, &[("session", 0.0)], Some(-DAY)),
            view("Home", false, &[("session", 40.0)], None),
        ];
        let alerts = due(&accounts, &Settings::default(), NOW);
        assert_eq!(keys(&alerts), ["limit:work:session", "login:old:expired"]);
        assert_eq!(alerts[0].title, "Work hit its session limit");
        assert_eq!(alerts[0].body, "It resets in 2h 0m. Switch to Home (40% used) from the Rota menu.");
    }

    #[test]
    fn hidden_details_mask_every_name() {
        let accounts = [view("Work", true, &[("session", 100.0)], None), view("Home", false, &[("session", 40.0)], Some(-DAY))];
        let hidden = Settings { hide_details: true, ..Settings::default() };
        let alerts = due(&accounts, &hidden, NOW);
        assert_eq!(keys(&alerts), ["limit:work:session", "login:home:expired"]);
        for a in &alerts {
            assert!(!a.title.contains("Work") && !a.title.contains("Home"), "{a:?}");
            assert!(!a.body.contains("Work") && !a.body.contains("Home"), "{a:?}");
        }
        assert_eq!(alerts[1].title, "******** is signed out");
    }

    #[test]
    fn stays_quiet_when_it_should() {
        let quiet = Settings { notify_usage: false, notify_limit: false, notify_login: false, ..Settings::default() };
        let busy = [view("Work", true, &[("session", 100.0), ("weekly_all", 90.0)], Some(-DAY))];
        assert!(due(&busy, &quiet, NOW).is_empty());

        assert!(due(&[view("Work", true, &[("session", 60.0)], None)], &Settings::default(), NOW).is_empty());
        assert!(due(&[view("Idle", false, &[("session", 95.0)], None)], &Settings::default(), NOW).is_empty());

        let mut stale = view("Work", true, &[("session", 95.0)], None);
        stale.account.last_usage.as_mut().unwrap().fetched_at = NOW - 2 * HOUR;
        assert!(due(&[stale], &Settings::default(), NOW).is_empty());
    }

    fn grok(mut v: AccountView) -> AccountView {
        v.account.tool = Tool::Grok;
        v.account.id = format!("grok-{}", v.account.id);
        v
    }

    #[test]
    fn each_live_account_gets_its_own_warnings_and_suggestions() {
        let accounts = [
            view("Work", true, &[("session", 84.0)], None),
            view("Home", false, &[("session", 10.0)], None),
            grok(view("Sam", true, &[("grok_weekly", 90.0)], None)),
            grok(view("Pal", false, &[("grok_weekly", 30.0)], None)),
        ];
        let alerts = due(&accounts, &Settings::default(), NOW);
        assert_eq!(keys(&alerts), ["usage:work:session", "usage:grok-sam:grok_weekly"]);
        assert_eq!(alerts[0].body, "It resets in 2h 0m. Home has the most room (10% used).");
        assert_eq!(alerts[1].title, "Sam is at 90% of its weekly limit");
        assert_eq!(alerts[1].body, "It resets in 2h 0m. Pal has the most room (30% used).");
    }

    #[test]
    fn grok_limit_names_and_no_cross_tool_suggestions() {
        let accounts = [grok(view("Sam", true, &[("grok_monthly", 100.0)], None)), view("Home", false, &[("session", 0.0)], None)];
        let alerts = due(&accounts, &Settings::default(), NOW);
        assert_eq!(alerts[0].title, "Sam hit its monthly limit");
        assert_eq!(alerts[0].body, "It resets in 2h 0m.");
        let usage = [grok(view("Sam", true, &[("grok_usage", 85.0)], None))];
        assert_eq!(due(&usage, &Settings::default(), NOW)[0].title, "Sam is at 85% of its usage limit");
    }

    #[test]
    fn login_warnings_step_down_to_expired() {
        let stage = |refresh_in: i64| {
            due(&[view("Work", false, &[], Some(refresh_in))], &Settings::default(), NOW)
                .first()
                .map(|a| (a.key.split(':').nth(2).unwrap().to_string(), a.body.clone()))
        };
        assert_eq!(stage(10 * DAY), None);
        assert_eq!(stage(3 * DAY + HOUR), Some(("5d".into(), "Its login runs out in 3 days. Open Rota and choose Sign in again.".into())));
        assert_eq!(stage(12 * HOUR).unwrap().0, "1d");
        assert_eq!(stage(-HOUR).unwrap().0, "expired");
    }
}
