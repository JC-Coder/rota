//! The Grok Build half of the switcher, as methods on [`Rota`].

use serde_json::Value;

use super::api::GrokApi;
use super::live::{self, Session};
use super::signin::GrokSignIn;
use super::usage::from_billing;
use crate::api::Api;
use crate::codex::api::CodexApi;
use crate::error::{Error, Result};
use crate::login::now_ms;
use crate::store::{Account, StoreData, Tool};
use crate::usage::Usage;
use crate::{Rota, SyncOutcome};

/// Renew a login this long before it runs out.
const EXPIRY_MARGIN_MS: i64 = 60_000;

impl<A: Api, G: GrokApi, C: CodexApi> Rota<A, G, C> {
    /// Save a fresh sign-in as a new account. Never touches the live login.
    pub async fn add_grok_from_sign_in(&self, name: &str, color: &str, s: GrokSignIn) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let entry = live::primary(&s.session).ok_or_else(|| Error::LoginFailed("sign-in had no login".into()))?;
        let uid = live::user_id(entry).ok_or_else(|| Error::LoginFailed("sign-in had no account id".into()))?;
        if let Some(existing) = data.by_uuid(Tool::Grok, uid) {
            return Err(Error::DuplicateAccount(existing.name.clone()));
        }
        let account = new_grok_account(name, color, &s.session);
        self.vault.set(&account.id, &Value::Object(s.session).to_string())?;
        data.accounts.push(account.clone());
        self.store.save(&data)?;
        Ok(account)
    }

    /// Import the login Grok Build is using right now and mark it active. Rota saves
    /// every renewal of the live login, so no fresh sign-in is needed.
    pub async fn import_grok_live(&self, name: &str, color: &str) -> Result<Account> {
        let session = live::read_session(&self.grok_paths)?
            .filter(|s| live::primary(s).is_some_and(|e| live::refresh_token(e).is_some()))
            .ok_or_else(|| Error::LoginFailed("Grok Build isn't signed in".into()))?;
        let account = self.add_grok_from_sign_in(name, color, GrokSignIn { session }).await?;
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        data.set_active(Tool::Grok, Some(account.id.clone()));
        self.store.save(&data)?;
        Ok(account)
    }

    /// Replace an account's login with a fresh sign-in. It must be the same Grok account.
    /// If it's the live account, the live login is updated too.
    pub async fn relink_grok_from_sign_in(&self, id: &str, s: GrokSignIn) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let acct = data.get(id)?.clone();
        let entry = live::primary(&s.session).ok_or_else(|| Error::LoginFailed("sign-in had no login".into()))?;
        if live::user_id(entry) != Some(acct.account_uuid.as_str()) {
            return Err(Error::WrongAccount {
                expected: acct.email.clone(),
                got: live::email(entry).unwrap_or("another account").into(),
            });
        }
        // The live file goes first: if it can't be written, the old login stays everywhere
        // and the next sync can't mistake it for a renewal that replaces the new one.
        if live::live_user(&self.grok_paths)?.as_deref() == Some(acct.account_uuid.as_str()) {
            let lock = live::acquire(&self.grok_paths).await?;
            self.write_verified(&lock, &s.session)?;
        }
        self.vault.set(id, &Value::Object(s.session.clone()).to_string())?;
        let updated = new_grok_account(&acct.name, &acct.color, &s.session);
        let a = data.get_mut(id)?;
        *a = Account { id: acct.id.clone(), added_at: acct.added_at, last_usage: acct.last_usage.clone(), plan: acct.plan.clone(), ..updated };
        let result = a.clone();
        self.store.save(&data)?;
        Ok(result)
    }

    pub(crate) async fn grok_switch(&self, id: &str) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let target = data.get(id)?.clone();
        let target_session = self
            .saved_session(id)?
            .filter(|s| live::primary(s).is_some())
            .ok_or_else(|| Error::NoSavedLogin(target.name.clone()))?;

        let lock = live::acquire(&self.grok_paths).await?;
        let snap = live::snapshot(&self.grok_paths)?;
        let mut already_live = false;
        if let Some(current) = live::read_session(&self.grok_paths)?.filter(|s| live::primary(s).is_some_and(live::has_login)) {
            let entry = live::primary(&current);
            let uid = entry.and_then(live::user_id);
            let owner = uid.and_then(|u| data.by_uuid(Tool::Grok, u)).map(|a| a.id.clone());
            if let Some(owner) = owner {
                if live::renewed(self.saved_session(&owner)?.as_ref(), &current) {
                    self.save_session(&mut data, &owner, &current)?;
                }
                already_live = owner == id;
            } else if !uid.is_some_and(|u| data.was_removed(Tool::Grok, u)) {
                let email = entry.and_then(live::email).unwrap_or("unknown").to_string();
                return Err(Error::UnknownLiveLogin { email, tool: Tool::Grok });
            }
        }

        if !already_live {
            self.write_verified_from(&lock, &target_session, snap.as_deref())?;
            data.record_switch(id, now_ms());
        }
        drop(lock);
        data.set_active(Tool::Grok, Some(id.into()));
        self.store.save(&data)?;
        Ok(target)
    }

    /// Call when `~/.grok/auth.json` changes. Saves renewed keys to the right account,
    /// and undoes an old session switching back to a different account.
    pub async fn sync_grok(&self) -> Result<SyncOutcome> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let Some(current) = live::read_session(&self.grok_paths)? else { return Ok(SyncOutcome::Unchanged) };
        let Some(entry) = live::primary(&current).filter(|e| live::has_login(e)) else { return Ok(SyncOutcome::Unchanged) };
        let Some(uid) = live::user_id(entry) else { return Ok(SyncOutcome::Unchanged) };
        let Some(owner) = data.by_uuid(Tool::Grok, uid).map(|a| a.id.clone()) else {
            let email = live::email(entry).unwrap_or("unknown").to_string();
            return Ok(SyncOutcome::UnknownLogin { email, tool: Tool::Grok });
        };
        let changed = live::renewed(self.saved_session(&owner)?.as_ref(), &current);
        let active = data.active_id(Tool::Grok).map(String::from).filter(|a| data.get(a).is_ok());
        let put_back = match &active {
            Some(a) if *a != owner && changed => self.saved_session(a)?,
            _ => None,
        };
        if let (Some(active), Some(saved)) = (active.clone(), put_back) {
            // Lock before saving anything: if Grok is busy, nothing changes and the next
            // sync tries again, instead of quietly adopting the old session's account.
            let lock = live::acquire(&self.grok_paths).await?;
            self.save_session(&mut data, &owner, &current)?;
            self.store.save(&data)?;
            if live::read_session(&self.grok_paths)?.is_some_and(|c| live::same_login(&c, &current)) {
                live::write_session(&lock, &self.grok_paths, &saved)?;
                return Ok(SyncOutcome::Restored { from_id: owner, to_id: active });
            }
            return Ok(SyncOutcome::Saved { account_id: owner });
        }
        if changed {
            self.save_session(&mut data, &owner, &current)?;
        }
        match active {
            Some(active) if active != owner && changed => {
                data.set_active(Tool::Grok, Some(owner.clone()));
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
                if data.active_id(Tool::Grok).is_some() {
                    data.record_switch(&owner, now_ms());
                }
                data.set_active(Tool::Grok, Some(owner.clone()));
                self.store.save(&data)?;
                Ok(if changed { SyncOutcome::Saved { account_id: owner } } else { SyncOutcome::Unchanged })
            }
        }
    }

    /// Current usage for one Grok account. Uses the live key for the live account and
    /// never renews it (Grok Build owns that one). Idle accounts are renewed if needed.
    pub(crate) async fn grok_usage(&self, id: &str) -> Result<Usage> {
        let (token, user_id) = {
            let _g = self.lock.lock().await;
            let mut data = self.store.load()?;
            let acct = data.get(id)?.clone();
            let is_live = live::live_user(&self.grok_paths)?.as_deref() == Some(acct.account_uuid.as_str());
            if is_live {
                let session = live::read_session(&self.grok_paths)?.ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
                let entry = live::primary(&session).ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
                if live::expires_at_ms(entry).is_some_and(|t| t <= now_ms()) {
                    return Err(Error::GrokApi("waiting for Grok Build to renew this login".into()));
                }
                (live::access_token(entry).unwrap_or_default().to_string(), acct.account_uuid.clone())
            } else {
                let mut session = self.saved_session(id)?.ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
                let key = live::primary_key(&session).map(String::from).ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
                let expiring = live::expires_at_ms(&session[&key]).is_some_and(|t| t <= now_ms() + EXPIRY_MARGIN_MS);
                if expiring {
                    let switches = data.switches_for(Tool::Grok);
                    let home = self.grok_paths.home.clone();
                    let running = tokio::task::spawn_blocking(crate::sessions::running_grok).await.unwrap_or_default();
                    if crate::sessions::on_account(&running, &switches, id, &home) > 0 {
                        // Renewing would spend the refresh token those sessions still hold.
                        return Err(Error::GrokApi("waiting for the Grok Build sessions on this account to close".into()));
                    }
                    // Fail before spending the refresh token if the new one couldn't be saved.
                    self.vault.set(id, &Value::Object(session.clone()).to_string())?;
                    let dead = acct.refresh_expires_at.is_some_and(|t| t <= now_ms());
                    let req = live::refresh_request(&session[&key]).filter(|_| !dead);
                    let resp = match req {
                        Some(req) => self.grok_api.refresh(&req).await,
                        None => Err(Error::Unauthorized),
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
                    live::apply_refresh(&mut session[&key], &resp, now_ms());
                    // Save before anything else: the old refresh token no longer works.
                    self.save_session(&mut data, id, &session)?;
                    self.store.save(&data)?;
                }
                (live::access_token(&session[&key]).unwrap_or_default().to_string(), acct.account_uuid.clone())
            }
        };

        let raw = self.grok_api.usage(&token, &user_id).await?;
        let (usage, plan) = from_billing(&raw, now_ms());

        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        if let Ok(a) = data.get_mut(id) {
            a.last_usage = Some(usage.clone());
            if plan.is_some() {
                a.plan = plan;
            }
            self.store.save(&data)?;
        }
        Ok(usage)
    }

    fn write_verified(&self, lock: &live::AuthLock, session: &Session) -> Result<()> {
        let snap = live::snapshot(&self.grok_paths)?;
        self.write_verified_from(lock, session, snap.as_deref())
    }

    /// Write the login, check it stuck, and put `snap` back if anything fails.
    fn write_verified_from(&self, lock: &live::AuthLock, session: &Session, snap: Option<&[u8]>) -> Result<()> {
        let attempt = (|| {
            live::write_session(lock, &self.grok_paths, session)?;
            match live::read_session(&self.grok_paths)? {
                Some(back) if live::same_login(&back, session) => Ok(()),
                _ => Err(Error::SwitchVerifyFailed("the login file didn't match after writing".into())),
            }
        })();
        if let Err(e) = attempt {
            let _ = live::restore(lock, &self.grok_paths, snap);
            return Err(match e {
                Error::SwitchVerifyFailed(_) => e,
                other => Error::SwitchVerifyFailed(other.to_string()),
            });
        }
        Ok(())
    }

    fn saved_session(&self, id: &str) -> Result<Option<Session>> {
        Ok(self.vault.get(id)?.and_then(|s| match serde_json::from_str(&s) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        }))
    }

    fn save_session(&self, data: &mut StoreData, id: &str, session: &Session) -> Result<()> {
        self.vault.set(id, &Value::Object(session.clone()).to_string())?;
        let a = data.get_mut(id)?;
        a.login_expires_at = live::primary(session).and_then(live::expires_at_ms);
        a.refresh_expires_at = None;
        Ok(())
    }
}

fn new_grok_account(name: &str, color: &str, session: &Session) -> Account {
    let entry = live::primary(session).cloned().unwrap_or(Value::Null);
    let email = live::email(&entry).unwrap_or_default().to_string();
    let name = if name.trim().is_empty() {
        email.split('@').next().filter(|n| !n.is_empty()).unwrap_or("Grok account").to_string()
    } else {
        name.trim().into()
    };
    Account {
        id: uuid::Uuid::new_v4().to_string(),
        tool: Tool::Grok,
        name,
        color: color.into(),
        account_uuid: live::user_id(&entry).unwrap_or_default().into(),
        email,
        org_name: live::team_name(&entry),
        plan: None,
        oauth_account: live::identity(&entry),
        login_expires_at: live::expires_at_ms(&entry),
        refresh_expires_at: None,
        last_usage: None,
        added_at: now_ms(),
    }
}
