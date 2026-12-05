//! Sign in to one Grok Build account without touching any other login.
//!
//! We run `grok login` with `GROK_HOME` pointing at a fresh, empty temp folder. The new
//! login lands only there; we read it and delete the folder.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use super::live::{self, GrokPaths, Session};
use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct GrokSignIn {
    pub session: Session,
}

/// Find the `grok` program: PATH first, then the usual install spots.
pub fn find_grok() -> Option<PathBuf> {
    let name = if cfg!(windows) { "grok.exe" } else { "grok" };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let home = dirs::home_dir()?;
    let mut candidates = vec![home.join(".grok").join("bin").join(name)];
    if !cfg!(windows) {
        candidates.push(home.join(".local").join("bin").join(name));
        candidates.push(PathBuf::from("/opt/homebrew/bin/grok"));
        candidates.push(PathBuf::from("/usr/local/bin/grok"));
    }
    candidates.into_iter().find(|p| p.is_file()).or_else(|| crate::signin::from_login_shell("grok"))
}

/// The installed version, such as `0.1.45`, from `grok --version`.
pub async fn version(grok: &Path) -> Option<String> {
    let mut cmd = tokio::process::Command::new(grok);
    cmd.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = tokio::time::timeout(Duration::from_secs(5), cmd.output()).await.ok()?.ok()?;
    parse_version(&String::from_utf8_lossy(&out.stdout))
}

fn parse_version(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|t| t.trim_start_matches('v'))
        .find(|t| t.starts_with(|c: char| c.is_ascii_digit()) && t.contains('.'))
        .map(String::from)
}

/// Run the browser sign-in in an isolated folder and return the new login.
/// Dropping the returned future (e.g. the user pressed Cancel) kills the sign-in.
pub async fn sign_in(grok: &Path) -> Result<GrokSignIn> {
    let dir = tempfile::Builder::new()
        .prefix("rota-grok-signin-")
        .tempdir()
        .map_err(|e| Error::LoginFailed(e.to_string()))?;

    let mut cmd = tokio::process::Command::new(grok);
    // Grok's server can switch the default to a device-code flow, which Rota can't show.
    cmd.args(["login", "--oauth"])
        .env("GROK_HOME", dir.path())
        .env_remove("GROK_AUTH_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flash

    let out = cmd.output().await.map_err(|e| Error::LoginFailed(e.to_string()))?;

    let session = live::read_session(&GrokPaths::for_home(dir.path()))?
        .filter(|s| live::primary(s).is_some_and(|e| live::refresh_token(e).is_some() && live::user_id(e).is_some()));
    match session {
        Some(session) => Ok(GrokSignIn { session }),
        None => {
            let msg = String::from_utf8_lossy(&out.stderr);
            let msg = if msg.trim().is_empty() { String::from_utf8_lossy(&out.stdout) } else { msg };
            let last = msg.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no login was saved");
            Err(Error::LoginFailed(last.trim().to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn reads_the_version_from_grok_output() {
        assert_eq!(parse_version("grok 0.1.45\n").as_deref(), Some("0.1.45"));
        assert_eq!(parse_version("grok-build v1.2.3 (abc123)").as_deref(), Some("1.2.3"));
        assert_eq!(parse_version("no version here"), None);
    }
}
