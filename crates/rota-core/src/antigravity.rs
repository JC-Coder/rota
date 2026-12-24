//! ADR 0021. agy-auth owns snapshots. Verify the active account independently through agy.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::Duration;

use crate::api::Api;
use crate::codex::api::CodexApi;
use crate::grok::api::GrokApi;
use crate::login::now_ms;
use crate::store::{Account, StoreData, Tool};
use crate::usage::{Usage, UsageLimit};
use crate::{Error, Result, Rota, SyncOutcome};
use Error::Antigravity as Failure;

const TOOL: Tool = Tool::Antigravity;
const UPDATE: Error = Failure("Install the Antigravity CLI and check that agy is on PATH.");
const INCOMPATIBLE: Error =
    Failure("Rota could not save this Google session. Check agy login --status and update the Antigravity CLI.");
const MISSING: Error = Failure("No unique saved session in agy-auth. Save the current login or sign in again.");
const INVALID: Error = Failure("Unexpected response from the bundled Antigravity helper. Update Rota and try again.");

pub fn find_agy() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs = std::env::split_paths(&path).filter(|p| p.is_absolute()).collect::<Vec<_>>();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join("go/bin"));
    }
    if cfg!(windows)
        && let Some(dir) = std::env::var_os("APPDATA")
    {
        dirs.push(PathBuf::from(dir).join("npm"));
    }
    let extensions: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    dirs.iter()
        .flat_map(|p| extensions.iter().map(move |ext| p.join(format!("agy{ext}"))))
        .find(|p| p.is_file())
        .or_else(|| crate::signin::from_login_shell("agy"))
}

async fn run(program: &'static str, args: &[&str]) -> Result<Output> {
    let agy = tokio::task::spawn_blocking(find_agy).await.map_err(|_| UPDATE)?.ok_or(UPDATE)?;
    let mut cmd = if program == "agy-auth" {
        // Only the bundled helper has the reviewed storage patch (ADR 0022).
        let exe = std::env::current_exe()
            .map_err(|_| Failure("Cannot locate the bundled Antigravity helper."))?
            .with_file_name(format!("rota-agy-auth{}", std::env::consts::EXE_SUFFIX));
        if !exe.is_file() {
            return Err(Failure("The Antigravity helper is missing. Reinstall Rota."));
        }
        let mut helper = tokio::process::Command::new(exe);
        helper.env("AGY_AUTH_AGY_PATH", &agy);
        // The Windows CLI uses the helper's default Credential Manager entry.
        #[cfg(windows)]
        helper.env_remove("AGY_AUTH_UNIFIED");
        #[cfg(not(windows))]
        helper.env("AGY_AUTH_UNIFIED", "1");
        helper
    } else {
        tokio::process::Command::new(agy)
    };
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.args(args).stdin(Stdio::null()).kill_on_drop(true);
    if program == "agy-auth" {
        cmd.arg("--json");
    }
    let seconds = if args == ["login"] { 300 } else { 75 };
    tokio::time::timeout(Duration::from_secs(seconds), cmd.output())
        .await
        .map_err(|_| Failure("Antigravity timed out. Check your login with agy login --status."))?
        .map_err(|_| UPDATE)
}

// Never forward helper output to the UI. Only use the versioned JSON commands.
async fn helper(args: &[&str]) -> Result<Value> {
    let out = run("agy-auth", args).await?;
    if !out.status.success() {
        return Err(match args[0] {
            "add" => INCOMPATIBLE,
            "usage" => Failure("agy-auth couldn't refresh usage. Check the saved session."),
            _ => Failure("The Antigravity helper failed. Check the active login and try again."),
        });
    }
    let mut envelope: Value = serde_json::from_slice(&out.stdout).map_err(|_| INVALID)?;
    if envelope["schema_version"] != 1 || envelope["command"] != args[0] || !envelope["data"].is_object() {
        return Err(INVALID);
    }
    Ok(envelope["data"].take())
}

fn matches_email(account: &Value, email: &str) -> bool {
    account["email"].as_str().is_some_and(|e| e.eq_ignore_ascii_case(email))
}

// The helper accepts fuzzy queries and aliases. Resolve an exact, unique account before invoking it.
pub(crate) fn saved_id(list: &Value, email: &str) -> Result<String> {
    let mut rows = list["accounts"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|row| matches_email(row, email));
    let id = rows.next().and_then(|r| r["id"].as_str()).ok_or(MISSING)?;
    if rows.next().is_some() || !id.starts_with("acct_") || !id[5..].bytes().all(|b| b.is_ascii_hexdigit()) || id.len() <= 5 {
        return Err(MISSING);
    }
    Ok(id.into())
}

async fn capture(email: &str) -> Result<String> {
    let data = helper(&["add"]).await?;
    if !matches_email(&data["account"], email) || identity().await?.as_deref() != Some(email) {
        return Err(INCOMPATIBLE);
    }
    let list = helper(&["list", "--no-sync", "--no-usage"]).await?;
    let id = saved_id(&list, email)?;
    if data["account"]["id"] != id {
        return Err(INCOMPATIBLE);
    }
    Ok(id)
}

pub async fn identity() -> Result<Option<String>> {
    let out = run("agy", &["login", "--status"]).await?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.code() == Some(1) && text.contains("not signed in") {
        return Ok(None);
    }
    if out.status.success()
        && let Some(email) = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("Signed in as "))
            .and_then(|s| s.split_whitespace().next())
            .filter(|s| s.contains('@'))
    {
        return Ok(Some(email.to_ascii_lowercase()));
    }
    Err(Failure(
        "Can't verify the Google account. Check agy login --status and update agy if needed.",
    ))
}

// The helper retains its saved snapshot. Sign out only the matching CLI session.
pub(crate) async fn sign_out(email: &str) -> Result<()> {
    if identity().await?.as_deref() != Some(email) {
        return Err(Error::LoginChanged);
    }
    if !run("agy", &["logout"]).await?.status.success() || identity().await?.is_some() {
        return Err(Error::SignOutFailed);
    }
    Ok(())
}

// Only record a switch after the first import. Existing sessions may already use that first account.
fn set_active(data: &mut StoreData, id: Option<String>) -> bool {
    if data.active_id(TOOL) == id.as_deref() {
        return false;
    }
    if let Some(id) = &id
        && data.accounts.iter().any(|a| a.tool == TOOL && a.id != *id)
    {
        data.record_switch(id, now_ms());
    }
    data.set_active(TOOL, id);
    true
}

impl<A: Api, G: GrokApi, C: CodexApi> Rota<A, G, C> {
    // Switching and Undo never sign out or start OAuth. Preserve the outgoing login first.
    pub(crate) async fn agy_switch(&self, id: &str) -> Result<Account> {
        let _session = self.agy_lock.lock().await;
        let data = self.store.load()?;
        let target = data.get(id)?;
        let current = identity().await?;
        if current.as_deref() == Some(&target.email) {
            self.record_agy_identity(current.as_deref()).await?;
            return Ok(target.clone());
        }
        let list = helper(&["list", "--no-sync", "--no-usage"]).await?;
        let selected = saved_id(&list, &target.email)?;
        let previous = match current.as_deref() {
            Some(email) => Some(capture(email).await?),
            None => None,
        };
        // Desktop capture can change the registry. Re-check the exact target before switching.
        if previous.is_some() {
            let latest = helper(&["list", "--no-sync", "--no-usage"]).await?;
            if saved_id(&latest, &target.email)? != selected || identity().await? != current {
                return Err(Failure("Antigravity changed while preparing the switch. Try again."));
            }
        }
        let switch = helper(&["switch", &selected]).await;
        let live = identity().await?;
        if switch
            .as_ref()
            .is_ok_and(|r| r["cli_switched"] == true && r["account"]["id"] == selected && matches_email(&r["account"], &target.email))
            && live.as_deref() == Some(&target.email)
        {
            self.record_agy_identity(live.as_deref()).await?;
            return Ok(target.clone());
        }
        // A helper failure can occur after a partial write. Never replace an unrelated external login.
        if live != current
            && (live.is_none() || live.as_deref() == Some(&target.email))
            && let Some(previous) = previous
        {
            let _ = helper(&["switch", &previous]).await;
        }
        let actual = identity().await?;
        self.record_agy_identity(actual.as_deref()).await?;
        if actual != current {
            return Err(Failure(
                "Antigravity changed accounts unexpectedly. Check the active login before continuing.",
            ));
        }
        Err(Failure(
            "Could not verify the switch. Your previous CLI login is still active. Check agy login --status.",
        ))
    }

    // Browser sign-in is only for adding or renewing a login.
    pub async fn agy_sign_in(&self, target: Option<&str>, name: &str, color: &str) -> Result<Account> {
        let _session = self.agy_lock.lock().await;
        if let Some(email) = identity().await? {
            capture(&email).await?;
            if !run("agy", &["logout"]).await?.status.success() {
                return Err(Failure("Antigravity couldn't sign out. Check agy login --status."));
            }
            self.record_agy_identity(None).await?;
        }
        if !run("agy", &["login"]).await?.status.success() {
            return Err(Failure(
                "Google sign-in didn't finish. Switch back to a saved session or sign in again.",
            ));
        }
        let email = identity()
            .await?
            .ok_or(Failure("Antigravity is signed out. Try signing in again."))?;
        capture(&email).await?;
        self.save_agy(target, name, color, email).await
    }

    pub async fn import_agy(&self, name: &str, color: &str) -> Result<Account> {
        let _session = self.agy_lock.lock().await;
        let email = identity().await?.ok_or(Failure("Sign in to Antigravity first."))?;
        capture(&email).await?;
        self.save_agy(None, name, color, email).await
    }

    // A browser can return a different account. Reflect the real login without relabelling the requested account.
    pub(crate) async fn save_agy(&self, target: Option<&str>, name: &str, color: &str, email: String) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let existing = data.by_uuid(TOOL, &email).cloned();
        if target.is_some() || existing.is_some() {
            let active = existing.as_ref().map(|a| a.id.clone());
            if set_active(&mut data, active) {
                self.store.save(&data)?;
            }
            return match existing {
                Some(a) if target == Some(&a.id) => Ok(a),
                Some(a) if target.is_none() => Err(Error::DuplicateAccount(a.name)),
                _ => Err(Failure(
                    "Google signed in to a different account. Check the active login and try again.",
                )),
            };
        }
        let account = Account {
            id: uuid::Uuid::new_v4().to_string(),
            tool: TOOL,
            name: if name.trim().is_empty() {
                email.split('@').next().unwrap_or_default().into()
            } else {
                name.trim().into()
            },
            color: color.into(),
            account_uuid: email.clone(),
            email,
            org_name: None,
            plan: None,
            oauth_account: serde_json::Value::Null,
            login_expires_at: None,
            refresh_expires_at: None,
            last_usage: None,
            added_at: now_ms(),
        };
        data.accounts.push(account.clone());
        set_active(&mut data, Some(account.id.clone()));
        self.store.save(&data)?;
        Ok(account)
    }

    pub async fn sync_agy(&self) -> Result<SyncOutcome> {
        if !self.store.load()?.accounts.iter().any(|a| a.tool == TOOL) {
            return Ok(SyncOutcome::Unchanged);
        }
        let Ok(_session) = self.agy_lock.try_lock() else {
            return Ok(SyncOutcome::Unchanged);
        };
        self.record_agy_identity(identity().await?.as_deref()).await
    }

    // External changes are authoritative. Never try to restore a previous Google session.
    async fn record_agy_identity(&self, email: Option<&str>) -> Result<SyncOutcome> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let id = email.and_then(|e| data.by_uuid(TOOL, e)).map(|a| a.id.clone());
        if !set_active(&mut data, id) {
            return Ok(SyncOutcome::Unchanged);
        }
        self.store.save(&data)?;
        Ok(SyncOutcome::AntigravityChanged)
    }

    pub(crate) async fn agy_usage(&self, id: &str) -> Result<Usage> {
        let _session = self
            .agy_lock
            .try_lock()
            .map_err(|_| Failure("Antigravity is busy. Try again shortly."))?;
        let data = self.store.load()?;
        let account = data.get(id)?;
        let list = helper(&["list", "--no-sync", "--no-usage"]).await?;
        let selected = saved_id(&list, &account.email)?;
        let response = helper(&["usage", &selected]).await?;
        let usage = parse_usage(&response, &selected, &account.email)?;
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        data.get_mut(id)?.last_usage = Some(usage.clone());
        self.store.save(&data)?;
        Ok(usage)
    }
}

pub(crate) fn parse_usage(response: &Value, id: &str, email: &str) -> Result<Usage> {
    const INVALID: Error = Failure("Antigravity didn't report usable quota limits.");
    if response["account"]["id"] != id || !matches_email(response, email) {
        return Err(Failure("agy-auth returned usage for a different account."));
    }
    let mut limits = Vec::new();
    for group in response["groups"].as_array().ok_or(INVALID)? {
        let name = group["name"].as_str().ok_or(INVALID)?;
        for bucket in group["buckets"].as_array().ok_or(INVALID)? {
            let Some(left) = bucket["remaining_fraction"].as_f64().filter(|v| (0.0..=1.0).contains(v)) else {
                continue;
            };
            // Per-model quotas have an empty window under "All Models".
            let kind = match bucket["window"].as_str().map(str::trim) {
                Some(window) if !window.is_empty() => format!("{name} · {window}"),
                _ => bucket["name"].as_str().filter(|s| !s.is_empty()).ok_or(INVALID)?.to_owned(),
            };
            limits.push(UsageLimit {
                kind,
                group: name.into(),
                percent: (1.0 - left) * 100.0,
                severity: None,
                resets_at: bucket["reset_time"].as_str().map(String::from),
            });
        }
    }
    if limits.is_empty() {
        return Err(INVALID);
    }
    Ok(Usage {
        limits,
        extra_usage_enabled: false,
        fetched_at: now_ms(),
        reset_credits: None,
    })
}
