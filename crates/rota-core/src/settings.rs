//! App preferences: `settings.json` next to `accounts.json`. Missing or unknown fields
//! fall back to defaults, so older and newer versions can share the file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, io_err};

/// Stands in for account names and emails while `hide_details` is on.
pub const HIDDEN: &str = "********";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "system", "light" or "dark".
    pub theme: String,
    pub usage_check_minutes: u32,
    /// Warn when the account in use passes `usage_threshold` percent of a limit.
    pub notify_usage: bool,
    pub usage_threshold: u32,
    pub notify_limit: bool,
    /// Warn 5 days and 1 day before an account's login expires, and when it has.
    pub notify_login: bool,
    /// Accelerator such as "Alt+Shift+R" that shows or hides the window; empty is off.
    pub shortcut: String,
    /// Mask account names and emails in the window, the tray menu and notifications.
    pub hide_details: bool,
    /// Stop reporting that Claude Code stops open conversations after a switch.
    pub ignore_account_dialog_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            usage_check_minutes: 5,
            notify_usage: true,
            usage_threshold: 80,
            notify_limit: true,
            notify_login: true,
            shortcut: String::new(),
            hide_details: false,
            ignore_account_dialog_check: false,
        }
    }
}

impl Settings {
    /// An account name or email as it may be shown right now.
    pub fn shown<'a>(&self, text: &'a str) -> &'a str {
        if self.hide_details { HIDDEN } else { text }
    }

    /// Keep values inside the ranges the app offers.
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            self.theme = "system".into();
        }
        self.usage_check_minutes = self.usage_check_minutes.clamp(1, 60);
        self.usage_threshold = self.usage_threshold.clamp(50, 99);
        self.shortcut = self.shortcut.trim().to_string();
        self
    }
}

#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_path() -> Result<PathBuf> {
        Ok(dirs::data_dir().ok_or(Error::NoHome)?.join("Rota").join("settings.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<Settings> {
        match std::fs::read(&self.path) {
            Ok(b) => serde_json::from_slice::<Settings>(&b)
                .map(Settings::sanitized)
                .map_err(|source| Error::Json { path: self.path.clone(), source }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(io_err(&self.path)(e)),
        }
    }

    pub fn save(&self, settings: &Settings) -> Result<Settings> {
        let clean = settings.clone().sanitized();
        let bytes = serde_json::to_vec_pretty(&clean).expect("settings always serialize");
        crate::live::atomic_write(&self.path, &bytes)?;
        Ok(clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_and_missing_fields_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("settings.json"));
        assert_eq!(store.load().unwrap(), Settings::default());

        std::fs::write(store.path(), r#"{"theme":"dark","somethingNew":1}"#).unwrap();
        let s = store.load().unwrap();
        assert_eq!(s.theme, "dark");
        assert_eq!(s.usage_check_minutes, 5);
    }

    #[test]
    fn save_keeps_values_in_range() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("settings.json"));
        let saved = store
            .save(&Settings { theme: "neon".into(), usage_check_minutes: 0, usage_threshold: 120, ..Settings::default() })
            .unwrap();
        assert_eq!((saved.theme.as_str(), saved.usage_check_minutes, saved.usage_threshold), ("system", 1, 99));
        assert_eq!(store.load().unwrap(), saved);
    }
}
