//! Rota's own notes about each account (nothing secret): `accounts.json` in the app
//! data folder.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result, io_err};
use crate::usage::Usage;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Claude,
    Grok,
    Codex,
    Antigravity,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Claude, Tool::Grok, Tool::Codex, Tool::Antigravity];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Grok => "Grok Build",
            Tool::Codex => "Codex",
            Tool::Antigravity => "Antigravity",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// Rota's own id for the account (also the vault slot name).
    pub id: String,
    #[serde(default)]
    pub tool: Tool,
    pub name: String,
    pub color: String,
    /// Anthropic's account id (for Grok Build, xAI's user id; for Codex, the ChatGPT workspace id). This is how logins are
    /// matched. Antigravity exposes only the Google email, normalized to lowercase.
    pub account_uuid: String,
    pub email: String,
    #[serde(default)]
    pub org_name: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    /// The `oauthAccount` block Claude Code expects in `~/.claude.json` for this account.
    /// For Grok Build accounts, the non-secret identity from the login.
    #[serde(default)]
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
    /// The account Rota last made live for each tool. Used to spot an old session
    /// switching back.
    #[serde(default)]
    pub active: BTreeMap<Tool, String>,
    #[serde(default, rename = "activeId", skip_serializing)]
    legacy_active_id: Option<String>,
    #[serde(default, rename = "grokActiveId", skip_serializing)]
    legacy_grok_active_id: Option<String>,
    /// Recent switches, oldest first, so Rota can tell which account a running session
    /// started on.
    #[serde(default)]
    pub switches: Vec<Switch>,
    /// `account_uuid`s the person removed. Their login can still be the live one, and a
    /// switch may replace it without asking them to add it back.
    #[serde(default)]
    pub removed: BTreeMap<Tool, BTreeSet<String>>,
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

    /// Keeps the last [`KEEP_SWITCHES`] per tool, so one tool's switches never push out
    /// the other's.
    pub fn record_switch(&mut self, id: &str, at: i64) {
        self.switches.push(Switch { at, id: id.into() });
        let tool_of = |id: &str| self.accounts.iter().find(|a| a.id == id).map(|a| a.tool);
        let tool = tool_of(id);
        let same: Vec<usize> = (0..self.switches.len()).filter(|&i| tool_of(&self.switches[i].id) == tool).collect();
        let extra = same.len().saturating_sub(KEEP_SWITCHES);
        for i in same.into_iter().take(extra).rev() {
            self.switches.remove(i);
        }
    }

    pub fn by_uuid(&self, tool: Tool, uuid: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.tool == tool && a.account_uuid == uuid)
    }

    pub fn was_removed(&self, tool: Tool, uuid: &str) -> bool {
        self.removed.get(&tool).is_some_and(|r| r.contains(uuid))
    }

    pub fn active_id(&self, tool: Tool) -> Option<&str> {
        self.active.get(&tool).map(String::as_str)
    }

    pub fn set_active(&mut self, tool: Tool, id: Option<String>) {
        match id {
            Some(id) => self.active.insert(tool, id),
            None => self.active.remove(&tool),
        };
    }

    /// The switches that belong to `tool`'s accounts. Claude's also include switches to
    /// accounts that are gone: removing a Claude account keeps its switches so sessions
    /// that started on it still count as stale. Other tools' switches go with the account.
    pub fn switches_for(&self, tool: Tool) -> Vec<Switch> {
        let owner = |id: &str| self.accounts.iter().find(|a| a.id == id).map(|a| a.tool);
        self.switches
            .iter()
            .filter(|w| match tool {
                Tool::Claude => matches!(owner(&w.id), None | Some(Tool::Claude)),
                Tool::Grok | Tool::Codex | Tool::Antigravity => owner(&w.id) == Some(tool),
            })
            .cloned()
            .collect()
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
            Ok(b) => {
                let mut data: StoreData =
                    serde_json::from_slice(&b).map_err(|source| Error::Json { path: self.path.clone(), source })?;
                if let Some(id) = data.legacy_active_id.take() {
                    data.active.entry(Tool::Claude).or_insert(id);
                }
                if let Some(id) = data.legacy_grok_active_id.take() {
                    data.active.entry(Tool::Grok).or_insert(id);
                }
                Ok(data)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(StoreData { version: 1, ..Default::default() }),
            Err(e) => Err(io_err(&self.path)(e)),
        }
    }

    pub fn save(&self, data: &StoreData) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(data).expect("store always serializes");
        crate::live::atomic_write(&self.path, &bytes)
    }
}
