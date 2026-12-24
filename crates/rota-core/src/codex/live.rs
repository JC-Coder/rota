//! Reads and writes the login Codex is using right now: `~/.codex/auth.json`.
//!
//! The login is the file's `tokens` object and `last_refresh`. Everything else in the file
//! (`OPENAI_API_KEY`, and whatever Codex adds later) stays exactly as it is.
//!
//! Codex takes two OS file locks, and we take both, in its order, for every write:
//! `auth.lock` in the Codex folder (held across a whole read, change and write) and then
//! `auth.json.lock` next to the real `auth.json`. We never delete either file or break a
//! held lock. Codex follows a symlinked `auth.json` to its target, and so do we.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value, json};

use super::api::{CodexToken, DEFAULT_CLIENT_ID, ISSUER, RefreshRequest};
use crate::error::{Error, Result, io_err};
use crate::live::atomic_write;

const LOCK_POLL: Duration = Duration::from_millis(100);
const LOCK_TIMEOUT: Duration = Duration::from_secs(10);

/// Codex renews when the access token is this close to expiring.
const RENEWAL_LEAD_MS: i64 = 5 * 60 * 1000;
/// Rota keeps refusing switches this long after the expiry, in case Codex is slow to renew.
const RENEWAL_LAG_MS: i64 = 10 * 60 * 1000;

const STORE_KEY: &str = "cli_auth_credentials_store";
const AUTH_CLAIM: &str = "https://api.openai.com/auth";

/// The top-level `auth.json` fields that make up the login.
const LOGIN_KEYS: [&str; 3] = ["tokens", "last_refresh", "agent_identity"];

/// The part of `auth.json` that is the login: `tokens`, `last_refresh` and `agent_identity`
/// (Codex clears the last one when it changes workspace, so it belongs to the login).
pub type Login = Map<String, Value>;

#[derive(Debug, Clone)]
pub struct CodexPaths {
    pub home: PathBuf,
    pub lock_timeout: Duration,
    /// Admin-managed config files that can force a storage mode. Tests clear this so they
    /// never read the real ones.
    pub managed_files: Vec<PathBuf>,
    /// Also read the macOS managed preferences (MDM) for `com.openai.codex`.
    pub managed_preferences: bool,
}

impl CodexPaths {
    pub fn default_home() -> Result<Self> {
        Ok(Self::for_home(dirs::home_dir().ok_or(Error::NoHome)?.join(".codex")))
    }

    pub fn for_home(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into(), lock_timeout: LOCK_TIMEOUT, managed_files: managed_files(), managed_preferences: true }
    }

    pub fn auth_file(&self) -> PathBuf {
        self.home.join("auth.json")
    }

    pub fn config_file(&self) -> PathBuf {
        self.home.join("config.toml")
    }

    /// The file `auth.json` really is, after following symlinks. Codex locks and writes
    /// this one.
    pub fn auth_target(&self) -> PathBuf {
        resolve_auth_file(self.auth_file()).unwrap_or_else(|_| self.auth_file())
    }

    pub fn home_lock_file(&self) -> PathBuf {
        self.home.join("auth.lock")
    }

    pub fn target_lock_file(&self) -> PathBuf {
        self.auth_target().with_extension("json.lock")
    }
}

/// Follow symlinks the way Codex does, including a link whose target doesn't exist yet.
fn resolve_auth_file(mut path: PathBuf) -> std::io::Result<PathBuf> {
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
                let target = fs::read_link(&path)?;
                path = if target.is_absolute() {
                    target
                } else {
                    path.parent().ok_or_else(|| std::io::Error::other("credential link has no parent"))?.join(target)
                };
            }
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "too many credential symlinks"))
}

/// Refuse to replace a file Codex itself wouldn't: a read-only one, or one with other
/// hard links (the rename would silently split them).
fn check_replaceable(path: &Path) -> Result<()> {
    let metadata = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_err(path)(e)),
    };
    let refuse = |why: &str| Err(Error::Message(format!("Rota can't change Codex's login file because {why}. Nothing was changed.")));
    if metadata.permissions().readonly() {
        return refuse("it is read-only");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() > 1 && metadata.is_file() {
            return refuse("it is a hard link, which can't be replaced safely");
        }
    }
    OpenOptions::new().write(true).open(path).map_err(|_| Error::Message("Rota can't change Codex's login file because it isn't writable. Nothing was changed.".into()))?;
    Ok(())
}

/// Proof that both of Codex's locks are held. Released on drop.
#[derive(Debug)]
pub struct AuthLock {
    _home: File,
    _target: File,
}

async fn lock_one(path: &Path, deadline: Instant) -> Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io_err(dir))?;
    }
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let file = opts.open(path).map_err(io_err(path))?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => tokio::time::sleep(LOCK_POLL).await,
            Err(TryLockError::WouldBlock) => return Err(Error::CodexBusy),
            Err(TryLockError::Error(e)) => return Err(io_err(path)(e)),
        }
    }
}

/// Take `auth.lock`, then `auth.json.lock`, polling each for up to the paths' timeout.
/// If either can't be taken nothing is held and nothing has changed.
pub async fn acquire(paths: &CodexPaths) -> Result<AuthLock> {
    let home = lock_one(&paths.home_lock_file(), Instant::now() + paths.lock_timeout).await?;
    let target = lock_one(&paths.target_lock_file(), Instant::now() + paths.lock_timeout).await?;
    Ok(AuthLock { _home: home, _target: target })
}

fn unsupported(why: &str) -> Error {
    Error::CodexUnsupportedStore(format!(
        "{why}, and Rota can only manage a Codex login kept in a file. Set cli_auth_credentials_store = \"file\" in ~/.codex/config.toml, sign in to Codex again, then try again."
    ))
}

/// Where an admin can set Codex's storage mode, apart from the user's own `config.toml`.
fn managed_files() -> Vec<PathBuf> {
    if cfg!(windows) {
        let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        let dir = base.join("OpenAI").join("Codex");
        vec![dir.join("config.toml"), dir.join("requirements.toml")]
    } else {
        ["config.toml", "requirements.toml", "managed_config.toml"].iter().map(|f| PathBuf::from("/etc/codex").join(f)).collect()
    }
}

/// The macOS managed preferences Codex reads (`com.openai.codex`), read with `defaults`,
/// which doesn't touch the keychain.
fn managed_preference_texts() -> Vec<String> {
    if !cfg!(target_os = "macos") {
        return vec![];
    }
    let mut domains = vec![PathBuf::from("/Library/Managed Preferences/com.openai.codex")];
    if let Some(user) = std::env::var_os("USER") {
        domains.push(PathBuf::from("/Library/Managed Preferences").join(user).join("com.openai.codex"));
    }
    let mut out = vec![];
    for domain in domains.iter().filter(|d| d.with_extension("plist").is_file()) {
        for key in ["config_toml_base64", "requirements_toml_base64"] {
            let Ok(o) = std::process::Command::new("/usr/bin/defaults").arg("read").arg(domain).arg(key).output() else { continue };
            let b64: String = String::from_utf8_lossy(&o.stdout).split_whitespace().collect();
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64)
                && let Ok(text) = String::from_utf8(bytes)
            {
                out.push(text);
            }
        }
    }
    out
}

/// The storage mode a config text sets at its top level, if any.
fn store_mode(text: &str) -> Option<String> {
    let config = text.parse::<toml::Table>().ok()?;
    Some(config.get(STORE_KEY)?.as_str().unwrap_or("an unrecognised setting").to_string())
}

/// How Codex reads `auth.json`: an explicit `auth_mode`, else guessed from the fields
/// present, the same way Codex does.
fn effective_mode(auth: &Map<String, Value>) -> String {
    let set = |k: &str| auth.get(k).is_some_and(|v| !v.is_null());
    if let Some(m) = auth.get("auth_mode").and_then(Value::as_str) {
        return m.to_string();
    }
    for (key, mode) in [
        ("personal_access_token", "personalAccessToken"),
        ("bedrock_api_key", "bedrockApiKey"),
        ("bedrock_access_keys", "bedrockAccessKeys"),
        ("OPENAI_API_KEY", "apikey"),
    ] {
        if set(key) {
            return mode.into();
        }
    }
    "chatgpt".into()
}

/// Refuse Codex setups Rota can't manage: a login kept in the OS keychain (or not kept
/// at all), set by the user or by an admin, or a Codex that isn't using a ChatGPT login.
pub fn check_storage(paths: &CodexPaths) -> Result<()> {
    let mut texts: Vec<String> = std::iter::once(paths.config_file()).chain(paths.managed_files.iter().cloned())
        .filter_map(|f| fs::read_to_string(f).ok())
        .collect();
    if paths.managed_preferences {
        texts.extend(managed_preference_texts());
    }
    // Check every config source so an admin-managed store mode still blocks even when ~/.codex/config.toml sets "file".
    if let Some(mode) = texts.iter().filter_map(|t| store_mode(t)).find(|m| m != "file") {
        return Err(unsupported(&format!("Codex is set to keep its login in \"{mode}\" storage")));
    }
    if let Some(auth) = read_auth(paths)? {
        let what = match effective_mode(&auth).as_str() {
            "chatgpt" => return Ok(()),
            "apikey" => "an API key",
            "personalAccessToken" => "a personal access token",
            "bedrockApiKey" | "bedrockAccessKeys" => "Amazon Bedrock keys",
            "agentIdentity" => "an agent identity",
            "chatgptAuthTokens" => "login tokens supplied by another app",
            "headers" => "request headers",
            _ => "a login Rota doesn't manage",
        };
        return Err(unsupported(&format!("Codex is signed in with {what}, not a ChatGPT account")));
    }
    Ok(())
}

fn read_auth(paths: &CodexPaths) -> Result<Option<Map<String, Value>>> {
    let path = paths.auth_file();
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err(&path)(e)),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Some(Map::new()));
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(m)) => Ok(Some(m)),
        Ok(_) => Ok(Some(Map::new())),
        Err(source) => Err(Error::Json { path, source }),
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.is_empty())
}

fn tokens(login: &Login) -> Option<&Value> {
    login.get("tokens").filter(|t| t.is_object())
}

fn has_login(login: &Login) -> bool {
    tokens(login).is_some_and(|t| str_of(t, "refresh_token").is_some() || str_of(t, "access_token").is_some())
}

/// The login in `auth.json`, or none when Codex isn't signed in with a ChatGPT account.
pub fn read_login(paths: &CodexPaths) -> Result<Option<Login>> {
    let auth = read_auth(paths)?.unwrap_or_default();
    let mut login = Login::new();
    for key in LOGIN_KEYS {
        if let Some(v) = auth.get(key).filter(|v| !v.is_null()) {
            login.insert(key.into(), v.clone());
        }
    }
    Ok(has_login(&login).then_some(login))
}

/// Replace the login, keeping every other field of `auth.json` in place and setting
/// `auth_mode` to `"chatgpt"`.
pub fn write_login(_lock: &AuthLock, paths: &CodexPaths, login: &Login) -> Result<()> {
    let mut out = read_auth(paths)?.unwrap_or_default();
    if !out.contains_key("OPENAI_API_KEY") {
        out.insert("OPENAI_API_KEY".into(), Value::Null);
    }
    out.insert("auth_mode".into(), json!("chatgpt"));
    for key in LOGIN_KEYS {
        match login.get(key) {
            Some(v) => out.insert(key.into(), v.clone()),
            None => out.remove(key),
        };
    }
    let bytes = serde_json::to_vec_pretty(&out).expect("a JSON map always serializes");
    let target = paths.auth_target();
    check_replaceable(&target)?;
    atomic_write(&target, &bytes)
}

// A workspace can contain multiple logins. Require the exact saved session as well.
pub(crate) async fn sign_out(paths: &CodexPaths, workspace: &str, saved: &Login) -> Result<()> {
    let lock = acquire(paths).await?;
    check_storage(paths)?;
    let snap = snapshot(paths)?;
    let mut auth = read_auth(paths)?.ok_or(Error::LoginChanged)?;
    if account_id(&auth) != Some(workspace) || !same_login(&auth, saved) {
        return Err(Error::LoginChanged);
    }
    for key in LOGIN_KEYS {
        auth.remove(key);
    }
    auth.remove("auth_mode");
    // Codex treats even an empty JSON object as signed in. Never discard other data
    // or silently activate an API key by removing only the ChatGPT fields.
    if auth.iter().any(|(key, value)| key != "OPENAI_API_KEY" || !value.is_null()) {
        return Err(Error::Message(
            "Codex's login file contains other data. Use Remove from Rota to keep it intact.".into(),
        ));
    }
    let target = paths.auth_target();
    check_replaceable(&target)?;
    fs::remove_file(&target).map_err(io_err(&target))?;
    match snapshot(paths) {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err(Error::LoginChanged),
        Err(_) => {
            restore(&lock, paths, snap.as_deref())?;
            Err(Error::SignOutFailed)
        }
    }
}

/// Raw contents of `auth.json`, kept so a failed switch can put it back exactly.
pub fn snapshot(paths: &CodexPaths) -> Result<Option<Vec<u8>>> {
    let path = paths.auth_file();
    match fs::read(&path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err(&path)(e)),
    }
}

pub fn restore(_lock: &AuthLock, paths: &CodexPaths, snap: Option<&[u8]>) -> Result<()> {
    let target = paths.auth_target();
    match snap {
        Some(b) => atomic_write(&target, b),
        None => match fs::remove_file(&target) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(&target)(e)),
            _ => Ok(()),
        },
    }
}

/// The claims of a JWT, read without checking its signature. Rota only uses them to label
/// accounts and to time renewals; Codex and OpenAI check the token for real.
fn claims(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?).ok()
}

fn id_claims(login: &Login) -> Option<Value> {
    claims(str_of(tokens(login)?, "id_token")?)
}

fn auth_claim(login: &Login, key: &str) -> Option<String> {
    id_claims(login)?.get(AUTH_CLAIM)?.get(key)?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// The ChatGPT workspace this login belongs to.
pub fn account_id(login: &Login) -> Option<&str> {
    str_of(tokens(login)?, "account_id")
}

pub fn access_token(login: &Login) -> Option<&str> {
    str_of(tokens(login)?, "access_token")
}

pub fn refresh_token(login: &Login) -> Option<&str> {
    str_of(tokens(login)?, "refresh_token")
}

pub fn email(login: &Login) -> Option<String> {
    id_claims(login)?.get("email")?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

pub fn name(login: &Login) -> Option<String> {
    id_claims(login)?.get("name")?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// The plan the id token names, such as "Plus". The usage response is preferred when known.
pub fn plan(login: &Login) -> Option<String> {
    super::usage::plan_label(&auth_claim(login, "chatgpt_plan_type")?)
}

/// When the access token stops working, in ms since the epoch.
pub fn access_expires_at_ms(login: &Login) -> Option<i64> {
    claims(access_token(login)?)?.get("exp")?.as_i64().map(|s| s * 1000)
}

/// Codex is likely renewing this login right now: its access token is within 5 minutes
/// of expiring, or expired less than 10 minutes ago. Outside that window Codex is either
/// not due to renew or idle until its next request.
pub fn in_renewal_window(login: &Login, now_ms: i64) -> bool {
    access_expires_at_ms(login).is_some_and(|exp| now_ms >= exp - RENEWAL_LEAD_MS && now_ms <= exp + RENEWAL_LAG_MS)
}

/// The login in `live` differs from `saved`: a renewal, or a workspace change inside Codex.
pub fn renewed(saved: Option<&Login>, live: &Login) -> bool {
    refresh_token(live).is_some()
        && saved.is_none_or(|s| s.get("tokens") != live.get("tokens") || s.get("agent_identity") != live.get("agent_identity"))
}

pub fn same_login(a: &Login, b: &Login) -> bool {
    refresh_token(a).is_some() && refresh_token(a) == refresh_token(b)
}

/// Non-secret facts about the login, kept in Rota's own notes.
pub fn identity(login: &Login) -> Value {
    let mut out = Map::new();
    let mut put = |k: &str, v: Option<String>| {
        if let Some(v) = v {
            out.insert(k.into(), v.into());
        }
    };
    put("email", email(login));
    put("name", name(login));
    put("account_id", account_id(login).map(String::from));
    put("chatgpt_user_id", auth_claim(login, "chatgpt_user_id"));
    put("chatgpt_plan_type", auth_claim(login, "chatgpt_plan_type"));
    Value::Object(out)
}

/// What to send to renew this login. The sign-in server must be OpenAI's.
pub fn refresh_request(login: &Login) -> Result<RefreshRequest> {
    let refresh_token = refresh_token(login).ok_or(Error::Unauthorized)?.to_string();
    let provenance = tokens(login).and_then(|t| t.get("oauth_provenance"));
    if let Some(issuer) = provenance.and_then(|p| str_of(p, "issuer"))
        && issuer.trim_end_matches('/') != ISSUER
    {
        return Err(Error::CodexApi("this login names a sign-in server Rota doesn't use".into()));
    }
    let client_id = provenance.and_then(|p| str_of(p, "client_id")).unwrap_or(DEFAULT_CLIENT_ID).to_string();
    Ok(RefreshRequest { client_id, refresh_token })
}

/// Apply a renewal the way Codex does: new tokens replace the old ones when sent, and
/// `last_refresh` becomes now.
pub fn apply_refresh(login: &mut Login, resp: &CodexToken, now_ms: i64) {
    if let Some(Value::Object(t)) = login.get_mut("tokens") {
        for (key, new) in [("access_token", &resp.access_token), ("id_token", &resp.id_token), ("refresh_token", &resp.refresh_token)] {
            if let Some(v) = new.as_ref().filter(|v| !v.is_empty()) {
                t.insert(key.into(), v.clone().into());
            }
        }
    }
    let now = DateTime::<Utc>::from_timestamp_millis(now_ms).unwrap_or_default();
    login.insert("last_refresh".into(), now.to_rfc3339_opts(SecondsFormat::Micros, true).into());
}

#[cfg(test)]
pub(crate) fn test_jwt(claims: &Value) -> String {
    let enc = |v: &Value| URL_SAFE_NO_PAD.encode(serde_json::to_vec(v).unwrap());
    format!("{}.{}.sig", enc(&json!({"alg": "none"})), enc(claims))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(exp: i64, last_refresh: &str) -> Login {
        let mut l = Login::new();
        l.insert("tokens".into(), json!({"access_token": test_jwt(&json!({"exp": exp})), "refresh_token": "r"}));
        l.insert("last_refresh".into(), last_refresh.into());
        l
    }

    #[test]
    fn reads_claims_from_the_id_token() {
        let mut l = Login::new();
        let id = test_jwt(&json!({"email": "a@b.c", "name": "Ann", AUTH_CLAIM: {"chatgpt_plan_type": "plus", "chatgpt_user_id": "u1"}}));
        l.insert("tokens".into(), json!({"id_token": id, "refresh_token": "r", "account_id": "acc"}));
        assert_eq!(email(&l).as_deref(), Some("a@b.c"));
        assert_eq!(name(&l).as_deref(), Some("Ann"));
        assert_eq!(plan(&l).as_deref(), Some("Plus"));
        assert_eq!(account_id(&l), Some("acc"));
        let id = identity(&l);
        assert_eq!(id["chatgpt_user_id"], "u1");
        assert!(!id.to_string().contains("\"r\""));
    }

    #[test]
    fn the_renewal_window_runs_from_five_minutes_before_expiry_to_ten_after() {
        let exp = 1_800_000_000;
        let l = login(exp, "2020-01-01T00:00:00Z");
        let at = |secs_from_exp: i64| in_renewal_window(&l, (exp + secs_from_exp) * 1000);
        assert!(!at(-6 * 60));
        assert!(at(-4 * 60));
        assert!(at(0));
        assert!(at(9 * 60));
        assert!(!at(11 * 60));
        assert!(!in_renewal_window(&Login::new(), 0));
    }

    #[test]
    fn refusing_a_foreign_sign_in_server() {
        let mut l = login(0, "2027-01-15T08:00:00Z");
        l["tokens"]["oauth_provenance"] = json!({"issuer": "https://evil.example", "client_id": "x"});
        assert!(matches!(refresh_request(&l), Err(Error::CodexApi(_))));
        l["tokens"]["oauth_provenance"] = json!({"issuer": "https://auth.openai.com/", "client_id": "cid"});
        assert_eq!(refresh_request(&l).unwrap().client_id, "cid");
        l["tokens"].as_object_mut().unwrap().remove("oauth_provenance");
        assert_eq!(refresh_request(&l).unwrap().client_id, DEFAULT_CLIENT_ID);
    }

    #[test]
    fn a_renewal_keeps_what_it_doesnt_replace() {
        let mut l = login(0, "2020-01-01T00:00:00Z");
        l["tokens"]["account_id"] = "acc".into();
        l["tokens"]["id_token"] = "old-id".into();
        apply_refresh(&mut l, &CodexToken { access_token: Some("new-acc".into()), id_token: None, refresh_token: Some("new-ref".into()) }, 1_800_000_000_000);
        assert_eq!(l["tokens"]["access_token"], "new-acc");
        assert_eq!(l["tokens"]["refresh_token"], "new-ref");
        assert_eq!(l["tokens"]["id_token"], "old-id");
        assert_eq!(l["tokens"]["account_id"], "acc");
        assert_eq!(l["last_refresh"], "2027-01-15T08:00:00.000000Z");
    }
}
