//! Sign in to one Codex account without touching any other login.
//!
//! We run `codex login` with `CODEX_HOME` pointing at a fresh, empty temp folder and file
//! storage forced on. The new login lands only there; we read it and delete the folder.

use std::path::PathBuf;
use std::process::Stdio;

use super::live::{self, CodexPaths, Login};
use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct CodexSignIn {
    pub login: Login,
}

/// The file names the `codex` program can have. npm installs a `codex.cmd` shim on Windows.
fn program_names(windows: bool) -> &'static [&'static str] {
    if windows { &["codex.exe", "codex.cmd"] } else { &["codex"] }
}

fn first_file(dirs: impl IntoIterator<Item = PathBuf>, names: &[&str]) -> Option<PathBuf> {
    dirs.into_iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

/// The folders to look in after PATH.
fn install_dirs(windows: bool, home: &std::path::Path, appdata: Option<PathBuf>, npm_prefix: Option<PathBuf>) -> Vec<PathBuf> {
    let mut dirs = vec![];
    if windows {
        dirs.extend(appdata.map(|a| a.join("npm")));
    } else {
        dirs.extend([home.join(".local").join("bin"), PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
    }
    dirs.push(home.join(".npm-global").join("bin"));
    dirs.extend(npm_prefix.map(|p| if windows { p } else { p.join("bin") }));
    dirs
}

/// Find the `codex` program: PATH first, then the usual install spots.
pub fn find_codex() -> Option<PathBuf> {
    let names = program_names(cfg!(windows));
    let on_path = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    if let Some(found) = first_file(on_path, names) {
        return Some(found);
    }
    let home = dirs::home_dir()?;
    let dirs = install_dirs(
        cfg!(windows),
        &home,
        std::env::var_os("APPDATA").map(PathBuf::from),
        std::env::var_os("NPM_CONFIG_PREFIX").map(PathBuf::from),
    );
    first_file(dirs, names).or_else(|| crate::signin::from_login_shell("codex"))
}

/// `-c` takes a TOML value, and falls back to the plain text when it isn't one. A batch
/// file (npm's shim) can't be given embedded quotes safely, so it gets the plain text.
fn store_override(program: &std::path::Path) -> &'static str {
    let batch = program.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if batch { "cli_auth_credentials_store=file" } else { "cli_auth_credentials_store=\"file\"" }
}

/// Run the browser sign-in in an isolated folder and return the new login.
/// Dropping the returned future (e.g. the user pressed Cancel) kills the sign-in.
pub async fn sign_in(codex: &std::path::Path) -> Result<CodexSignIn> {
    let dir = tempfile::Builder::new()
        .prefix("rota-codex-signin-")
        .tempdir()
        .map_err(|e| Error::LoginFailed(e.to_string()))?;

    let mut cmd = tokio::process::Command::new(codex);
    // A keyring-backed Codex would save the login outside the temp folder.
    cmd.args(["-c", store_override(codex), "login"])
        .env("CODEX_HOME", dir.path())
        .env_remove("CODEX_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flash

    let out = cmd.output().await.map_err(|e| Error::LoginFailed(e.to_string()))?;

    let login = live::read_login(&CodexPaths::for_home(dir.path()))?
        .filter(|l| live::refresh_token(l).is_some() && live::account_id(l).is_some());
    match login {
        Some(login) => Ok(CodexSignIn { login }),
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
    use super::*;
    use std::path::Path;

    #[test]
    fn windows_looks_for_the_npm_cmd_shim_too() {
        assert_eq!(program_names(true), ["codex.exe", "codex.cmd"]);
        assert_eq!(program_names(false), ["codex"]);
    }

    #[test]
    fn install_dirs_per_platform() {
        let home = Path::new("/home/me");
        let unix = install_dirs(false, home, None, Some("/opt/npm".into()));
        assert!(unix.contains(&PathBuf::from("/home/me/.local/bin")) && unix.contains(&PathBuf::from("/opt/npm/bin")));
        let win = install_dirs(true, home, Some("C:/Users/me/AppData/Roaming".into()), None);
        assert_eq!(win[0], PathBuf::from("C:/Users/me/AppData/Roaming").join("npm"));
        assert!(!win.iter().any(|d| d.starts_with("/opt")));
    }

    #[test]
    fn finds_the_first_existing_name_in_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("codex.cmd"), "").unwrap();
        assert_eq!(first_file([dir.path().to_path_buf()], program_names(true)), Some(dir.path().join("codex.cmd")));
        std::fs::write(dir.path().join("codex.exe"), "").unwrap();
        assert_eq!(first_file([dir.path().to_path_buf()], program_names(true)), Some(dir.path().join("codex.exe")));
        assert_eq!(first_file([dir.path().to_path_buf()], &["nope"]), None);
    }

    #[test]
    fn a_batch_shim_gets_the_override_without_quotes() {
        assert_eq!(store_override(Path::new("C:/npm/codex.cmd")), "cli_auth_credentials_store=file");
        assert_eq!(store_override(Path::new("/usr/bin/codex")), "cli_auth_credentials_store=\"file\"");
    }
}
