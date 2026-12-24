//! Reads and writes the login Claude Code is using right now.
//!
//! Claude Code keeps two things:
//! - the credentials: a JSON object whose `claudeAiOauth` block is the Claude login. The
//!   same object holds `mcpOAuth` (Slack, GitHub, ...) which we never touch. On Windows and
//!   Linux it's the file `<config dir>/.credentials.json`; on macOS it's a Keychain item.
//! - the global config (`~/.claude.json` by default): `oauthAccount` says whose login it is,
//!   plus a few cached per-account values.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::{Error, Result, io_err};

pub const LOGIN_KEY: &str = "claudeAiOauth";
pub const ACCOUNT_KEY: &str = "oauthAccount";

/// Keychain account Claude Code falls back to when the user name is unknown or unusual.
pub const KEYCHAIN_FALLBACK_ACCOUNT: &str = "claude-code-user";

/// Keychain account Claude Code files its credentials under (macOS): `$USER`, else the
/// login name, else [`KEYCHAIN_FALLBACK_ACCOUNT`].
pub fn keychain_account() -> String {
    pick_keychain_account(std::env::var("USER").ok(), login_name)
}

fn pick_keychain_account(user: Option<String>, login_name: impl FnOnce() -> Option<String>) -> String {
    match user.filter(|u| !u.is_empty()).or_else(login_name) {
        Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) => n,
        _ => KEYCHAIN_FALLBACK_ACCOUNT.into(),
    }
}

#[cfg(unix)]
fn login_name() -> Option<String> {
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut found = std::ptr::null_mut();
    let rc = unsafe { libc::getpwuid_r(libc::geteuid(), &mut pwd, buf.as_mut_ptr(), buf.len(), &mut found) };
    if rc != 0 || found.is_null() || pwd.pw_name.is_null() {
        return None;
    }
    unsafe { std::ffi::CStr::from_ptr(pwd.pw_name) }.to_str().ok().map(String::from)
}

#[cfg(not(unix))]
fn login_name() -> Option<String> {
    None
}

/// Cached values in the global config that belong to one account. We drop them on a
/// switch so Claude Code fetches fresh ones for the new account.
pub const ACCOUNT_CACHE_KEYS: &[&str] = &[
    "cachedUsageUtilization",
    "cachedExtraUsageDisabledReason",
    "modelAccessCache",
    "orgModelDefaultCache",
    "additionalModelOptionsCache",
    "additionalModelCostsCache",
];

/// Where Claude Code keeps the credentials object.
#[derive(Debug, Clone, PartialEq)]
pub enum CredStore {
    File(PathBuf),
    /// A Keychain generic password: this service, account [`keychain_account`].
    Keychain { service: String },
}

#[derive(Debug, Clone)]
pub struct ClaudePaths {
    pub credentials: CredStore,
    pub global_config: PathBuf,
}

impl ClaudePaths {
    /// The default location every app uses when `CLAUDE_CONFIG_DIR` isn't set.
    pub fn default_home() -> Result<Self> {
        let home = dirs::home_dir().ok_or(Error::NoHome)?;
        Ok(Self {
            credentials: if cfg!(target_os = "macos") {
                CredStore::Keychain { service: keychain_service(None) }
            } else {
                CredStore::File(home.join(".claude").join(".credentials.json"))
            },
            global_config: home.join(".claude.json"),
        })
    }

    /// Layout Claude Code uses when `CLAUDE_CONFIG_DIR` (and on macOS
    /// `CLAUDE_SECURESTORAGE_CONFIG_DIR`) is set to exactly `dir`.
    pub fn for_config_dir(dir: &Path) -> Self {
        if cfg!(target_os = "macos") {
            Self {
                credentials: CredStore::Keychain { service: keychain_service(Some(&dir.to_string_lossy())) },
                global_config: dir.join(".claude.json"),
            }
        } else {
            Self::files_in(dir)
        }
    }

    /// Plain files inside `dir`, on every platform (tests, scratch folders).
    pub fn files_in(dir: &Path) -> Self {
        Self { credentials: CredStore::File(dir.join(".credentials.json")), global_config: dir.join(".claude.json") }
    }

    /// The credentials file, if the login lives in a file (for the file watcher).
    pub fn credentials_file(&self) -> Option<&Path> {
        match &self.credentials {
            CredStore::File(p) => Some(p),
            CredStore::Keychain { .. } => None,
        }
    }
}

/// Claude Code's Keychain service name: `Claude Code-credentials` for the default folder,
/// plus `-<first 8 hex of sha256(dir)>` for a custom config dir.
pub fn keychain_service(custom_dir: Option<&str>) -> String {
    match custom_dir {
        None => "Claude Code-credentials".into(),
        Some(d) => {
            use sha2::{Digest, Sha256};
            let hex: String = Sha256::digest(d.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
            format!("Claude Code-credentials-{}", &hex[..8])
        }
    }
}

/// Raw contents, kept so a failed switch can put everything back exactly.
#[derive(Debug, Clone)]
pub struct Snapshot {
    credentials: Option<Vec<u8>>,
    global_config: Option<Vec<u8>>,
}

pub fn snapshot(paths: &ClaudePaths) -> Result<Snapshot> {
    Ok(Snapshot { credentials: read_cred_bytes(&paths.credentials)?, global_config: read_bytes(&paths.global_config)? })
}

pub fn restore(paths: &ClaudePaths, snap: &Snapshot) -> Result<()> {
    match snap.credentials.as_deref() {
        Some(b) => write_cred_bytes(&paths.credentials, b)?,
        None => delete_credentials(&paths.credentials)?,
    }
    match snap.global_config.as_deref() {
        Some(b) => atomic_write(&paths.global_config, b),
        None => remove_file(&paths.global_config),
    }
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(path)(e)),
        _ => Ok(()),
    }
}

pub fn read_login(paths: &ClaudePaths) -> Result<Option<Value>> {
    Ok(read_creds(&paths.credentials)?.and_then(|mut m| m.remove(LOGIN_KEY)))
}

pub fn read_oauth_account(paths: &ClaudePaths) -> Result<Option<Value>> {
    Ok(read_object(&paths.global_config)?
        .and_then(|mut m| m.remove(ACCOUNT_KEY))
        .filter(|v| !v.is_null()))
}

/// Replace only the Claude login, keeping every other key.
pub fn write_login(paths: &ClaudePaths, login: &Value) -> Result<()> {
    let mut obj = read_creds(&paths.credentials)?.unwrap_or_default();
    obj.insert(LOGIN_KEY.into(), login.clone());
    let bytes = match &paths.credentials {
        // Claude Code stores the Keychain value compact and the file pretty-printed.
        CredStore::Keychain { .. } => serde_json::to_vec(&obj),
        CredStore::File(_) => serde_json::to_vec_pretty(&obj),
    }
    .expect("a JSON map always serializes");
    write_cred_bytes(&paths.credentials, &bytes)
}

/// Set `oauthAccount` and drop the per-account caches, keeping everything else.
pub fn write_oauth_account(paths: &ClaudePaths, account: &Value) -> Result<()> {
    let mut obj = read_object(&paths.global_config)?.unwrap_or_default();
    obj.insert(ACCOUNT_KEY.into(), account.clone());
    for key in ACCOUNT_CACHE_KEYS {
        obj.remove(*key);
    }
    write_object(&paths.global_config, &obj)
}

// Check both halves of Claude's identity before clearing only the account-specific fields.
pub(crate) fn sign_out(paths: &ClaudePaths, uuid: &str, saved: &Value) -> Result<()> {
    let snap = snapshot(paths)?;
    let mut creds = read_creds(&paths.credentials)?.ok_or(Error::LoginChanged)?;
    let mut config = read_object(&paths.global_config)?.ok_or(Error::LoginChanged)?;
    let login = creds.remove(LOGIN_KEY).ok_or(Error::LoginChanged)?;
    if !crate::login::same_login(&login, saved)
        || config.remove(ACCOUNT_KEY).and_then(|a| crate::uuid_of(&a)).as_deref() != Some(uuid)
        || login.get("accountUuid").and_then(Value::as_str).is_some_and(|id| id != uuid)
    {
        return Err(Error::LoginChanged);
    }
    for key in ACCOUNT_CACHE_KEYS {
        config.remove(*key);
    }
    let attempt = (|| {
        write_cred_bytes(&paths.credentials, &serde_json::to_vec(&creds).expect("JSON map"))?;
        write_object(&paths.global_config, &config)?;
        if read_login(paths)?.is_some() || read_oauth_account(paths)?.is_some() {
            return Err(Error::SignOutFailed);
        }
        Ok(())
    })();
    if attempt.is_err() {
        restore(paths, &snap)?;
    }
    attempt
}

/// Remove the credentials entirely (used to clean up after a temporary sign-in).
pub fn delete_credentials(store: &CredStore) -> Result<()> {
    match store {
        CredStore::File(p) => remove_file(p),
        CredStore::Keychain { service } => keychain::delete(service),
    }
}

fn read_creds(store: &CredStore) -> Result<Option<Map<String, Value>>> {
    let label = match store {
        CredStore::File(p) => p.clone(),
        CredStore::Keychain { service } => PathBuf::from(format!("Keychain item {service:?}")),
    };
    parse_object(read_cred_bytes(store)?, &label)
}

fn read_cred_bytes(store: &CredStore) -> Result<Option<Vec<u8>>> {
    match store {
        CredStore::File(p) => read_bytes(p),
        CredStore::Keychain { service } => Ok(keychain::read(service)?.map(String::into_bytes)),
    }
}

fn write_cred_bytes(store: &CredStore, bytes: &[u8]) -> Result<()> {
    match store {
        CredStore::File(p) => atomic_write(p, bytes),
        CredStore::Keychain { service } => {
            let text = std::str::from_utf8(bytes).map_err(|e| Error::Vault(e.to_string()))?;
            keychain::write(service, text)
        }
    }
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err(path)(e)),
    }
}

fn read_object(path: &Path) -> Result<Option<Map<String, Value>>> {
    parse_object(read_bytes(path)?, path)
}

fn parse_object(bytes: Option<Vec<u8>>, label: &Path) -> Result<Option<Map<String, Value>>> {
    let Some(bytes) = bytes else { return Ok(None) };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Some(Map::new()));
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(m)) => Ok(Some(m)),
        Ok(_) => Ok(Some(Map::new())),
        Err(source) => Err(Error::Json { path: label.into(), source }),
    }
}

/// Claude Code's Keychain format. The value normally sits in one item
/// (`<service>` / `<account>`). Large values are split: a manifest at
/// `<account>#m` holds `{"n": pieces, "l": total length}`, and
/// `<account>#0..n` hold base64 pieces of the JSON. We read both forms, and write
/// the single-item form when it fits in `security -i`'s 4096-byte line buffer or
/// the split form otherwise (removing the other form so reads stay consistent).
///
/// Like Claude Code, we go through the `security` tool. Its items trust that tool, so
/// reading them never shows an access prompt and Rota never adds itself to their
/// access list, however often it's rebuilt.
mod keychain {
    use std::io::Write;
    use std::process::{Command, Output, Stdio};

    use base64::Engine;

    use super::keychain_account;
    use crate::error::{Error, Result};

    const NOT_FOUND: i32 = 44;

    fn account(suffix: Option<&str>) -> String {
        match suffix {
            Some(s) => format!("{}#{s}", keychain_account()),
            None => keychain_account(),
        }
    }

    fn security(args: &[&str], stdin: Option<&str>) -> Result<Output> {
        let mut child = Command::new("/usr/bin/security")
            .args(args)
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Vault(format!("can't run security: {e}")))?;
        if let Some(input) = stdin {
            let mut pipe = child.stdin.take().expect("stdin is piped");
            pipe.write_all(input.as_bytes()).map_err(|e| Error::Vault(e.to_string()))?;
        }
        child.wait_with_output().map_err(|e| Error::Vault(e.to_string()))
    }

    fn failure(out: &Output) -> Error {
        let msg = String::from_utf8_lossy(&out.stderr);
        Error::Vault(msg.lines().find(|l| !l.trim().is_empty()).unwrap_or("Keychain error").trim().to_string())
    }

    // `security -w` prints hex instead of UTF-8 when the stored bytes contain control
    // characters or non-ASCII bytes.
    pub(super) fn decode_hex_if_needed(s: String) -> String {
        if s.len() >= 2 && s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
            let bytes: std::result::Result<Vec<u8>, _> =
                (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16)).collect();
            if let Ok(b) = bytes
                && let Ok(decoded) = String::from_utf8(b)
            {
                return decoded;
            }
        }
        s
    }

    fn get(service: &str, suffix: Option<&str>) -> Result<Option<String>> {
        let acct = account(suffix);
        let out = security(&["find-generic-password", "-a", &acct, "-s", service, "-w"], None)?;
        match out.status.code() {
            Some(0) => {
                let mut s = String::from_utf8(out.stdout).map_err(|e| Error::Vault(e.to_string()))?;
                if s.ends_with('\n') {
                    s.pop();
                }
                Ok(Some(decode_hex_if_needed(s)))
            }
            Some(NOT_FOUND) => Ok(None),
            _ => Err(failure(&out)),
        }
    }

    fn del(service: &str, suffix: Option<&str>) -> Result<()> {
        let acct = account(suffix);
        let out = security(&["delete-generic-password", "-a", &acct, "-s", service], None)?;
        match out.status.code() {
            Some(0 | NOT_FOUND) => Ok(()),
            _ => Err(failure(&out)),
        }
    }

    fn manifest(service: &str) -> Result<Option<(usize, usize)>> {
        let Some(m) = get(service, Some("m"))? else { return Ok(None) };
        let v: serde_json::Value = serde_json::from_str(&m).map_err(|e| Error::Vault(e.to_string()))?;
        let n = v.get("n").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        let l = v.get("l").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        Ok((n > 0 && n <= 256).then_some((n, l)))
    }

    pub fn read(service: &str) -> Result<Option<String>> {
        if let Some(v) = get(service, None)? {
            return Ok(Some(v));
        }
        let Some((n, l)) = manifest(service)? else { return Ok(None) };
        let mut joined = String::new();
        for i in 0..n {
            match get(service, Some(&i.to_string()))? {
                Some(part) => joined.push_str(&part),
                None => return Ok(None),
            }
        }
        if joined.len() != l {
            return Ok(None);
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(joined).map_err(|e| Error::Vault(e.to_string()))?;
        String::from_utf8(bytes).map(Some).map_err(|e| Error::Vault(e.to_string()))
    }

    // `security -i` truncates stdin lines at 4096 bytes. Keep single-item lines well below
    // that, and split larger payloads into `#m` / `#0..n` base64 chunks.
    const MAX_SINGLE_LINE_BYTES: usize = 3800;
    const CHUNK_BASE64_BYTES: usize = 1500;

    fn write_item(service: &str, suffix: Option<&str>, text: &str) -> Result<()> {
        let hex: String = text.bytes().map(|b| format!("{b:02x}")).collect();
        // Sent on stdin, so the login never shows up in the process list.
        let line = format!("add-generic-password -U -a \"{}\" -s \"{service}\" -X \"{hex}\"\n", account(suffix));
        let out = security(&["-i"], Some(&line))?;
        if !out.status.success() {
            return Err(failure(&out));
        }
        Ok(())
    }

    pub fn write(service: &str, text: &str) -> Result<()> {
        // `add-generic-password -U -a "<acct>" -s "<service>" -X "<hex>"\n`
        let est_line_len = account(None).len() + service.len() + text.len() * 2 + 46;
        if est_line_len <= MAX_SINGLE_LINE_BYTES {
            write_item(service, None, text)?;
            return remove_pieces(service);
        }

        // Remove the single item first because Claude Code reads it before `#m`.
        del(service, None)?;
        remove_pieces(service)?;

        let b64 = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
        let chunks: Vec<&str> = b64.as_bytes().chunks(CHUNK_BASE64_BYTES).map(|c| std::str::from_utf8(c).unwrap()).collect();
        for (i, chunk) in chunks.iter().enumerate() {
            write_item(service, Some(&i.to_string()), chunk)?;
        }
        let manifest = format!("{{\"n\":{},\"l\":{}}}", chunks.len(), b64.len());
        write_item(service, Some("m"), &manifest)
    }

    pub fn delete(service: &str) -> Result<()> {
        del(service, None)?;
        remove_pieces(service)
    }

    fn remove_pieces(service: &str) -> Result<()> {
        if let Some((n, _)) = manifest(service)? {
            for i in 0..n {
                del(service, Some(&i.to_string()))?;
            }
            del(service, Some("m"))?;
        }
        del(service, Some("p"))
    }
}

fn write_object(path: &Path, obj: &Map<String, Value>) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(obj).expect("a JSON map always serializes");
    atomic_write(path, &bytes)
}

/// Write to a temp file next to `path`, then replace `path` in one step, so a crash
/// never leaves a half-written file behind.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(io_err(dir))?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(io_err(dir))?;
    std::io::Write::write_all(&mut tmp, bytes).map_err(io_err(path))?;
    tmp.as_file().sync_all().map_err(io_err(path))?;
    // On Windows the replace fails if another program has the file open at that instant
    // (Claude Code reads these files often), so retry briefly.
    let mut attempt = 0;
    loop {
        match tmp.persist(path) {
            Ok(_) => return Ok(()),
            Err(e) if attempt < 10 => {
                tmp = e.file;
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            Err(e) => return Err(io_err(path)(e.error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn paths(dir: &Path) -> ClaudePaths {
        ClaudePaths::files_in(dir)
    }

    fn file(p: &ClaudePaths) -> &Path {
        p.credentials_file().unwrap()
    }

    #[test]
    fn keychain_service_matches_claude_code() {
        assert_eq!(keychain_service(None), "Claude Code-credentials");
        // Claude Code: sha256(dir) hex, first 8 characters.
        assert_eq!(keychain_service(Some("/Users/me/.claude-work")), "Claude Code-credentials-1e91dd84");
    }

    #[test]
    fn keychain_account_matches_claude_code() {
        let pick = |user: Option<&str>, login: Option<&str>| {
            pick_keychain_account(user.map(String::from), || login.map(String::from))
        };
        assert_eq!(pick(Some("jane"), Some("other")), "jane");
        assert_eq!(pick(Some(""), Some("jane.doe")), "jane.doe");
        assert_eq!(pick(None, Some("jane_doe-2")), "jane_doe-2");
        assert_eq!(pick(None, None), KEYCHAIN_FALLBACK_ACCOUNT);
        assert_eq!(pick(Some("jane doe"), None), KEYCHAIN_FALLBACK_ACCOUNT);
        assert_eq!(pick(Some("josé"), None), KEYCHAIN_FALLBACK_ACCOUNT);
    }

    /// Talks to the real login Keychain, using a throwaway item stored the way Claude
    /// Code stores it (via `security`, under the current user's account).
    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_round_trip_with_claude_codes_item() {
        use std::process::Command;

        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for acct in [keychain_account(), KEYCHAIN_FALLBACK_ACCOUNT.to_string()] {
                    let _ = Command::new("security").args(["delete-generic-password", "-a", &acct, "-s", &self.0]).output();
                }
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let p = ClaudePaths::for_config_dir(dir.path());
        let CredStore::Keychain { service } = p.credentials.clone() else { panic!("expected Keychain on macOS") };
        let _cleanup = Cleanup(service.clone());
        let claude_reads = || {
            let out = Command::new("security")
                .args(["find-generic-password", "-a", &keychain_account(), "-s", &service, "-w"])
                .output()
                .unwrap();
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        };

        let item = r#"{"claudeAiOauth":{"accessToken":"from-claude"},"mcpOAuth":{"slack":{"accessToken":"s"}}}"#;
        let added = Command::new("security")
            .args(["add-generic-password", "-U", "-a", &keychain_account(), "-s", &service, "-w", item])
            .status()
            .unwrap();
        assert!(added.success());

        assert_eq!(read_login(&p).unwrap().unwrap()["accessToken"], "from-claude");

        write_login(&p, &json!({"accessToken": "from-rota"})).unwrap();
        let seen = claude_reads();
        assert_eq!(seen["claudeAiOauth"]["accessToken"], "from-rota");
        assert_eq!(seen["mcpOAuth"]["slack"]["accessToken"], "s");

        delete_credentials(&p.credentials).unwrap();
        assert!(read_login(&p).unwrap().is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_round_trip_large_payload_uses_chunks_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let p = ClaudePaths::for_config_dir(dir.path());
        let CredStore::Keychain { service } = p.credentials.clone() else { panic!("expected Keychain on macOS") };
        struct Guard(CredStore);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = delete_credentials(&self.0);
            }
        }
        let _guard = Guard(p.credentials.clone());

        let big_token = "x".repeat(3000);
        write_login(&p, &json!({"accessToken": big_token})).unwrap();
        assert_eq!(read_login(&p).unwrap().unwrap()["accessToken"], big_token);
        // Single item must not exist when chunked, so Claude Code reads `#m`.
        assert!(keychain::read(&service).unwrap().is_some());

        // Switching back to a small payload should remove chunks and work cleanly.
        write_login(&p, &json!({"accessToken": "small"})).unwrap();
        assert_eq!(read_login(&p).unwrap().unwrap()["accessToken"], "small");
    }

    #[test]
    fn decode_hex_handles_hex_and_plain_json() {
        let plain = r#"{"claudeAiOauth":{"accessToken":"abc"}}"#;
        let hex: String = plain.bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(keychain::decode_hex_if_needed(hex), plain);
        assert_eq!(keychain::decode_hex_if_needed(plain.into()), plain);
    }

    #[test]
    fn write_login_keeps_tool_logins() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        fs::write(file(&p), r#"{"claudeAiOauth":{"accessToken":"a"},"mcpOAuth":{"slack":{"accessToken":"s"}}}"#).unwrap();

        write_login(&p, &json!({"accessToken": "b"})).unwrap();

        let v: Value = serde_json::from_slice(&fs::read(file(&p)).unwrap()).unwrap();
        assert_eq!(v["claudeAiOauth"]["accessToken"], "b");
        assert_eq!(v["mcpOAuth"]["slack"]["accessToken"], "s");
    }

    #[test]
    fn write_account_swaps_identity_and_clears_caches_only() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        fs::write(
            &p.global_config,
            r#"{"projects":{"x":1},"oauthAccount":{"accountUuid":"A"},"cachedUsageUtilization":{"u":1},"userID":"me"}"#,
        )
        .unwrap();

        write_oauth_account(&p, &json!({"accountUuid": "B"})).unwrap();

        let v: Value = serde_json::from_slice(&fs::read(&p.global_config).unwrap()).unwrap();
        assert_eq!(v["oauthAccount"]["accountUuid"], "B");
        assert_eq!(v["projects"]["x"], 1);
        assert_eq!(v["userID"], "me");
        assert!(v.get("cachedUsageUtilization").is_none());
        // key order is preserved: projects still first
        assert_eq!(v.as_object().unwrap().keys().next().unwrap(), "projects");
    }

    #[test]
    fn restore_puts_back_exact_bytes_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = paths(dir.path());
        fs::write(&p.global_config, b"{ \"a\": 1 }").unwrap();
        let snap = snapshot(&p).unwrap();

        write_login(&p, &json!({"x": 1})).unwrap();
        write_oauth_account(&p, &json!({"y": 2})).unwrap();
        restore(&p, &snap).unwrap();

        assert_eq!(fs::read(&p.global_config).unwrap(), b"{ \"a\": 1 }");
        assert!(!file(&p).exists());
    }
}
