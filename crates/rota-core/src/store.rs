//! Rota's own notes about each account (nothing secret): `accounts.json` in the app
//! data folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result, io_err};
use crate::usage::Usage;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// Rota's own id for the account (also the vault slot name).
    pub id: String,
    pub name: String,
    pub color: String,
    /// Anthropic's account id. This is how logins are matched, never by name or email.
    pub account_uuid: String,
    pub email: String,
    #[serde(default)]
    pub org_name: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    /// The `oauthAccount` block Claude Code expects in `~/.claude.json` for this account.
    pub oauth_account: Value,
    #[serde(default)]
    pub login_expires_at: Option<i64>,
    #[serde(default)]
    pub refresh_expires_at: Option<i64>,
    #[serde(default)]
    pub last_usage: Option<Usage>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreData {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub accounts: Vec<Account>,
    /// The account Rota last made live. Used to spot an old session switching back.
    #[serde(default)]
    pub active_id: Option<String>,
    /// Recent switches, oldest first, so Rota can tell which account a running session
    /// started on.
    #[serde(default)]
    pub switches: Vec<Switch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Switch {
    /// Milliseconds since the epoch.
    pub at: i64,
    pub id: String,
}

const KEEP_SWITCHES: usize = 20;

fn one() -> u32 {
    1
}

impl StoreData {
    pub fn get(&self, id: &str) -> Result<&Account> {
        self.accounts.iter().find(|a| a.id == id).ok_or_else(|| Error::UnknownAccount(id.into()))
    }

    pub fn get_mut(&mut self, id: &str) -> Result<&mut Account> {
        self.accounts.iter_mut().find(|a| a.id == id).ok_or_else(|| Error::UnknownAccount(id.into()))
    }

    pub fn record_switch(&mut self, id: &str, at: i64) {
        self.switches.push(Switch { at, id: id.into() });
        let extra = self.switches.len().saturating_sub(KEEP_SWITCHES);
        self.switches.drain(..extra);
    }

    pub fn by_uuid(&self, uuid: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.account_uuid == uuid)
    }

    /// Find by id, exact name or email (case-insensitive). Handy for the CLI.
    pub fn find(&self, key: &str) -> Result<&Account> {
        let k = key.to_lowercase();
        self.accounts
            .iter()
            .find(|a| a.id == key || a.name.to_lowercase() == k || a.email.to_lowercase() == k)
            .ok_or_else(|| Error::UnknownAccount(key.into()))
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `%APPDATA%\Rota\accounts.json`, `~/Library/Application Support/Rota/accounts.json`, ...
    pub fn default_path() -> Result<PathBuf> {
        Ok(dirs::data_dir().ok_or(Error::NoHome)?.join("Rota").join("accounts.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<StoreData> {
        match std::fs::read(&self.path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|source| Error::Json { path: self.path.clone(), source }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(StoreData { version: 1, ..Default::default() }),
            Err(e) => Err(io_err(&self.path)(e)),
        }
    }

    pub fn save(&self, data: &StoreData) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(data).expect("store always serializes");
        crate::live::atomic_write(&self.path, &bytes)
    }
}
