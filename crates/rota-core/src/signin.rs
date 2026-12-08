//! Sign in to one account without touching any other login.
//!
//! We run Claude Code's own `claude auth login` with `CLAUDE_CONFIG_DIR` pointing at a
//! fresh, empty temp folder. The new login lands only there; we read it and delete the
//! folder. The live login and every other account stay untouched.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::Value;

use crate::error::{Error, Result};
use crate::live::{self, ClaudePaths};

#[derive(Debug, Clone)]
pub struct SignIn {
    pub login: Value,
    pub oauth_account: Value,
}

/// Find the `claude` program: PATH first, then the usual install spots.
pub fn find_claude() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd", "claude"] } else { &["claude"] };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for n in names {
                let p = dir.join(n);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let home = dirs::home_dir()?;
    let mut candidates = vec![home.join(".local").join("bin").join(names[0]), home.join(".claude").join("local").join(names[0])];
    if cfg!(windows) {
        if let Some(appdata) = dirs::data_dir() {
            candidates.push(appdata.join("npm").join("claude.cmd"));
        }
    } else {
        candidates.push(PathBuf::from("/opt/homebrew/bin/claude"));
        candidates.push(PathBuf::from("/usr/local/bin/claude"));
    }
    candidates.into_iter().find(|p| p.is_file()).or_else(|| from_login_shell("claude"))
}

/// Apps opened from the Dock or Finder don't get the PATH your terminal sets up (nvm,
/// npm prefixes, ...), so ask your login shell where the program is.
#[cfg(unix)]
pub(crate) fn from_login_shell(program: &str) -> Option<PathBuf> {
    use std::time::{Duration, Instant};

    let shell = std::env::var_os("SHELL").unwrap_or_else(|| {
        if cfg!(target_os = "macos") {
            "/bin/zsh".into()
        } else if Path::new("/bin/bash").is_file() {
            "/bin/bash".into()
        } else {
            "/bin/sh".into()
        }
    });
    let mut child = std::process::Command::new(shell)
        .args(["-lic", &format!("command -v {program}")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // A shell profile that waits for input shouldn't hang Rota.
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .rev()
        .map(|l| PathBuf::from(l.trim()))
        .find(|p| p.is_absolute() && p.is_file())
}

#[cfg(not(unix))]
pub(crate) fn from_login_shell(_program: &str) -> Option<PathBuf> {
    None
}

/// Run the browser sign-in in an isolated folder and return the new login.
/// Dropping the returned future (e.g. the user pressed Cancel) kills the sign-in.
pub async fn sign_in(claude: &Path, email: Option<&str>) -> Result<SignIn> {
    let dir = tempfile::Builder::new()
        .prefix("rota-signin-")
        .tempdir()
        .map_err(|e| Error::LoginFailed(e.to_string()))?;

    let mut cmd = tokio::process::Command::new(claude);
    cmd.args(["auth", "login", "--claudeai"]);
    if let Some(e) = email.filter(|e| !e.is_empty()) {
        cmd.args(["--email", e]);
    }
    // On Mac the login goes to a Keychain item named after this folder. Setting the
    // secure-storage folder explicitly makes that name predictable.
    cmd.env("CLAUDE_CONFIG_DIR", dir.path())
        .env("CLAUDE_SECURESTORAGE_CONFIG_DIR", dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flash

    let out = cmd.output().await.map_err(|e| Error::LoginFailed(e.to_string()))?;

    let paths = ClaudePaths::for_config_dir(dir.path());
    let login = live::read_login(&paths);
    let oauth_account = live::read_oauth_account(&paths);
    // The temp folder is deleted on drop; a Keychain item isn't, so remove it here.
    if matches!(paths.credentials, live::CredStore::Keychain { .. }) {
        let _ = live::delete_credentials(&paths.credentials);
    }
    match (login?, oauth_account?) {
        (Some(login), Some(oauth_account)) => Ok(SignIn { login, oauth_account }),
        _ => {
            let msg = String::from_utf8_lossy(&out.stderr);
            let msg = if msg.trim().is_empty() { String::from_utf8_lossy(&out.stdout) } else { msg };
            let last = msg.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no login was saved");
            Err(Error::LoginFailed(last.trim().to_string()))
        }
    }
}
