//! The Codex half of the switcher, as methods on [`Rota`].

use std::path::Path;

use serde_json::Value;

use super::api::CodexApi;
use super::live::{self, Login};
use super::signin::CodexSignIn;
use super::usage::{ResetResult, from_wham, reset_expiries};
use crate::api::Api;
use crate::error::{Error, Result};
use crate::grok::api::GrokApi;
use crate::login::now_ms;
use crate::sessions::{self, Session};
use crate::store::{Account, StoreData, Tool};
use crate::usage::Usage;
use crate::{Rota, SyncOutcome};

/// Renew a login this long before its access token runs out.
const EXPIRY_MARGIN_MS: i64 = 60_000;

/// A switch now could throw away a renewal: the live login is in Codex's renewal window and a
/// session that would do it is running. Sessions with their own folder don't use this login.
pub(crate) fn renewal_in_flight(live: &Login, now_ms: i64, running: &[Session], home: &Path) -> bool {
    live::in_renewal_window(live, now_ms)
        && running.iter().any(|s| s.config_dir.as_deref().is_none_or(|d| sessions::same_dir(d, home)))
}

impl<A: Api, G: GrokApi, C: CodexApi> Rota<A, G, C> {
    /// Save a fresh sign-in as a new account. Never touches the live login.
    pub async fn add_codex_from_sign_in(&self, name: &str, color: &str, s: CodexSignIn) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        if live::refresh_token(&s.login).is_none() {
            return Err(Error::LoginFailed("sign-in had no login".into()));
        }
        let uid = live::account_id(&s.login).ok_or_else(|| Error::LoginFailed("sign-in had no account id".into()))?;
        if let Some(existing) = self.codex_owner(&data, &s.login)?.and_then(|id| data.get(&id).ok()).or_else(|| data.by_uuid(Tool::Codex, uid)) {
            return Err(Error::DuplicateAccount(existing.name.clone()));
        }
        let account = new_codex_account(name, color, &s.login);
        self.vault.set(&account.id, &Value::Object(s.login).to_string())?;
        data.accounts.push(account.clone());
        self.store.save(&data)?;
        Ok(account)
    }

    /// Import the login Codex is using right now and mark it active. Rota saves every
    /// renewal of the live login, so no fresh sign-in is needed.
    pub async fn import_codex_live(&self, name: &str, color: &str) -> Result<Account> {
        live::check_storage(&self.codex_paths)?;
        let login = live::read_login(&self.codex_paths)?
            .filter(|l| live::refresh_token(l).is_some())
            .ok_or_else(|| Error::LoginFailed("Codex isn't signed in".into()))?;
        let account = self.add_codex_from_sign_in(name, color, CodexSignIn { login }).await?;
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        data.set_active(Tool::Codex, Some(account.id.clone()));
        self.store.save(&data)?;
        Ok(account)
    }

    /// Replace an account's login with a fresh sign-in. It must be the same ChatGPT
    /// workspace. If it's the live account, the live login is updated too.
    pub async fn relink_codex_from_sign_in(&self, id: &str, s: CodexSignIn) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let acct = data.get(id)?.clone();
        if live::account_id(&s.login) != Some(acct.account_uuid.as_str()) {
            return Err(Error::WrongAccount {
                expected: acct.email.clone(),
                got: live::email(&s.login).unwrap_or_else(|| "another account".into()),
            });
        }
        // The live file goes first: if it can't be written, the old login stays everywhere
        // and the next sync can't mistake it for a renewal that replaces the new one.
        self.ensure_not_foreign(&data, id, &s.login)?;
        let live_owner = match live::read_login(&self.codex_paths)? {
            Some(l) => self.codex_owner(&data, &l)?,
            None => None,
        };
        if live_owner.as_deref() == Some(id) {
            live::check_storage(&self.codex_paths)?;
            let lock = live::acquire(&self.codex_paths).await?;
            self.codex_write_verified(&lock, &s.login)?;
        }
        self.vault.set(id, &Value::Object(s.login.clone()).to_string())?;
        let updated = new_codex_account(&acct.name, &acct.color, &s.login);
        let a = data.get_mut(id)?;
        *a = Account { id: acct.id.clone(), added_at: acct.added_at, last_usage: acct.last_usage.clone(), plan: acct.plan.clone().or(updated.plan.clone()), ..updated };
        let result = a.clone();
        self.store.save(&data)?;
        Ok(result)
    }

    pub(crate) async fn codex_switch(&self, id: &str) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let target = data.get(id)?.clone();
        let target_login = self
            .saved_codex_login(id)?
            .filter(|l| live::refresh_token(l).is_some())
            .ok_or_else(|| Error::NoSavedLogin(target.name.clone()))?;

        live::check_storage(&self.codex_paths)?;
        let lock = live::acquire(&self.codex_paths).await?;
        let snap = live::snapshot(&self.codex_paths)?;
        let mut already_live = false;
        if let Some(current) = live::read_login(&self.codex_paths)? {
            let owner = self.codex_owner(&data, &current)?;
            if owner.is_none() && !live::account_id(&current).is_some_and(|u| data.was_removed(Tool::Codex, u)) {
                let email = live::email(&current).unwrap_or_else(|| "unknown".into());
                return Err(Error::UnknownLiveLogin { email, tool: Tool::Codex });
            }
            already_live = owner.as_deref() == Some(id);
            if !already_live && live::in_renewal_window(&current, now_ms()) {
                let running = self.running_codex().await;
                if renewal_in_flight(&current, now_ms(), &running, &self.codex_paths.home) {
                    return Err(Error::CodexRenewing);
                }
            }
            if let Some(owner) = owner
                && live::renewed(self.saved_codex_login(&owner)?.as_ref(), &current)
            {
                self.save_codex_login(&mut data, &owner, &current)?;
                follow_workspace(&mut data, &owner, &current);
            }
        }

        if !already_live {
            self.codex_write_verified_from(&lock, &target_login, snap.as_deref())?;
            data.record_switch(id, now_ms());
        }
        drop(lock);
        data.set_active(Tool::Codex, Some(id.into()));
        self.store.save(&data)?;
        Ok(target)
    }

    /// Call when `~/.codex/auth.json` changes. Saves renewed tokens to the right account,
    /// and undoes an old session switching back to a different account.
    pub async fn sync_codex(&self) -> Result<SyncOutcome> {
        let _g = self.lock.lock().await;
        // Leave non-ChatGPT auth modes and non-file credential stores untouched.
        match live::check_storage(&self.codex_paths) {
            Ok(()) => {}
            Err(Error::CodexUnsupportedStore(_)) => return Ok(SyncOutcome::Unchanged),
            Err(e) => return Err(e),
        }
        let mut data = self.store.load()?;
        let Some(current) = live::read_login(&self.codex_paths)? else { return Ok(SyncOutcome::Unchanged) };
        if live::account_id(&current).is_none() {
            return Ok(SyncOutcome::Unchanged);
        }
        let Some(owner) = self.codex_owner(&data, &current)? else {
            let email = live::email(&current).unwrap_or_else(|| "unknown".into());
            return Ok(SyncOutcome::UnknownLogin { email, tool: Tool::Codex });
        };
        let changed = live::renewed(self.saved_codex_login(&owner)?.as_ref(), &current);
        let active = data.active_id(Tool::Codex).map(String::from).filter(|a| data.get(a).is_ok());
        let put_back = match &active {
            Some(a) if *a != owner && changed => self.saved_codex_login(a)?,
            _ => None,
        };
        if let (Some(active), Some(saved)) = (active.clone(), put_back) {
            // Lock before saving anything: if Codex is busy, nothing changes and the next
            // sync tries again, instead of quietly adopting the old session's account.
            let lock = live::acquire(&self.codex_paths).await?;
            let snap = live::snapshot(&self.codex_paths)?;
            self.save_codex_login(&mut data, &owner, &current)?;
            follow_workspace(&mut data, &owner, &current);
            self.store.save(&data)?;
            if live::read_login(&self.codex_paths)?.is_some_and(|c| live::same_login(&c, &current)) {
                self.codex_write_verified_from(&lock, &saved, snap.as_deref())?;
                return Ok(SyncOutcome::Restored { from_id: owner, to_id: active });
            }
            return Ok(SyncOutcome::Saved { account_id: owner });
        }
        if changed {
            self.save_codex_login(&mut data, &owner, &current)?;
            follow_workspace(&mut data, &owner, &current);
        }
        match active {
            Some(active) if active != owner && changed => {
                data.set_active(Tool::Codex, Some(owner.clone()));
                self.store.save(&data)?;
                Ok(SyncOutcome::Saved { account_id: owner })
            }
            Some(active) if active == owner => {
                if changed {
                    self.store.save(&data)?;
                    Ok(SyncOutcome::Saved { account_id: owner })
                } else {
                    Ok(SyncOutcome::Unchanged)
                }
            }
            _ => {
                if data.active_id(Tool::Codex).is_some() {
                    data.record_switch(&owner, now_ms());
                }
                data.set_active(Tool::Codex, Some(owner.clone()));
                self.store.save(&data)?;
                Ok(if changed { SyncOutcome::Saved { account_id: owner } } else { SyncOutcome::Unchanged })
            }
        }
    }

    /// Current usage for one Codex account, with the banked resets when it has any.
    pub(crate) async fn codex_usage(&self, id: &str) -> Result<Usage> {
        let (token, account_id, id_plan) = self.codex_token(id).await?;
        let raw = self.codex_api.usage(&token, &account_id).await?;
        let (mut usage, plan) = from_wham(&raw, now_ms());
        if let Some(resets) = usage.reset_credits.as_mut() {
            // The list only adds the dates, so if it fails the count stays (ADR 0010).
            if let Ok(list) = self.codex_api.reset_credits(&token, &account_id).await {
                resets.expires = reset_expiries(&list);
            }
        }

        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        if let Ok(a) = data.get_mut(id) {
            a.last_usage = Some(usage.clone());
            if let Some(plan) = plan.or(id_plan) {
                a.plan = Some(plan);
            }
            self.store.save(&data)?;
        }
        Ok(usage)
    }

    /// Spend one of a Codex account's banked resets. A reset can't be given back, so this
    /// runs only when the person confirms it, never on its own (ADR 0019). Each call sends
    /// exactly one request with a fresh request id, then checks usage again.
    pub async fn codex_use_reset(&self, id: &str) -> Result<ResetResult> {
        if self.store.load()?.get(id)?.tool != Tool::Codex {
            return Err(Error::Message("only Codex accounts have resets".into()));
        }
        let (token, account_id, _) = self.codex_token(id).await?;
        let request_id = uuid::Uuid::new_v4().to_string();
        let resp = self.codex_api.use_reset(&token, &account_id, &request_id).await;
        // Even a failed request may have gone through, so show the limits as they are now.
        let _ = self.codex_usage(id).await;
        ResetResult::from_consume(&resp?)
            .ok_or_else(|| Error::Message("OpenAI sent a reply Rota doesn't know. Check the meters to see if the reset was used.".into()))
    }

    /// An access token, workspace id and plan to call OpenAI with for one Codex account.
    /// Uses the live access token for the live account and never renews it (Codex owns
    /// that one). Idle accounts are renewed if needed (ADR 0004, 0017).
    async fn codex_token(&self, id: &str) -> Result<(String, String, Option<String>)> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let acct = data.get(id)?.clone();
        let live_login = live::read_login(&self.codex_paths)?;
        let is_live = match &live_login {
            Some(l) => self.codex_owner(&data, l)?.as_deref() == Some(id),
            None => false,
        };
        if is_live {
            let login = live_login.ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
            if live::access_expires_at_ms(&login).is_some_and(|t| t <= now_ms()) {
                return Err(Error::CodexApi("waiting for Codex to renew this login".into()));
            }
            Ok((
                live::access_token(&login).unwrap_or_default().to_string(),
                live::account_id(&login).unwrap_or(&acct.account_uuid).to_string(),
                live::plan(&login),
            ))
        } else {
            let mut login = self.saved_codex_login(id)?.ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
            let expiring = live::access_expires_at_ms(&login).is_some_and(|t| t <= now_ms() + EXPIRY_MARGIN_MS);
            if expiring {
                // That login is the one Codex holds, so it's Codex's to renew.
                if live_login.as_ref().is_some_and(|l| live::same_login(l, &login)) {
                    return Err(Error::CodexApi("waiting for Codex to renew this login".into()));
                }
                let switches = data.switches_for(Tool::Codex);
                let home = self.codex_paths.home.clone();
                let running = self.running_codex().await;
                if sessions::on_account(&running, &switches, id, &home) > 0 {
                    // Renewing would spend the refresh token those sessions still hold.
                    return Err(Error::CodexApi("waiting for the Codex sessions on this account to close".into()));
                }
                // Fail before spending the refresh token if the new one couldn't be saved.
                self.vault.set(id, &Value::Object(login.clone()).to_string())?;
                let dead = acct.refresh_expires_at.is_some_and(|t| t <= now_ms());
                let resp = match live::refresh_request(&login) {
                    Ok(_) if dead => Err(Error::Unauthorized),
                    Ok(req) => self.codex_api.refresh(&req).await,
                    Err(e) => Err(e),
                };
                let resp = match resp {
                    Ok(r) => r,
                    Err(Error::Unauthorized) => {
                        if let Ok(a) = data.get_mut(id) {
                            a.refresh_expires_at.get_or_insert(now_ms());
                        }
                        self.store.save(&data)?;
                        return Err(Error::Unauthorized);
                    }
                    Err(e) => return Err(e),
                };
                live::apply_refresh(&mut login, &resp, now_ms());
                // Save before anything else: the old refresh token no longer works.
                self.save_codex_login(&mut data, id, &login)?;
                self.store.save(&data)?;
            }
            Ok((live::access_token(&login).unwrap_or_default().to_string(), acct.account_uuid.clone(), live::plan(&login)))
        }
    }

    async fn running_codex(&self) -> Vec<Session> {
        let find = self.codex_sessions.clone();
        tokio::task::spawn_blocking(move || find()).await.unwrap_or_default()
    }

    fn codex_write_verified(&self, lock: &live::AuthLock, login: &Login) -> Result<()> {
        let snap = live::snapshot(&self.codex_paths)?;
        self.codex_write_verified_from(lock, login, snap.as_deref())
    }

    /// Write the login, check it stuck, and put `snap` back if anything fails.
    fn codex_write_verified_from(&self, lock: &live::AuthLock, login: &Login, snap: Option<&[u8]>) -> Result<()> {
        let attempt = (|| {
            live::write_login(lock, &self.codex_paths, login)?;
            match live::read_login(&self.codex_paths)? {
                Some(back) if live::same_login(&back, login) => Ok(()),
                _ => Err(Error::SwitchVerifyFailed("the login file didn't match after writing".into())),
            }
        })();
        if let Err(e) = attempt {
            let _ = live::restore(lock, &self.codex_paths, snap);
            return Err(match e {
                Error::SwitchVerifyFailed(_) => e,
                other => Error::SwitchVerifyFailed(other.to_string()),
            });
        }
        Ok(())
    }

    pub(crate) fn saved_codex_login(&self, id: &str) -> Result<Option<Login>> {
        Ok(self.vault.get(id)?.and_then(|s| match serde_json::from_str(&s) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        }))
    }

    /// Whose login this is: the account whose saved login has the same refresh token (a
    /// login keeps its refresh token when Codex moves it to another workspace), else the
    /// one account in that workspace.
    pub(crate) fn codex_owner(&self, data: &StoreData, login: &Login) -> Result<Option<String>> {
        let codex = || data.accounts.iter().filter(|a| a.tool == Tool::Codex);
        for a in codex() {
            if self.saved_codex_login(&a.id)?.is_some_and(|s| live::same_login(&s, login)) {
                return Ok(Some(a.id.clone()));
            }
        }
        let Some(workspace) = live::account_id(login) else { return Ok(None) };
        let mut same = codex().filter(|a| a.account_uuid == workspace);
        Ok(match (same.next(), same.next()) {
            (Some(a), None) => Some(a.id.clone()),
            _ => None,
        })
    }

    /// A login must never be saved into one account when its refresh token is another
    /// account's: both would then spend the same token.
    fn ensure_not_foreign(&self, data: &StoreData, id: &str, login: &Login) -> Result<()> {
        for a in data.accounts.iter().filter(|a| a.tool == Tool::Codex && a.id != id) {
            if self.saved_codex_login(&a.id)?.is_some_and(|s| live::same_login(&s, login)) {
                return Err(Error::Message(format!("that login already belongs to {:?} in Rota, so it wasn't saved", a.name)));
            }
        }
        Ok(())
    }

    fn save_codex_login(&self, data: &mut StoreData, id: &str, login: &Login) -> Result<()> {
        self.ensure_not_foreign(data, id, login)?;
        self.vault.set(id, &Value::Object(login.clone()).to_string())?;
        let a = data.get_mut(id)?;
        a.login_expires_at = live::access_expires_at_ms(login);
        a.refresh_expires_at = None;
        Ok(())
    }
}

/// The account's login moved to another workspace inside Codex: the account follows it,
/// unless another Rota account already is that workspace.
fn follow_workspace(data: &mut StoreData, id: &str, login: &Login) {
    let Some(workspace) = live::account_id(login) else { return };
    let taken = data.accounts.iter().any(|a| a.tool == Tool::Codex && a.id != id && a.account_uuid == workspace);
    let Ok(a) = data.get_mut(id) else { return };
    if taken || a.account_uuid == workspace {
        return;
    }
    a.account_uuid = workspace.into();
    if let Some(email) = live::email(login) {
        a.email = email;
    }
    a.plan = live::plan(login).or(a.plan.take());
    a.oauth_account = live::identity(login);
}

fn new_codex_account(name: &str, color: &str, login: &Login) -> Account {
    let email = live::email(login).unwrap_or_default();
    let name = if name.trim().is_empty() {
        let guess = live::name(login).or_else(|| email.split('@').next().filter(|n| !n.is_empty()).map(String::from));
        guess.unwrap_or_else(|| "Codex account".into())
    } else {
        name.trim().into()
    };
    Account {
        id: uuid::Uuid::new_v4().to_string(),
        tool: Tool::Codex,
        name,
        color: color.into(),
        account_uuid: live::account_id(login).unwrap_or_default().into(),
        email,
        org_name: None,
        plan: live::plan(login),
        oauth_account: live::identity(login),
        login_expires_at: live::access_expires_at_ms(login),
        refresh_expires_at: None,
        last_usage: None,
        added_at: now_ms(),
    }
}
