//! The account switcher itself: add, switch, watch and check usage.

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::api::Api;
use crate::codex::api::CodexApi;
use crate::codex::live::{self as codex_live, CodexPaths};
use crate::error::{Error, Result};
use crate::grok::api::GrokApi;
use crate::grok::live::{self as grok_live, GrokPaths};
use crate::live::{self, ClaudePaths};
use crate::login;
use crate::sessions::{self, Session};
use crate::signin::SignIn;
use crate::store::{Account, Store, StoreData, Tool};
use crate::usage::Usage;
use crate::vault::Vault;

pub const COLORS: &[&str] = &["teal", "violet", "amber", "rose", "sky", "lime", "orange", "fuchsia"];

/// Treat a short key as expired this long before it really is.
const EXPIRY_MARGIN_MS: i64 = 60_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    #[serde(flatten)]
    pub account: Account,
    /// The tool is using this account's login right now.
    pub is_live: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SyncOutcome {
    AntigravityChanged,
    /// Nothing new.
    Unchanged,
    /// Claude Code renewed a login; we saved the new keys.
    Saved { account_id: String },
    /// An old session wrote another account's login back. We saved its keys and put the
    /// chosen account back.
    Restored { from_id: String, to_id: String },
    /// The live login belongs to an account Rota doesn't know.
    UnknownLogin { email: String, tool: Tool },
}

#[derive(Debug, Clone, PartialEq)]
enum Owner {
    Known(String),
    Unknown { uuid: Option<String>, email: String },
    /// Can't be renewed, so nothing worth keeping.
    Dead,
}

pub struct Rota<A: Api, G: GrokApi, C: CodexApi> {
    pub(crate) paths: ClaudePaths,
    pub(crate) grok_paths: GrokPaths,
    pub(crate) codex_paths: CodexPaths,
    pub(crate) store: Store,
    pub(crate) vault: Box<dyn Vault>,
    pub(crate) api: A,
    pub(crate) grok_api: G,
    pub(crate) codex_api: C,
    /// Finds the running Codex sessions. A field so tests don't depend on this computer's processes.
    pub(crate) codex_sessions: Arc<dyn Fn() -> Vec<Session> + Send + Sync>,
    pub(crate) agy_lock: Mutex<()>,
    pub(crate) lock: Mutex<()>,
}

impl<A: Api, G: GrokApi, C: CodexApi> Rota<A, G, C> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        paths: ClaudePaths,
        grok_paths: GrokPaths,
        codex_paths: CodexPaths,
        store: Store,
        vault: Box<dyn Vault>,
        api: A,
        grok_api: G,
        codex_api: C,
    ) -> Self {
        Self {
            paths,
            grok_paths,
            codex_paths,
            store,
            vault,
            api,
            grok_api,
            codex_api,
            codex_sessions: Arc::new(sessions::running_codex),
            agy_lock: Mutex::new(()),
            lock: Mutex::new(()),
        }
    }

    pub fn paths(&self) -> &ClaudePaths {
        &self.paths
    }

    pub fn grok_paths(&self) -> &GrokPaths {
        &self.grok_paths
    }

    pub fn codex_paths(&self) -> &CodexPaths {
        &self.codex_paths
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    #[cfg(test)]
    pub(crate) fn api_for_tests(&self) -> &A {
        &self.api
    }

    #[cfg(test)]
    pub(crate) fn grok_api_for_tests(&self) -> &G {
        &self.grok_api
    }

    #[cfg(test)]
    pub(crate) fn codex_api_for_tests(&self) -> &C {
        &self.codex_api
    }

    pub fn list(&self) -> Result<Vec<AccountView>> {
        let data = self.store.load()?;
        let has_login = live::read_login(&self.paths)?.is_some();
        let live_uuid = live::read_oauth_account(&self.paths)?.and_then(|a| uuid_of(&a));
        // A broken Grok or Codex login file must not hide the other accounts.
        let grok_live = grok_live::live_user(&self.grok_paths).unwrap_or_else(|e| {
            eprintln!("rota: can't read the Grok Build login: {e}");
            None
        });
        let codex_live = codex_live::read_login(&self.codex_paths)
            .and_then(|l| l.map(|l| self.codex_owner(&data, &l)).transpose().map(Option::flatten))
            .unwrap_or_else(|e| {
                eprintln!("rota: can't read the Codex login: {e}");
                None
            });
        let agy_live = data.active_id(Tool::Antigravity).map(String::from);
        Ok(data
            .accounts
            .into_iter()
            .map(|account| {
                let is_live = match account.tool {
                    Tool::Claude => live_uuid.as_deref().filter(|_| has_login) == Some(account.account_uuid.as_str()),
                    Tool::Grok => grok_live.as_deref() == Some(account.account_uuid.as_str()),
                    Tool::Antigravity => agy_live.as_deref() == Some(account.id.as_str()),
                    Tool::Codex => codex_live.as_deref() == Some(account.id.as_str()),
                };
                AccountView { account, is_live }
            })
            .collect())
    }

    pub fn next_color(&self) -> Result<&'static str> {
        let data = self.store.load()?;
        Ok(COLORS
            .iter()
            .copied()
            .find(|c| !data.accounts.iter().any(|a| a.color == *c))
            .unwrap_or(COLORS[data.accounts.len() % COLORS.len()]))
    }

    // ---------- adding accounts ----------

    /// Save a fresh sign-in as a new account. Never touches the live login.
    pub async fn add_from_sign_in(&self, name: &str, color: &str, s: SignIn) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let uuid = uuid_of(&s.oauth_account).ok_or_else(|| Error::LoginFailed("sign-in had no account id".into()))?;
        if let Some(existing) = data.by_uuid(Tool::Claude, &uuid) {
            return Err(Error::DuplicateAccount(existing.name.clone()));
        }
        let account = new_account(name, color, &uuid, &s.login, &s.oauth_account);
        self.vault.set(&account.id, &s.login.to_string())?;
        data.accounts.push(account.clone());
        self.store.save(&data)?;
        Ok(account)
    }

    /// Import the login a Claude Code config folder holds (for moving from the old
    /// folder-per-account setup). The folder keeps its copy; stop using it afterwards.
    pub async fn import_from(&self, source: &ClaudePaths, name: &str, color: &str) -> Result<Account> {
        let login = live::read_login(source)?.ok_or_else(|| Error::LoginFailed("that folder has no Claude login".into()))?;
        let oauth_account =
            live::read_oauth_account(source)?.ok_or_else(|| Error::LoginFailed("that folder has no account info".into()))?;
        if login::is_dead(&login, login::now_ms()) {
            return Err(Error::Unauthorized);
        }
        self.add_from_sign_in(name, color, SignIn { login, oauth_account }).await
    }

    /// Import the login Claude Code is using right now and mark it active. No fresh
    /// sign-in is needed: Rota saves every renewal of the live login, so its copy stays
    /// current.
    pub async fn import_live(&self, name: &str, color: &str) -> Result<Account> {
        let account = self.import_from(&self.paths.clone(), name, color).await?;
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        data.set_active(Tool::Claude, Some(account.id.clone()));
        self.store.save(&data)?;
        Ok(account)
    }

    /// Replace an account's login with a fresh sign-in. The sign-in must be the same
    /// Claude account. If it's the live account, the live login is updated too.
    pub async fn relink_from_sign_in(&self, id: &str, s: SignIn) -> Result<Account> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let acct = data.get(id)?.clone();
        let uuid = uuid_of(&s.oauth_account).unwrap_or_default();
        if uuid != acct.account_uuid {
            return Err(Error::WrongAccount {
                expected: acct.email.clone(),
                got: email_of(&s.oauth_account).unwrap_or_else(|| "another account".into()),
            });
        }
        let was_live = self.live_owner_is(&acct)?;
        self.vault.set(id, &s.login.to_string())?;
        let updated = new_account(&acct.name, &acct.color, &uuid, &s.login, &s.oauth_account);
        let a = data.get_mut(id)?;
        *a = Account { id: acct.id.clone(), added_at: acct.added_at, last_usage: acct.last_usage.clone(), ..updated };
        let result = a.clone();
        self.store.save(&data)?;
        if was_live {
            self.write_live(&s.login, &s.oauth_account)?;
        }
        Ok(result)
    }

    pub fn rename(&self, id: &str, name: Option<&str>, color: Option<&str>) -> Result<Account> {
        let mut data = self.store.load()?;
        let a = data.get_mut(id)?;
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            a.name = n.into();
        }
        if let Some(c) = color {
            a.color = c.into();
        }
        let out = a.clone();
        self.store.save(&data)?;
        Ok(out)
    }

    /// Only an explicit request may clear the current provider login.
    pub async fn remove(&self, id: &str, sign_out: bool) -> Result<()> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let Account { tool, account_uuid, .. } = data.get(id)?.clone();
        if sign_out {
            if data.active_id(tool) != Some(id) {
                return Err(Error::LoginChanged);
            }
            match tool {
                Tool::Claude => {
                    let saved = self.saved_login(id)?.ok_or(Error::LoginChanged)?;
                    live::sign_out(&self.paths, &account_uuid, &saved)?;
                }
                Tool::Codex => {
                    let saved = self.saved_codex_login(id)?.ok_or(Error::LoginChanged)?;
                    codex_live::sign_out(&self.codex_paths, &account_uuid, &saved).await?;
                }
                Tool::Grok => grok_live::sign_out(&self.grok_paths, &account_uuid).await?,
                Tool::Antigravity => {
                    // Other agy operations take the session lock first. Never wait for it under the core lock.
                    let _session = self.agy_lock.try_lock().map_err(|_| Error::Antigravity("Antigravity is busy. Try again."))?;
                    crate::antigravity::sign_out(&account_uuid).await?;
                }
            }
        }

        let removal_error = |error| {
            if sign_out {
                Error::Message(format!("Signed out locally, but couldn't finish removing the account from Rota. {error}"))
            } else {
                error
            }
        };
        if tool != Tool::Antigravity {
            self.vault.delete(id).map_err(removal_error)?;
        }
        data.accounts.retain(|a| a.id != id);
        if data.active_id(tool) == Some(id) {
            data.set_active(tool, None);
        }
        match tool {
            Tool::Claude => {}
            Tool::Grok | Tool::Codex | Tool::Antigravity => data.switches.retain(|w| w.id != id),
        }
        if tool != Tool::Antigravity {
            data.removed.entry(tool).or_default().insert(account_uuid);
        }
        self.store.save(&data).map_err(removal_error)
    }

    // ---------- switching ----------

    /// Make `id` the live account for every app that uses the default Claude folder.
    pub async fn switch(&self, id: &str) -> Result<Account> {
        match self.store.load()?.get(id)?.tool {
            Tool::Claude => {}
            Tool::Grok => return self.grok_switch(id).await,
            Tool::Antigravity => return self.agy_switch(id).await,
            Tool::Codex => return self.codex_switch(id).await,
        }
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let target = data.get(id)?.clone();

        // 1. Save the outgoing account's newest login first, so it can't get lost.
        let outgoing = live::read_login(&self.paths)?;
        if let Some(live_login) = &outgoing {
            match self.identify(&data, live_login).await? {
                (Owner::Known(owner), changed) => {
                    if changed {
                        self.save_login(&mut data, &owner, live_login)?;
                    }
                    if owner == id {
                        data.set_active(Tool::Claude, Some(id.into()));
                        self.store.save(&data)?;
                        // Make sure the identity half matches too.
                        live::write_oauth_account(&self.paths, &target.oauth_account)?;
                        return Ok(target);
                    }
                }
                (Owner::Unknown { uuid: Some(uuid), .. }, _) if data.was_removed(Tool::Claude, &uuid) => {}
                (Owner::Unknown { email, .. }, _) => return Err(Error::UnknownLiveLogin { email, tool: Tool::Claude }),
                (Owner::Dead, _) => {}
            }
        }

        // Claude can clear an expired login during startup, leaving T3 Code signed out.
        let target_login = self.idle_login(&mut data, &target).await?;
        // Claude may have rotated the outgoing credentials during the network request.
        if live::read_login(&self.paths)? != outgoing {
            return Err(Error::Message("Claude Code changed its login. Try switching again.".into()));
        }

        // 2. Swap, verify, roll back on any failure.
        self.write_live(&target_login, &target.oauth_account)?;
        data.set_active(Tool::Claude, Some(id.into()));
        data.record_switch(id, login::now_ms());
        self.store.save(&data)?;
        Ok(data.get(id)?.clone())
    }

    /// Call when the live login file changes. Saves renewed keys to the right account,
    /// and undoes an old session switching back to a different account.
    pub async fn sync_live(&self) -> Result<SyncOutcome> {
        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        let Some(live_login) = live::read_login(&self.paths)? else { return Ok(SyncOutcome::Unchanged) };
        let (owner, changed) = self.identify(&data, &live_login).await?;
        let owner = match owner {
            Owner::Known(o) => o,
            Owner::Unknown { email, .. } => return Ok(SyncOutcome::UnknownLogin { email, tool: Tool::Claude }),
            Owner::Dead => return Ok(SyncOutcome::Unchanged),
        };
        if changed {
            self.save_login(&mut data, &owner, &live_login)?;
        }
        match data.active_id(Tool::Claude).map(String::from) {
            Some(active) if active != owner && changed => {
                // Something renewed another account's login into the live file.
                let target = data.get(&active)?.clone();
                let Some(login) = self.saved_login(&active)? else {
                    data.set_active(Tool::Claude, Some(owner.clone()));
                    self.store.save(&data)?;
                    return Ok(SyncOutcome::Saved { account_id: owner });
                };
                self.store.save(&data)?;
                self.write_live(&login, &target.oauth_account)?;
                Ok(SyncOutcome::Restored { from_id: owner, to_id: active })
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
                // Unchanged login of another known account (switched outside Rota), or no
                // active account recorded yet: follow what's live.
                if data.active_id(Tool::Claude).is_some() {
                    data.record_switch(&owner, login::now_ms());
                }
                data.set_active(Tool::Claude, Some(owner.clone()));
                self.store.save(&data)?;
                Ok(if changed { SyncOutcome::Saved { account_id: owner } } else { SyncOutcome::Unchanged })
            }
        }
    }

    // ---------- usage ----------

    /// Current usage for one account. Uses the live short key for the live account and
    /// never renews it (Claude Code owns that one). Idle accounts are renewed if needed.
    pub async fn usage(&self, id: &str) -> Result<Usage> {
        match self.store.load()?.get(id)?.tool {
            Tool::Claude => {}
            Tool::Grok => return self.grok_usage(id).await,
            Tool::Antigravity => return self.agy_usage(id).await,
            Tool::Codex => return self.codex_usage(id).await,
        }
        let token = {
            let _g = self.lock.lock().await;
            let mut data = self.store.load()?;
            let acct = data.get(id)?.clone();
            let live_login = live::read_login(&self.paths)?;
            let is_live = self.live_owner_is(&acct)?;
            if is_live {
                let l = live_login.ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
                if login::needs_refresh(&l, login::now_ms(), 0) {
                    return Err(Error::Api("waiting for Claude Code to renew this login".into()));
                }
                login::access_token(&l).unwrap_or_default().to_string()
            } else {
                let l = self.idle_login(&mut data, &acct).await?;
                login::access_token(&l).unwrap_or_default().to_string()
            }
        };

        let raw = self.api.usage(&token).await?;
        let usage = Usage::from_api(&raw, login::now_ms());

        let _g = self.lock.lock().await;
        let mut data = self.store.load()?;
        if let Ok(a) = data.get_mut(id) {
            a.last_usage = Some(usage.clone());
            self.store.save(&data)?;
        }
        Ok(usage)
    }

    // ---------- internals ----------

    /// Only renew idle logins under the core lock. Claude owns the live one.
    async fn idle_login(&self, data: &mut StoreData, acct: &Account) -> Result<Value> {
        let mut l = self.saved_login(&acct.id)?.ok_or_else(|| Error::NoSavedLogin(acct.name.clone()))?;
        if login::needs_refresh(&l, login::now_ms(), EXPIRY_MARGIN_MS) {
            let rt = login::refresh_token(&l).ok_or(Error::Unauthorized)?;
            let resp = self.api.refresh(rt, &login::scopes(&l)).await?;
            login::apply_refresh(&mut l, &resp, login::now_ms());
            // Save before anything else: the old long key no longer works.
            self.save_login(data, &acct.id, &l)?;
            self.store.save(data)?;
        }
        Ok(l)
    }

    fn saved_login(&self, id: &str) -> Result<Option<Value>> {
        Ok(self.vault.get(id)?.and_then(|s| serde_json::from_str(&s).ok()).filter(|l| login::refresh_token(l).is_some()))
    }

    fn save_login(&self, data: &mut StoreData, id: &str, l: &Value) -> Result<()> {
        self.vault.set(id, &l.to_string())?;
        let a = data.get_mut(id)?;
        a.login_expires_at = login::expires_at(l);
        a.refresh_expires_at = login::refresh_expires_at(l).or(a.refresh_expires_at);
        Ok(())
    }

    fn live_owner_is(&self, acct: &Account) -> Result<bool> {
        match acct.tool {
            Tool::Claude => {}
            Tool::Grok | Tool::Codex | Tool::Antigravity => return Ok(false),
        }
        let live_uuid = live::read_oauth_account(&self.paths)?.and_then(|a| uuid_of(&a));
        Ok(live_uuid.as_deref() == Some(acct.account_uuid.as_str()) && live::read_login(&self.paths)?.is_some())
    }

    /// Whose login is this, and is it newer than what we saved?
    async fn identify(&self, data: &StoreData, live_login: &Value) -> Result<(Owner, bool)> {
        for a in data.accounts.iter().filter(|a| a.tool == Tool::Claude) {
            if self.saved_login(&a.id)?.is_some_and(|s| login::same_login(&s, live_login)) {
                return Ok((Owner::Known(a.id.clone()), false));
            }
        }
        // A login we haven't seen: ask Anthropic whose it is. The identity block in
        // ~/.claude.json can't be trusted here, because an old session may have
        // written its login without updating it.
        if !login::needs_refresh(live_login, login::now_ms(), 0)
            && let Some(token) = login::access_token(live_login)
        {
            match self.api.profile(token).await {
                Ok(p) => {
                    return Ok(match data.by_uuid(Tool::Claude, &p.account.uuid) {
                        Some(a) => (Owner::Known(a.id.clone()), true),
                        None => (Owner::Unknown { uuid: Some(p.account.uuid), email: p.account.email }, true),
                    });
                }
                Err(Error::Unauthorized) => {}
                Err(e) => return Err(e),
            }
        }
        // Can't ask (expired or offline-ish). Fall back to the identity block.
        if login::is_dead(live_login, login::now_ms()) {
            return Ok((Owner::Dead, false));
        }
        let acct = live::read_oauth_account(&self.paths)?;
        let uuid = acct.as_ref().and_then(uuid_of);
        Ok(match uuid.as_deref().and_then(|u| data.by_uuid(Tool::Claude, u)) {
            Some(a) => (Owner::Known(a.id.clone()), true),
            None => (
                Owner::Unknown { uuid, email: acct.as_ref().and_then(email_of).unwrap_or_else(|| "unknown".into()) },
                true,
            ),
        })
    }

    /// Write both halves of a login into the live files, check they stuck, and put
    /// everything back if anything fails.
    fn write_live(&self, l: &Value, oauth_account: &Value) -> Result<()> {
        let snap = live::snapshot(&self.paths)?;
        let attempt = (|| {
            live::write_login(&self.paths, l)?;
            live::write_oauth_account(&self.paths, oauth_account)?;
            let ok_login = live::read_login(&self.paths)?.is_some_and(|x| login::same_login(&x, l));
            let ok_acct = live::read_oauth_account(&self.paths)?.and_then(|a| uuid_of(&a)) == uuid_of(oauth_account);
            if ok_login && ok_acct {
                Ok(())
            } else {
                Err(Error::SwitchVerifyFailed("files didn't match after writing".into()))
            }
        })();
        if let Err(e) = attempt {
            let _ = live::restore(&self.paths, &snap);
            return Err(match e {
                Error::SwitchVerifyFailed(_) => e,
                other => Error::SwitchVerifyFailed(other.to_string()),
            });
        }
        Ok(())
    }
}

pub fn uuid_of(oauth_account: &Value) -> Option<String> {
    oauth_account.get("accountUuid")?.as_str().map(String::from)
}

pub fn email_of(oauth_account: &Value) -> Option<String> {
    oauth_account.get("emailAddress")?.as_str().map(String::from)
}

fn new_account(name: &str, color: &str, uuid: &str, l: &Value, oauth_account: &Value) -> Account {
    let s = |k: &str| oauth_account.get(k).and_then(Value::as_str).map(String::from);
    let email = email_of(oauth_account).unwrap_or_default();
    let name = if name.trim().is_empty() { email.split('@').next().unwrap_or("Account").to_string() } else { name.trim().into() };
    Account {
        id: uuid::Uuid::new_v4().to_string(),
        tool: Tool::Claude,
        name,
        color: color.into(),
        account_uuid: uuid.into(),
        email,
        org_name: s("organizationName"),
        plan: plan_label(
            l.get("subscriptionType").and_then(Value::as_str),
            l.get("rateLimitTier").and_then(Value::as_str),
        ),
        oauth_account: oauth_account.clone(),
        login_expires_at: login::expires_at(l),
        refresh_expires_at: login::refresh_expires_at(l),
        last_usage: None,
        added_at: login::now_ms(),
    }
}

/// "Max 20x", "Pro", "Team Premium", ...
pub fn plan_label(subscription: Option<&str>, tier: Option<&str>) -> Option<String> {
    let tier = tier.unwrap_or_default();
    let mult = if tier.contains("20x") { Some("20x") } else if tier.contains("5x") { Some("5x") } else { None };
    let sub = subscription?;
    Some(match (sub, mult) {
        ("max", Some(m)) => format!("Max {m}"),
        ("max", None) => "Max".into(),
        ("pro", _) => "Pro".into(),
        ("team", Some(_)) => "Team Premium".into(),
        ("team", None) => "Team".into(),
        ("enterprise", _) => "Enterprise".into(),
        (other, _) => {
            let mut c = other.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    })
}
