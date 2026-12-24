//! Reads and writes the login Grok Build is using right now: `~/.grok/auth.json`.
//!
//! The file maps a scope key to a login entry. The browser login sits under
//! `https://auth.x.ai::<client id>`, and a plain API key under `xai::api_key`. We treat
//! every key except the API key as "the login" and never touch the API key. Grok writes
//! the file atomically while holding an exclusive lock on `auth.json.lock`; we take the
//! same lock for every write and never delete that file or break a held lock, since two
//! processes could then spend the same refresh token.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value};

use super::api::{GrokToken, RefreshRequest};
use crate::error::{Error, Result, io_err};
use crate::live::atomic_write;

pub const API_KEY_SCOPE: &str = "xai::api_key";
const XAI_LOGIN_PREFIX: &str = "https://auth.x.ai::";

const LOCK_POLL: Duration = Duration::from_millis(100);
const LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_ISSUER: &str = "https://auth.x.ai";

/// The login entries of `auth.json`: entries holding a token, other than the API key.
pub type Session = Map<String, Value>;

#[derive(Debug, Clone)]
pub struct GrokPaths {
    pub home: PathBuf,
    pub lock_timeout: Duration,
}

impl GrokPaths {
    pub fn default_home() -> Result<Self> {
        Ok(Self::for_home(dirs::home_dir().ok_or(Error::NoHome)?.join(".grok")))
    }

    pub fn for_home(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into(), lock_timeout: LOCK_TIMEOUT }
    }

    pub fn auth_file(&self) -> PathBuf {
        self.home.join("auth.json")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.home.join("auth.json.lock")
    }
}

/// Proof that the `auth.json.lock` lock is held. Released on drop.
#[derive(Debug)]
pub struct AuthLock {
    _file: File,
}

/// Wait for Grok's lock, polling, for up to the paths' timeout.
pub async fn acquire(paths: &GrokPaths) -> Result<AuthLock> {
    let path = paths.lock_file();
    fs::create_dir_all(&paths.home).map_err(io_err(&paths.home))?;
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let file = opts.open(&path).map_err(io_err(&path))?;
    let deadline = Instant::now() + paths.lock_timeout;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(AuthLock { _file: file }),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => tokio::time::sleep(LOCK_POLL).await,
            Err(TryLockError::WouldBlock) => return Err(Error::GrokBusy),
            Err(TryLockError::Error(e)) => return Err(io_err(&path)(e)),
        }
    }
}

fn read_auth(paths: &GrokPaths) -> Result<Option<Map<String, Value>>> {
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

fn is_login_entry(key: &str, entry: &Value) -> bool {
    key != API_KEY_SCOPE && has_login(entry)
}

/// The login entries in `auth.json`, or none when it has no login.
pub fn read_session(paths: &GrokPaths) -> Result<Option<Session>> {
    let session: Session = read_auth(paths)?.unwrap_or_default().into_iter().filter(|(k, v)| is_login_entry(k, v)).collect();
    Ok((!session.is_empty()).then_some(session))
}

/// Replace the login entries, keeping the API key and every other entry in place.
pub fn write_session(_lock: &AuthLock, paths: &GrokPaths, session: &Session) -> Result<()> {
    let mut out = Map::new();
    for (k, v) in read_auth(paths)?.unwrap_or_default() {
        if let Some(next) = session.get(&k).filter(|n| is_login_entry(&k, n)) {
            out.insert(k, next.clone());
        } else if !is_login_entry(&k, &v) {
            out.insert(k, v);
        }
    }
    for (k, v) in session {
        if is_login_entry(k, v) && !out.contains_key(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    let bytes = serde_json::to_vec_pretty(&out).expect("a JSON map always serializes");
    atomic_write(&paths.auth_file(), &bytes)
}

// A Grok session can span several scopes. Never clear another user's scope.
pub(crate) async fn sign_out(paths: &GrokPaths, uuid: &str) -> Result<()> {
    let lock = acquire(paths).await?;
    let snap = snapshot(paths)?;
    let session = read_session(paths)?.ok_or(Error::LoginChanged)?;
    if session.values().any(|entry| user_id(entry) != Some(uuid)) {
        return Err(Error::LoginChanged);
    }
    write_session(&lock, paths, &Session::new())?;
    if !matches!(read_session(paths), Ok(None)) {
        restore(&lock, paths, snap.as_deref())?;
        return Err(Error::SignOutFailed);
    }
    Ok(())
}

/// Raw contents of `auth.json`, kept so a failed switch can put it back exactly.
pub fn snapshot(paths: &GrokPaths) -> Result<Option<Vec<u8>>> {
    let path = paths.auth_file();
    match fs::read(&path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err(&path)(e)),
    }
}

pub fn restore(_lock: &AuthLock, paths: &GrokPaths, snap: Option<&[u8]>) -> Result<()> {
    let path = paths.auth_file();
    match snap {
        Some(b) => atomic_write(&path, b),
        None => match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(&path)(e)),
            _ => Ok(()),
        },
    }
}

/// The entry that identifies whose login this is: Grok's own browser login when present,
/// else the first one holding a refresh token, else the first object. Never decided by
/// file order alone, since two files can list the same entries differently.
pub fn primary_key(session: &Session) -> Option<&str> {
    let has_refresh = |v: &Value| v.get("refresh_token").is_some_and(Value::is_string);
    let mut keys: Vec<&String> = session.keys().collect();
    keys.sort();
    let pick = |want: &dyn Fn(&str, &Value) -> bool| keys.iter().find(|k| want(k, &session[k.as_str()])).map(|k| k.as_str());
    pick(&|k, v| k.starts_with(XAI_LOGIN_PREFIX) && has_refresh(v))
        .or_else(|| pick(&|_, v| has_refresh(v)))
        .or_else(|| pick(&|_, v| v.is_object()))
}

pub fn primary(session: &Session) -> Option<&Value> {
    session.get(primary_key(session)?)
}

fn str_of<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry.get(key)?.as_str().filter(|s| !s.is_empty())
}

pub fn user_id(entry: &Value) -> Option<&str> {
    str_of(entry, "user_id")
}

pub fn email(entry: &Value) -> Option<&str> {
    str_of(entry, "email")
}

pub fn access_token(entry: &Value) -> Option<&str> {
    str_of(entry, "key")
}

pub fn refresh_token(entry: &Value) -> Option<&str> {
    str_of(entry, "refresh_token")
}

pub fn expires_at_ms(entry: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(entry.get("expires_at")?.as_str()?).ok().map(|d| d.timestamp_millis())
}

/// Grok Build is signed in with this entry (not just holding leftovers).
pub fn has_login(entry: &Value) -> bool {
    access_token(entry).is_some() || refresh_token(entry).is_some()
}

/// Whose login is live right now, when there is one.
pub fn live_user(paths: &GrokPaths) -> Result<Option<String>> {
    Ok(read_session(paths)?.and_then(|s| primary(&s).filter(|e| has_login(e)).and_then(user_id).map(String::from)))
}

pub fn refresh_token_of(session: &Session) -> Option<&str> {
    primary(session).and_then(refresh_token)
}

/// The login in `live` is a renewal of the one in `saved`.
pub fn renewed(saved: Option<&Session>, live: &Session) -> bool {
    refresh_token_of(live).is_some() && refresh_token_of(live) != saved.and_then(refresh_token_of)
}

pub fn same_login(a: &Session, b: &Session) -> bool {
    refresh_token_of(a).is_some() && refresh_token_of(a) == refresh_token_of(b)
}

/// Non-secret facts about the login, kept in Rota's own notes.
pub fn identity(entry: &Value) -> Value {
    let mut out = Map::new();
    for k in ["user_id", "email", "first_name", "last_name", "team_name", "organization_name", "principal_type"] {
        if let Some(v) = entry.get(k).filter(|v| !v.is_null()) {
            out.insert(k.into(), v.clone());
        }
    }
    Value::Object(out)
}

pub fn team_name(entry: &Value) -> Option<String> {
    str_of(entry, "team_name").or_else(|| str_of(entry, "organization_name")).map(String::from)
}

pub fn refresh_request(entry: &Value) -> Option<RefreshRequest> {
    Some(RefreshRequest {
        issuer: str_of(entry, "oidc_issuer").unwrap_or(DEFAULT_ISSUER).into(),
        client_id: str_of(entry, "oidc_client_id")?.into(),
        refresh_token: refresh_token(entry)?.into(),
        principal_type: str_of(entry, "principal_type").map(String::from),
        principal_id: str_of(entry, "principal_id").map(String::from),
    })
}

fn iso(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms).unwrap_or_default().to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Apply a refresh response the same way Grok Build does.
pub fn apply_refresh(entry: &mut Value, resp: &GrokToken, now_ms: i64) {
    let Some(obj) = entry.as_object_mut() else { return };
    obj.insert("key".into(), resp.access_token.clone().into());
    if let Some(rt) = &resp.refresh_token {
        obj.insert("refresh_token".into(), rt.clone().into());
    }
    if let Some(secs) = resp.expires_in {
        obj.insert("expires_at".into(), iso(now_ms + secs * 1000).into());
    }
    obj.insert("create_time".into(), iso(now_ms).into());
}
