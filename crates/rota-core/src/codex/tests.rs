use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::api::{CodexApi, CodexToken, RefreshRequest};
use super::live::{self, CodexPaths, Login, test_jwt};
use super::rota::renewal_in_flight;
use super::signin::CodexSignIn;
use super::usage::ResetResult;
use crate::grok::tests::FakeGrokApi;
use crate::login::now_ms;
use crate::sessions::Session;
use crate::store::{Store, Switch, Tool};
use crate::tests::FakeApi;
use crate::vault::{MemoryVault, Vault};
use crate::{Error, Rota, SyncOutcome};

/// Seconds since the epoch, for access-token `exp` claims.
const FAR: i64 = 4_000_000_000;
const PAST: i64 = 946_684_800;
const AUTH_CLAIM: &str = "https://api.openai.com/auth";

fn fake_access(from: &str) -> String {
    test_jwt(&json!({"exp": FAR, "from": from}))
}

#[derive(Default)]
pub(crate) struct FakeCodexApi {
    refreshes: Mutex<Vec<RefreshRequest>>,
    usage_calls: Mutex<Vec<(String, String)>>,
    vault_at_usage: Mutex<Vec<Option<String>>>,
    watch: Mutex<Option<(Arc<MemoryVault>, String)>>,
    reject_refresh: Mutex<bool>,
    /// Replaces the usual usage reply.
    usage_reply: Mutex<Option<Value>>,
    /// The reset list's reply. `None` makes the call fail.
    reset_list: Mutex<Option<Value>>,
    reset_list_calls: Mutex<usize>,
    /// (access token, account id, redeem request id) for each reset used.
    use_resets: Mutex<Vec<(String, String, String)>>,
    /// The reply to using a reset. `None` makes the call fail.
    use_reset_reply: Mutex<Option<Value>>,
}

impl CodexApi for FakeCodexApi {
    async fn refresh(&self, req: &RefreshRequest) -> crate::Result<CodexToken> {
        self.refreshes.lock().unwrap().push(req.clone());
        if *self.reject_refresh.lock().unwrap() {
            return Err(Error::Unauthorized);
        }
        Ok(CodexToken {
            access_token: Some(fake_access(&req.refresh_token)),
            id_token: None,
            refresh_token: Some(format!("{}-2", req.refresh_token)),
        })
    }

    async fn usage(&self, access_token: &str, account_id: &str) -> crate::Result<Value> {
        self.usage_calls.lock().unwrap().push((access_token.into(), account_id.into()));
        if let Some((vault, id)) = self.watch.lock().unwrap().as_ref() {
            self.vault_at_usage.lock().unwrap().push(vault.get(id).unwrap());
        }
        if let Some(v) = self.usage_reply.lock().unwrap().clone() {
            return Ok(v);
        }
        Ok(json!({"plan_type": "plus", "rate_limit": {"primary_window":
            {"used_percent": 40, "limit_window_seconds": 18000, "reset_after_seconds": 60, "reset_at": FAR}}}))
    }

    async fn reset_credits(&self, _access_token: &str, _account_id: &str) -> crate::Result<Value> {
        *self.reset_list_calls.lock().unwrap() += 1;
        self.reset_list.lock().unwrap().clone().ok_or_else(|| Error::CodexApi("503 Service Unavailable".into()))
    }

    async fn use_reset(&self, access_token: &str, account_id: &str, redeem_request_id: &str) -> crate::Result<Value> {
        self.use_resets.lock().unwrap().push((access_token.into(), account_id.into(), redeem_request_id.into()));
        self.use_reset_reply.lock().unwrap().clone().ok_or_else(|| Error::CodexApi("502 Bad Gateway".into()))
    }
}

struct SharedVault(Arc<MemoryVault>);

impl Vault for SharedVault {
    fn get(&self, id: &str) -> crate::Result<Option<String>> {
        self.0.get(id)
    }
    fn set(&self, id: &str, secret: &str) -> crate::Result<()> {
        self.0.set(id, secret)
    }
    fn delete(&self, id: &str) -> crate::Result<()> {
        self.0.delete(id)
    }
}

fn fresh() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn login_at(account: &str, tag: &str, exp: i64, last_refresh: &str) -> Login {
    let id_token = test_jwt(&json!({"email": format!("{account}@x.com"), "name": format!("User {account}"),
        AUTH_CLAIM: {"chatgpt_plan_type": "go", "chatgpt_user_id": format!("user-{account}")}}));
    let mut l = Login::new();
    l.insert(
        "tokens".into(),
        json!({"id_token": id_token, "access_token": test_jwt(&json!({"exp": exp, "tag": tag})), "refresh_token": format!("ref-{tag}"),
            "account_id": account, "login_owner_id": "owner",
            "oauth_provenance": {"issuer": "https://auth.openai.com", "client_id": "cid"}}),
    );
    l.insert("last_refresh".into(), last_refresh.into());
    l
}

fn login(account: &str, tag: &str) -> Login {
    login_at(account, tag, FAR, &fresh())
}

fn sign_in(account: &str, tag: &str) -> CodexSignIn {
    CodexSignIn { login: login(account, tag) }
}

struct Env {
    _dir: tempfile::TempDir,
    codex: CodexPaths,
    vault: Arc<MemoryVault>,
    sessions: Arc<Mutex<Vec<Session>>>,
    rota: Rota<FakeApi, FakeGrokApi, FakeCodexApi>,
}

impl Env {
    fn api(&self) -> &FakeCodexApi {
        self.rota.codex_api_for_tests()
    }

    fn auth(&self) -> Value {
        serde_json::from_slice(&fs::read(self.codex.auth_file()).unwrap()).unwrap()
    }

    fn live_refresh(&self) -> String {
        self.auth()["tokens"]["refresh_token"].as_str().unwrap().to_string()
    }

    async fn write_live(&self, l: &Login) {
        let lock = live::acquire(&self.codex).await.unwrap();
        live::write_login(&lock, &self.codex, l).unwrap();
    }

    fn run_session(&self, started_at: i64, config_dir: Option<&str>) {
        self.sessions.lock().unwrap().push(Session {
            pid: 1,
            started_at,
            app: "Terminal".into(),
            config_dir: config_dir.map(Into::into),
        });
    }
}

const INITIAL: &str = r#"{"auth_mode":"chatgpt","OPENAI_API_KEY":"sk-plain","custom":{"x":1}}"#;

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let claude = crate::live::ClaudePaths::files_in(&dir.path().join("claude"));
    fs::create_dir_all(dir.path().join("claude")).unwrap();
    let grok = crate::grok::live::GrokPaths::for_home(dir.path().join("grok"));
    let mut codex = CodexPaths::for_home(dir.path().join("codex"));
    codex.lock_timeout = Duration::from_millis(400);
    codex.managed_files = vec![];
    codex.managed_preferences = false;
    fs::create_dir_all(&codex.home).unwrap();
    fs::write(codex.auth_file(), INITIAL).unwrap();
    let vault = Arc::new(MemoryVault::default());
    let store = Store::new(dir.path().join("rota").join("accounts.json"));
    let mut rota = Rota::new(
        claude,
        grok,
        codex.clone(),
        store,
        Box::new(SharedVault(vault.clone())),
        FakeApi::default(),
        FakeGrokApi::default(),
        FakeCodexApi::default(),
    );
    let sessions = Arc::new(Mutex::new(vec![]));
    let shared = sessions.clone();
    rota.codex_sessions = Arc::new(move || shared.lock().unwrap().clone());
    Env { _dir: dir, codex, vault, sessions, rota }
}

fn hold(path: std::path::PathBuf) -> fs::File {
    let holder = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).unwrap();
    holder.lock().unwrap();
    holder
}

#[tokio::test]
async fn a_switch_keeps_other_fields_and_sets_chatgpt_mode() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();

    e.rota.switch(&a.id).await.unwrap();

    let auth = e.auth();
    assert_eq!(auth["OPENAI_API_KEY"], "sk-plain");
    assert_eq!(auth["custom"], json!({"x": 1}));
    assert_eq!(auth["auth_mode"], "chatgpt");
    assert_eq!(auth["tokens"]["account_id"], "A");
    assert_eq!(auth["tokens"]["login_owner_id"], "owner");
    assert!(e.codex.home_lock_file().is_file() && e.codex.target_lock_file().is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: std::path::PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(e.codex.auth_file()), 0o600);
    }

    e.rota.switch(&b.id).await.unwrap();
    let auth = e.auth();
    assert_eq!(auth["OPENAI_API_KEY"], "sk-plain");
    assert_eq!(auth["tokens"]["account_id"], "B");
    assert_eq!(auth.as_object().unwrap().len(), 5);
    assert!(e.codex.home_lock_file().is_file() && e.codex.target_lock_file().is_file());
}

#[cfg(unix)]
#[tokio::test]
async fn a_switch_writes_through_a_symlink() {
    let e = env();
    let real = e.codex.home.parent().unwrap().join("dotfiles");
    fs::create_dir_all(&real).unwrap();
    fs::rename(e.codex.auth_file(), real.join("auth.json")).unwrap();
    std::os::unix::fs::symlink(real.join("auth.json"), e.codex.auth_file()).unwrap();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();

    e.rota.switch(&a.id).await.unwrap();

    assert!(fs::symlink_metadata(e.codex.auth_file()).unwrap().file_type().is_symlink());
    let real_json: Value = serde_json::from_slice(&fs::read(real.join("auth.json")).unwrap()).unwrap();
    assert_eq!(real_json["tokens"]["account_id"], "A");
    assert_eq!(real_json["OPENAI_API_KEY"], "sk-plain");
    assert!(real.join("auth.json.lock").is_file());
    assert_eq!(e.codex.target_lock_file(), real.join("auth.json.lock"));
}

#[tokio::test]
async fn a_switch_fails_with_nothing_changed_while_auth_lock_is_held() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let before = fs::read(e.codex.auth_file()).unwrap();
    let holder = hold(e.codex.home_lock_file());

    let err = e.rota.switch(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::CodexBusy), "{err:?}");
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert!(e.rota.store().load().unwrap().active_id(Tool::Codex).is_none());
    assert!(e.codex.home_lock_file().is_file());
    drop(holder);
    e.rota.switch(&a.id).await.unwrap();
}

#[tokio::test]
async fn a_switch_fails_with_nothing_changed_while_auth_json_lock_is_held() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let before = fs::read(e.codex.auth_file()).unwrap();
    let holder = hold(e.codex.target_lock_file());

    let err = e.rota.switch(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::CodexBusy), "{err:?}");
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert!(e.rota.store().load().unwrap().active_id(Tool::Codex).is_none());
    let home_lock = fs::OpenOptions::new().read(true).write(true).open(e.codex.home_lock_file()).unwrap();
    assert!(home_lock.try_lock().is_ok(), "auth.lock must be released after a failed attempt");
    drop(holder);
}

#[tokio::test]
async fn a_write_waits_for_a_held_lock() {
    let e = env();
    let holder = hold(e.codex.home_lock_file());
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(holder);
    });
    let started = std::time::Instant::now();
    let lock = live::acquire(&e.codex).await.unwrap();
    assert!(started.elapsed() >= Duration::from_millis(150));
    drop(lock);
    release.join().unwrap();
}

#[tokio::test]
async fn switch_saves_the_outgoing_accounts_renewed_login() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();

    e.write_live(&login("A", "a9")).await;
    e.rota.switch(&b.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-b");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a9"));

    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-a9");
    let views = e.rota.list().unwrap();
    assert!(views.iter().find(|v| v.account.id == a.id).unwrap().is_live);
    assert!(!views.iter().find(|v| v.account.id == b.id).unwrap().is_live);
    assert_eq!(e.rota.store().load().unwrap().active_id(Tool::Codex), Some(a.id.as_str()));
}

#[tokio::test]
async fn switch_leaves_a_removed_account_behind() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.remove(&a.id, false).await.unwrap();

    e.rota.switch(&b.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-b");
}

#[tokio::test]
async fn switch_refuses_to_overwrite_an_unknown_login() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.write_live(&login("Z", "z")).await;
    let before = fs::read(e.codex.auth_file()).unwrap();

    let err = e.rota.switch(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::UnknownLiveLogin { tool: Tool::Codex, .. }), "{err:?}");
    assert!(err.to_string().contains("Codex login (Z@x.com)"));
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_write_restores_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    drop(live::acquire(&e.codex).await.unwrap());
    let before = fs::read(e.codex.auth_file()).unwrap();
    fs::set_permissions(&e.codex.home, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::File::create(e.codex.home.join("probe")).is_ok();

    let result = e.rota.switch(&a.id).await;

    fs::set_permissions(&e.codex.home, fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        return;
    }
    assert!(matches!(result, Err(Error::SwitchVerifyFailed(_))), "{result:?}");
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert!(e.rota.store().load().unwrap().active_id(Tool::Codex).is_none());
}

#[tokio::test]
async fn restore_puts_back_the_exact_file() {
    let e = env();
    let snap = live::snapshot(&e.codex).unwrap();
    e.write_live(&login("A", "a")).await;
    let lock = live::acquire(&e.codex).await.unwrap();
    live::restore(&lock, &e.codex, snap.as_deref()).unwrap();
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), snap.unwrap());
    live::restore(&lock, &e.codex, None).unwrap();
    assert!(!e.codex.auth_file().exists());
}

#[test]
fn a_renewal_in_flight_needs_the_expiry_window_and_a_session_on_the_default_folder() {
    let home = std::path::Path::new("/home/me/.codex");
    let exp = 1_800_000_000;
    let at = |secs_from_exp: i64| (exp + secs_from_exp) * 1000;
    let session = |dir: Option<&str>| Session { pid: 1, started_at: 1, app: "Terminal".into(), config_dir: dir.map(Into::into) };
    let l = login_at("A", "a", exp, &fresh());

    assert!(renewal_in_flight(&l, at(-180), &[session(None)], home));
    assert!(renewal_in_flight(&l, at(9 * 60), &[session(Some("/home/me/.codex"))], home));
    assert!(!renewal_in_flight(&l, at(11 * 60), &[session(None)], home));
    assert!(!renewal_in_flight(&l, at(-180), &[], home));
    assert!(!renewal_in_flight(&l, at(-180), &[session(Some("/home/me/.codex-work"))], home));

    let old_refresh = login_at("A", "a", exp, "2020-01-01T00:00:00Z");
    assert!(!renewal_in_flight(&old_refresh, at(-2 * 86_400), &[session(None)], home));
}

#[tokio::test]
async fn a_switch_is_refused_while_a_renewal_is_due_and_a_session_runs() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.write_live(&login_at("A", "a2", now_ms() / 1000 + 120, &fresh())).await;
    let before = fs::read(e.codex.auth_file()).unwrap();
    e.run_session(1, None);

    let err = e.rota.switch(&b.id).await.unwrap_err();

    assert!(matches!(err, Error::CodexRenewing), "{err:?}");
    assert!(err.to_string().contains("try again in a moment"));
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert_eq!(e.rota.store().load().unwrap().active_id(Tool::Codex), Some(a.id.as_str()));

    e.sessions.lock().unwrap().clear();
    e.rota.switch(&b.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-b");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a2"));
}

#[tokio::test]
async fn unsupported_storage_and_api_key_mode_are_refused() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let before = fs::read(e.codex.auth_file()).unwrap();

    for mode in ["keyring", "auto", "ephemeral"] {
        fs::write(e.codex.config_file(), format!("model = \"x\"\ncli_auth_credentials_store = \"{mode}\"\n")).unwrap();
        let err = e.rota.switch(&a.id).await.unwrap_err();
        assert!(matches!(err, Error::CodexUnsupportedStore(_)), "{mode}: {err:?}");
        assert!(err.to_string().contains("cli_auth_credentials_store = \"file\""));
        assert!(matches!(e.rota.import_codex_live("", "rose").await, Err(Error::CodexUnsupportedStore(_))));
        assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    }

    fs::write(e.codex.config_file(), "[profiles.work]\ncli_auth_credentials_store = \"keyring\"\n").unwrap();
    e.rota.switch(&a.id).await.unwrap();
    fs::write(e.codex.config_file(), "cli_auth_credentials_store = \"file\"\n").unwrap();
    e.rota.switch(&a.id).await.unwrap();

    fs::remove_file(e.codex.config_file()).unwrap();
    fs::write(e.codex.auth_file(), r#"{"auth_mode":"apikey","OPENAI_API_KEY":"sk-x"}"#).unwrap();
    let before = fs::read(e.codex.auth_file()).unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    assert!(matches!(e.rota.switch(&b.id).await, Err(Error::CodexUnsupportedStore(_))));
    assert!(matches!(e.rota.import_codex_live("", "rose").await, Err(Error::CodexUnsupportedStore(_))));
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
}

#[tokio::test]
async fn sync_saves_a_normal_renewal_and_reports_unknown_logins() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);

    e.write_live(&login("A", "a5")).await;
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Saved { account_id: a.id.clone() });
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a5"));

    e.write_live(&login("Z", "z")).await;
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::UnknownLogin { email: "Z@x.com".into(), tool: Tool::Codex });
}

#[tokio::test]
async fn sync_undoes_an_old_session_switching_back() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    e.write_live(&login("A", "a7")).await;
    let out = e.rota.sync_codex().await.unwrap();

    assert_eq!(out, SyncOutcome::Restored { from_id: a.id.clone(), to_id: b.id.clone() });
    assert_eq!(e.live_refresh(), "ref-b");
    assert_eq!(e.auth()["OPENAI_API_KEY"], "sk-plain");
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-a7");
}

#[tokio::test]
async fn a_busy_lock_during_a_put_back_changes_nothing_and_the_next_sync_retries() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    e.write_live(&login("A", "a7")).await;

    let holder = hold(e.codex.target_lock_file());
    assert!(matches!(e.rota.sync_codex().await.unwrap_err(), Error::CodexBusy));
    assert!(!e.vault.get(&a.id).unwrap().unwrap().contains("ref-a7"));
    drop(holder);

    let out = e.rota.sync_codex().await.unwrap();
    assert_eq!(out, SyncOutcome::Restored { from_id: a.id.clone(), to_id: b.id.clone() });
    assert_eq!(e.live_refresh(), "ref-b");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a7"));
}

#[tokio::test]
async fn importing_the_live_login_makes_it_active() {
    let e = env();
    e.write_live(&login("B", "b")).await;
    let before = fs::read(e.codex.auth_file()).unwrap();

    let b = e.rota.import_codex_live("", "rose").await.unwrap();

    assert_eq!(b.name, "User B");
    assert_eq!(b.email, "B@x.com");
    assert_eq!(b.plan.as_deref(), Some("Go"));
    assert_eq!(b.org_name, None);
    assert_eq!(b.account_uuid, "B");
    assert_eq!(b.oauth_account["chatgpt_user_id"], "user-B");
    assert!(!b.oauth_account.to_string().contains("ref-b"));
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert!(e.rota.list().unwrap().iter().any(|v| v.account.id == b.id && v.is_live));
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);
}

#[tokio::test]
async fn adding_rejects_a_duplicate_account_id() {
    let e = env();
    e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let err = e.rota.add_codex_from_sign_in("Again", "rose", sign_in("A", "a2")).await.unwrap_err();
    assert!(matches!(err, Error::DuplicateAccount(_)), "{err:?}");
    assert!(e.rota.add_codex_from_sign_in("Other workspace", "rose", sign_in("A2", "x")).await.is_ok());
}

#[tokio::test]
async fn relink_rejects_a_different_account_and_updates_the_live_login() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let err = e.rota.relink_codex_from_sign_in(&a.id, sign_in("B", "b")).await.unwrap_err();
    assert!(matches!(err, Error::WrongAccount { .. }));

    e.rota.switch(&a.id).await.unwrap();
    e.rota.relink_codex_from_sign_in(&a.id, sign_in("A", "a3")).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-a3");
    assert_eq!(e.auth()["OPENAI_API_KEY"], "sk-plain");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a3"));
}

#[tokio::test]
async fn relinking_the_live_account_keeps_the_old_login_when_codex_is_busy() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();

    let holder = hold(e.codex.home_lock_file());
    assert!(matches!(e.rota.relink_codex_from_sign_in(&a.id, sign_in("A", "a3")).await.unwrap_err(), Error::CodexBusy));
    drop(holder);

    assert_eq!(e.live_refresh(), "ref-a");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a\""));
}

#[tokio::test]
async fn the_live_account_is_never_renewed() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.write_live(&login_at("A", "a", PAST, &fresh())).await;

    let err = e.rota.usage(&a.id).await.unwrap_err();
    assert!(err.to_string().contains("waiting for Codex to renew this login"), "{err}");
    assert!(e.api().refreshes.lock().unwrap().is_empty());

    let live_login = login("A", "a");
    e.write_live(&live_login).await;
    e.rota.usage(&a.id).await.unwrap();
    assert_eq!(e.api().usage_calls.lock().unwrap()[0], (live::access_token(&live_login).unwrap().to_string(), "A".to_string()));
    assert!(e.api().refreshes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_idle_account_is_renewed_and_saved_before_use() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", CodexSignIn { login: login_at("A", "a", PAST, &fresh()) }).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    *e.api().watch.lock().unwrap() = Some((e.vault.clone(), a.id.clone()));

    let usage = e.rota.usage(&a.id).await.unwrap();

    assert_eq!(usage.limits[0].kind, "codex_5h");
    assert_eq!(usage.limits[0].percent, 40.0);
    assert_eq!(*e.api().refreshes.lock().unwrap(), vec![RefreshRequest { client_id: "cid".into(), refresh_token: "ref-a".into() }]);
    assert_eq!(*e.api().usage_calls.lock().unwrap(), vec![(fake_access("ref-a"), "A".to_string())]);
    assert!(e.api().vault_at_usage.lock().unwrap()[0].as_ref().unwrap().contains("ref-a-2"));

    let saved: Value = serde_json::from_str(&e.vault.get(&a.id).unwrap().unwrap()).unwrap();
    assert_eq!(saved["tokens"]["refresh_token"], "ref-a-2");
    assert_eq!(saved["tokens"]["account_id"], "A");
    assert_eq!(saved["tokens"]["oauth_provenance"]["client_id"], "cid");
    let last_refresh = chrono::DateTime::parse_from_rfc3339(saved["last_refresh"].as_str().unwrap()).unwrap().timestamp_millis();
    assert!((last_refresh - now_ms()).abs() < 5_000);

    let account = e.rota.store().load().unwrap().get(&a.id).unwrap().clone();
    assert_eq!(account.plan.as_deref(), Some("Plus"));
    assert_eq!(account.login_expires_at, Some(FAR * 1000));
    assert_eq!(account.last_usage.unwrap().limits[0].percent, 40.0);
    assert_eq!(e.live_refresh(), "ref-b");
}

#[tokio::test]
async fn an_idle_account_with_sessions_on_it_is_not_renewed() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", CodexSignIn { login: login_at("A", "a", PAST, &fresh()) }).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    let mut data = e.rota.store().load().unwrap();
    data.switches = vec![Switch { at: 100, id: a.id.clone() }, Switch { at: 200, id: b.id.clone() }];
    e.rota.store().save(&data).unwrap();
    e.run_session(150, None);

    let err = e.rota.usage(&a.id).await.unwrap_err();

    assert!(err.to_string().contains("sessions on this account"), "{err}");
    assert!(e.api().refreshes.lock().unwrap().is_empty());
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a\""));

    e.sessions.lock().unwrap().clear();
    e.rota.usage(&a.id).await.unwrap();
    assert_eq!(e.api().refreshes.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_rejected_renewal_marks_the_account_signed_out() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", CodexSignIn { login: login_at("A", "a", PAST, &fresh()) }).await.unwrap();
    *e.api().reject_refresh.lock().unwrap() = true;

    let err = e.rota.usage(&a.id).await.unwrap_err();
    assert!(matches!(err, Error::Unauthorized));
    let at = e.rota.store().load().unwrap().get(&a.id).unwrap().refresh_expires_at.unwrap();
    assert!((at - now_ms()).abs() < 5_000);

    assert!(matches!(e.rota.usage(&a.id).await, Err(Error::Unauthorized)));
    assert_eq!(e.api().refreshes.lock().unwrap().len(), 1);

    e.rota.relink_codex_from_sign_in(&a.id, sign_in("A", "a2")).await.unwrap();
    assert_eq!(e.rota.store().load().unwrap().get(&a.id).unwrap().refresh_expires_at, None);
}

#[tokio::test]
async fn removing_a_codex_account_clears_its_active_marker_and_switches() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.remove(&a.id, false).await.unwrap();
    let data = e.rota.store().load().unwrap();
    assert!(data.active_id(Tool::Codex).is_none() && data.switches.is_empty());
    assert!(e.vault.get(&a.id).unwrap().is_none());
}

#[test]
fn switches_for_keeps_three_tools_apart() {
    let mut data = crate::store::StoreData::default();
    for (id, tool) in [("c", Tool::Claude), ("g", Tool::Grok), ("x", Tool::Codex)] {
        data.accounts.push(crate::store::Account {
            id: id.into(),
            tool,
            name: id.into(),
            color: "teal".into(),
            account_uuid: id.into(),
            email: String::new(),
            org_name: None,
            plan: None,
            oauth_account: json!({}),
            login_expires_at: None,
            refresh_expires_at: None,
            last_usage: None,
            added_at: 0,
        });
    }
    for (id, at) in [("c", 1), ("g", 2), ("x", 3), ("gone", 4), ("x", 5)] {
        data.record_switch(id, at);
    }
    let ats = |tool| data.switches_for(tool).iter().map(|w| w.at).collect::<Vec<_>>();
    assert_eq!(ats(Tool::Claude), [1, 4]);
    assert_eq!(ats(Tool::Grok), [2]);
    assert_eq!(ats(Tool::Codex), [3, 5]);
}

fn with_tokens(mut l: Login, f: impl FnOnce(&mut Value)) -> Login {
    f(l.get_mut("tokens").unwrap());
    l
}

#[tokio::test]
async fn an_account_follows_its_login_into_another_workspace() {
    let e = env();
    e.write_live(&login("X", "x")).await;
    let x = e.rota.import_codex_live("", "teal").await.unwrap();
    let moved = with_tokens(login("X", "x"), |t| {
        t["account_id"] = "Y".into();
        t["access_token"] = test_jwt(&json!({"exp": FAR, "tag": "moved"})).into();
        t["id_token"] = test_jwt(&json!({"email": "x@y.com", AUTH_CLAIM: {"chatgpt_plan_type": "team"}})).into();
    });
    e.write_live(&moved).await;

    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Saved { account_id: x.id.clone() });

    let data = e.rota.store().load().unwrap();
    let a = data.get(&x.id).unwrap();
    assert_eq!((a.account_uuid.as_str(), a.email.as_str(), a.plan.as_deref()), ("Y", "x@y.com", Some("Team")));
    assert!(data.switches.is_empty());
    assert!(e.rota.list().unwrap().iter().any(|v| v.account.id == x.id && v.is_live));
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);

    e.rota.usage(&x.id).await.unwrap();
    assert_eq!(e.api().usage_calls.lock().unwrap()[0].1, "Y");
    assert!(e.api().refreshes.lock().unwrap().is_empty());
    e.write_live(&with_tokens(moved, |t| t["access_token"] = test_jwt(&json!({"exp": PAST})).into())).await;
    assert!(e.rota.usage(&x.id).await.is_err());
    assert!(e.api().refreshes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_login_is_never_saved_into_another_accounts_family() {
    let e = env();
    let x = e.rota.add_codex_from_sign_in("X", "teal", sign_in("X", "x")).await.unwrap();
    let y = e.rota.add_codex_from_sign_in("Y", "rose", sign_in("Y", "y")).await.unwrap();
    e.rota.switch(&x.id).await.unwrap();
    e.rota.switch(&y.id).await.unwrap();
    e.write_live(&with_tokens(login("X", "x"), |t| t["account_id"] = "Y".into())).await;

    let out = e.rota.sync_codex().await.unwrap();

    assert_eq!(out, SyncOutcome::Restored { from_id: x.id.clone(), to_id: y.id.clone() });
    assert_eq!(e.live_refresh(), "ref-y");
    assert!(e.vault.get(&y.id).unwrap().unwrap().contains("ref-y"));
    assert!(!e.vault.get(&y.id).unwrap().unwrap().contains("ref-x"));
    assert_eq!(e.rota.store().load().unwrap().get(&x.id).unwrap().account_uuid, "X");

    let err = e.rota.relink_codex_from_sign_in(&y.id, sign_in("Y", "x")).await.unwrap_err();
    assert!(matches!(err, Error::Message(_)), "{err:?}");
    let dup = e.rota.add_codex_from_sign_in("Again", "lime", sign_in("Z", "x")).await.unwrap_err();
    assert!(matches!(dup, Error::DuplicateAccount(_)), "{dup:?}");
}

#[tokio::test]
async fn a_saved_login_with_the_live_refresh_token_is_never_renewed() {
    let e = env();
    let x = e.rota.add_codex_from_sign_in("X", "teal", sign_in("X", "x")).await.unwrap();
    let z = e.rota.add_codex_from_sign_in("Z", "rose", sign_in("Z", "z")).await.unwrap();
    e.rota.switch(&x.id).await.unwrap();
    e.vault.set(&z.id, &Value::Object(login_at("Z", "x", PAST, &fresh())).to_string()).unwrap();

    let err = e.rota.usage(&z.id).await.unwrap_err();

    assert!(err.to_string().contains("waiting for Codex to renew"), "{err}");
    assert!(e.api().refreshes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn agent_identity_is_swapped_with_the_login() {
    let e = env();
    let mut with_agent = login("A", "a");
    with_agent.insert("agent_identity".into(), json!({"agent_runtime_id": "r1"}));
    let a = e.rota.add_codex_from_sign_in("Work", "teal", CodexSignIn { login: with_agent }).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();

    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.auth()["agent_identity"], json!({"agent_runtime_id": "r1"}));
    e.rota.switch(&b.id).await.unwrap();
    assert!(e.auth().get("agent_identity").is_none());
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.auth()["agent_identity"], json!({"agent_runtime_id": "r1"}));
}

#[test]
fn every_mode_but_chatgpt_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut paths = CodexPaths::for_home(dir.path());
    paths.managed_files = vec![];
    paths.managed_preferences = false;
    let check = |auth: &str| {
        fs::write(paths.auth_file(), auth).unwrap();
        live::check_storage(&paths)
    };
    assert!(check(r#"{"OPENAI_API_KEY":"sk-x"}"#).is_err());
    assert!(check(r#"{"OPENAI_API_KEY":"sk-x","tokens":{"refresh_token":"r"}}"#).is_err());
    assert!(check(r#"{"personal_access_token":"p"}"#).is_err());
    assert!(check(r#"{"bedrock_api_key":{"k":1}}"#).is_err());
    assert!(check(r#"{"bedrock_access_keys":{"k":1}}"#).is_err());
    for mode in ["apikey", "agentIdentity", "chatgptAuthTokens", "personalAccessToken", "headers"] {
        assert!(matches!(check(&format!(r#"{{"auth_mode":"{mode}","tokens":{{"refresh_token":"r"}}}}"#)), Err(Error::CodexUnsupportedStore(_))), "{mode}");
    }
    assert!(check(r#"{"OPENAI_API_KEY":null,"tokens":{"refresh_token":"r"}}"#).is_ok());
    assert!(check(r#"{"auth_mode":"chatgpt","OPENAI_API_KEY":"sk-x","tokens":{"refresh_token":"r"}}"#).is_ok());
    assert!(check("{}").is_ok());
}

#[test]
fn an_admins_forced_storage_mode_is_refused_from_the_files_rota_can_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut paths = CodexPaths::for_home(dir.path().join("home"));
    fs::create_dir_all(&paths.home).unwrap();
    paths.managed_preferences = false;
    let managed = dir.path().join("requirements.toml");
    paths.managed_files = vec![dir.path().join("missing.toml"), managed.clone()];
    assert!(live::check_storage(&paths).is_ok());
    // User config setting "file" must not mask an admin-forced store mode.
    fs::write(paths.config_file(), "cli_auth_credentials_store = \"file\"\n").unwrap();
    for mode in ["keyring", "auto", "ephemeral"] {
        fs::write(&managed, format!("cli_auth_credentials_store = \"{mode}\"\n")).unwrap();
        assert!(matches!(live::check_storage(&paths), Err(Error::CodexUnsupportedStore(_))), "{mode}");
    }
    fs::write(&managed, "cli_auth_credentials_store = \"file\"\n").unwrap();
    assert!(live::check_storage(&paths).is_ok());
}

#[tokio::test]
async fn sync_leaves_non_chatgpt_and_keyring_setups_alone() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    // API key mode with stale tokens from account A must not be overwritten back to ChatGPT mode.
    let mut apikey_auth = serde_json::Map::new();
    apikey_auth.insert("auth_mode".into(), json!("apikey"));
    apikey_auth.insert("OPENAI_API_KEY".into(), json!("sk-live"));
    apikey_auth.extend(login("A", "a2"));
    let raw = serde_json::to_vec_pretty(&apikey_auth).unwrap();
    fs::write(e.codex.auth_file(), &raw).unwrap();

    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), raw);

    // Keyring storage in config.toml must also be left alone by sync.
    e.write_live(&login("A", "a3")).await;
    fs::write(e.codex.config_file(), "cli_auth_credentials_store = \"keyring\"\n").unwrap();
    let before = fs::read(e.codex.auth_file()).unwrap();
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test]
async fn sync_put_back_restores_the_file_when_the_write_fails() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    e.write_live(&login("A", "a7")).await;
    let before = fs::read(e.codex.auth_file()).unwrap();
    fs::set_permissions(&e.codex.home, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::File::create(e.codex.home.join("probe")).is_ok();

    let result = e.rota.sync_codex().await;

    fs::set_permissions(&e.codex.home, fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        return;
    }
    assert!(matches!(result, Err(Error::SwitchVerifyFailed(_))), "{result:?}");
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a7"));

    // Nothing was lost: the file is as it was and the renewal is saved, so Rota follows what's live.
    assert_eq!(e.rota.sync_codex().await.unwrap(), SyncOutcome::Unchanged);
    assert_eq!(e.live_refresh(), "ref-a7");
    assert_eq!(e.rota.store().load().unwrap().active_id(Tool::Codex), Some(a.id.as_str()));
}

#[cfg(unix)]
#[tokio::test]
async fn a_dangling_symlink_is_written_through_and_locked_at_its_target() {
    let e = env();
    let real = e.codex.home.parent().unwrap().join("dotfiles");
    fs::create_dir_all(&real).unwrap();
    fs::remove_file(e.codex.auth_file()).unwrap();
    std::os::unix::fs::symlink(real.join("auth.json"), e.codex.auth_file()).unwrap();
    assert_eq!(e.codex.target_lock_file(), real.join("auth.json.lock"));
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();

    e.rota.switch(&a.id).await.unwrap();

    assert!(fs::symlink_metadata(e.codex.auth_file()).unwrap().file_type().is_symlink());
    assert!(real.join("auth.json").is_file() && real.join("auth.json.lock").is_file());
    assert_eq!(e.auth()["tokens"]["account_id"], "A");
}

#[cfg(unix)]
#[tokio::test]
async fn a_hard_linked_or_read_only_login_file_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let before = fs::read(e.codex.auth_file()).unwrap();

    let link = e.codex.home.join("other-name");
    fs::hard_link(e.codex.auth_file(), &link).unwrap();
    let err = e.rota.switch(&a.id).await.unwrap_err();
    assert!(err.to_string().contains("hard link"), "{err}");
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    fs::remove_file(&link).unwrap();

    fs::set_permissions(e.codex.auth_file(), fs::Permissions::from_mode(0o400)).unwrap();
    let err = e.rota.switch(&a.id).await.unwrap_err();
    assert!(err.to_string().contains("read-only"), "{err}");
    assert_eq!(fs::read(e.codex.auth_file()).unwrap(), before);
    assert!(e.rota.store().load().unwrap().active_id(Tool::Codex).is_none());
}

#[tokio::test]
async fn a_saved_login_without_a_refresh_token_needs_a_new_sign_in() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let mut broken = login_at("A", "a", PAST, &fresh());
    broken["tokens"].as_object_mut().unwrap().remove("refresh_token");
    e.vault.set(&a.id, &Value::Object(broken).to_string()).unwrap();

    let err = e.rota.usage(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::Unauthorized), "{err:?}");
    assert!(e.rota.store().load().unwrap().get(&a.id).unwrap().refresh_expires_at.is_some());
    assert!(e.api().refreshes.lock().unwrap().is_empty());
}

fn with_resets(e: &Env, available: i64) {
    *e.api().usage_reply.lock().unwrap() = Some(json!({"plan_type": "plus",
        "rate_limit": {"primary_window": {"used_percent": 100, "limit_window_seconds": 18000, "reset_at": FAR}},
        "rate_limit_reset_credits": {"available_count": available}}));
}

#[tokio::test]
async fn banked_resets_show_with_their_expiry_dates() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    with_resets(&e, 2);
    *e.api().reset_list.lock().unwrap() = Some(json!({"available_count": 2, "credits": [
        {"id": "1", "reset_type": "codex_rate_limits", "status": "available", "granted_at": "x", "expires_at": "2027-02-01T00:00:00Z"},
        {"id": "2", "reset_type": "codex_rate_limits", "status": "redeemed", "granted_at": "x", "expires_at": "2026-12-01T00:00:00Z"},
        {"id": "3", "reset_type": "codex_rate_limits", "status": "available", "granted_at": "x", "expires_at": "2027-01-01T00:00:00Z"}]}));

    let usage = e.rota.usage(&a.id).await.unwrap();

    let resets = usage.reset_credits.unwrap();
    assert_eq!(resets.available, 2);
    assert_eq!(resets.expires, ["2027-01-01T00:00:00Z", "2027-02-01T00:00:00Z"]);
    let saved = e.rota.store().load().unwrap().get(&a.id).unwrap().last_usage.clone().unwrap();
    assert_eq!(saved.reset_credits.unwrap().expires.len(), 2);
}

#[tokio::test]
async fn a_failed_reset_list_keeps_the_count_and_the_usage() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    with_resets(&e, 3);

    let usage = e.rota.usage(&a.id).await.unwrap();

    assert_eq!(usage.limits[0].percent, 100.0);
    let resets = usage.reset_credits.unwrap();
    assert_eq!((resets.available, resets.expires.len()), (3, 0));
    assert_eq!(*e.api().reset_list_calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn no_banked_resets_means_no_list_call() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();

    assert_eq!(e.rota.usage(&a.id).await.unwrap().reset_credits, None);
    with_resets(&e, 0);
    assert_eq!(e.rota.usage(&a.id).await.unwrap().reset_credits, None);
    assert_eq!(*e.api().reset_list_calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn each_use_sends_one_request_with_a_fresh_id_then_checks_usage() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    let live_token = live::access_token(&login("A", "a")).unwrap().to_string();
    *e.api().use_reset_reply.lock().unwrap() = Some(json!({"code": "reset", "windows_reset": 2}));

    assert_eq!(e.rota.codex_use_reset(&a.id).await.unwrap(), ResetResult::Reset);
    assert_eq!(e.api().use_resets.lock().unwrap().len(), 1);
    assert_eq!(e.api().usage_calls.lock().unwrap().len(), 1);
    assert_eq!(e.rota.codex_use_reset(&a.id).await.unwrap(), ResetResult::Reset);

    let calls = e.api().use_resets.lock().unwrap().clone();
    assert_eq!(calls.len(), 2);
    for (token, account, request_id) in &calls {
        assert_eq!((token.as_str(), account.as_str()), (live_token.as_str(), "A"));
        assert_eq!(uuid::Uuid::parse_str(request_id).unwrap().get_version_num(), 4);
    }
    assert_ne!(calls[0].2, calls[1].2);
    assert_eq!(e.api().usage_calls.lock().unwrap().len(), 2);
    assert!(e.api().refreshes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn each_reset_reply_maps_to_its_result() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    for (code, want) in [
        ("reset", ResetResult::Reset),
        ("nothing_to_reset", ResetResult::NothingToReset),
        ("no_credit", ResetResult::NoCredit),
        ("already_redeemed", ResetResult::AlreadyRedeemed),
    ] {
        *e.api().use_reset_reply.lock().unwrap() = Some(json!({"code": code}));
        assert_eq!(e.rota.codex_use_reset(&a.id).await.unwrap(), want, "{code}");
    }
    *e.api().use_reset_reply.lock().unwrap() = Some(json!({"code": "brand_new"}));
    let err = e.rota.codex_use_reset(&a.id).await.unwrap_err();
    assert!(err.to_string().contains("Check the meters"), "{err}");
    assert_eq!(e.api().use_resets.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn a_failed_reset_request_still_rechecks_usage_and_is_not_retried() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();

    let err = e.rota.codex_use_reset(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::CodexApi(_)), "{err:?}");
    assert_eq!(e.api().use_resets.lock().unwrap().len(), 1);
    assert_eq!(e.api().usage_calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn using_a_reset_never_renews_the_live_login() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.write_live(&login_at("A", "a", PAST, &fresh())).await;
    *e.api().use_reset_reply.lock().unwrap() = Some(json!({"code": "reset"}));

    let err = e.rota.codex_use_reset(&a.id).await.unwrap_err();

    assert!(err.to_string().contains("waiting for Codex to renew this login"), "{err}");
    assert!(e.api().refreshes.lock().unwrap().is_empty());
    assert!(e.api().use_resets.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_idle_account_is_renewed_and_saved_before_its_reset_is_used() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", CodexSignIn { login: login_at("A", "a", PAST, &fresh()) }).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    *e.api().use_reset_reply.lock().unwrap() = Some(json!({"code": "reset"}));

    assert_eq!(e.rota.codex_use_reset(&a.id).await.unwrap(), ResetResult::Reset);

    assert_eq!(e.api().refreshes.lock().unwrap().len(), 1);
    let calls = e.api().use_resets.lock().unwrap().clone();
    assert_eq!((calls[0].0.clone(), calls[0].1.clone()), (fake_access("ref-a"), "A".to_string()));
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a-2"));
    assert_eq!(e.live_refresh(), "ref-b");
}

#[tokio::test]
async fn an_idle_account_with_sessions_on_it_uses_no_reset() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", CodexSignIn { login: login_at("A", "a", PAST, &fresh()) }).await.unwrap();
    let b = e.rota.add_codex_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    let mut data = e.rota.store().load().unwrap();
    data.switches = vec![Switch { at: 100, id: a.id.clone() }, Switch { at: 200, id: b.id.clone() }];
    e.rota.store().save(&data).unwrap();
    e.run_session(150, None);
    *e.api().use_reset_reply.lock().unwrap() = Some(json!({"code": "reset"}));

    let err = e.rota.codex_use_reset(&a.id).await.unwrap_err();

    assert!(err.to_string().contains("sessions on this account"), "{err}");
    assert!(e.api().refreshes.lock().unwrap().is_empty());
    assert!(e.api().use_resets.lock().unwrap().is_empty());
}

#[tokio::test]
async fn remove_and_sign_out_leaves_codex_without_an_auth_file() {
    let e = env();
    fs::write(e.codex.auth_file(), "{}").unwrap();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    let mut auth = e.auth();
    auth["agent_identity"] = json!({"id": "agent"});
    fs::write(e.codex.auth_file(), auth.to_string()).unwrap();
    e.rota.remove(&a.id, true).await.unwrap();
    assert!(!e.codex.auth_file().exists());
    assert!(e.vault.get(&a.id).unwrap().is_none());
    assert!(e.rota.list().unwrap().is_empty());
}

#[tokio::test]
async fn sign_out_refuses_another_codex_login_in_the_same_workspace() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.write_live(&login("A", "other")).await;
    assert!(matches!(e.rota.remove(&a.id, true).await, Err(Error::LoginChanged)));
    assert_eq!(e.live_refresh(), "ref-other");
    assert!(e.vault.get(&a.id).unwrap().is_some());
    e.rota.remove(&a.id, false).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-other");
}

#[tokio::test]
async fn sign_out_preserves_unrelated_codex_fields_and_saved_login() {
    let e = env();
    let a = e.rota.add_codex_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    let before = e.auth();
    assert!(e.rota.remove(&a.id, true).await.is_err());
    assert_eq!(e.auth(), before);
    assert!(e.vault.get(&a.id).unwrap().is_some());
    assert!(e.rota.store().load().unwrap().get(&a.id).is_ok());
}
