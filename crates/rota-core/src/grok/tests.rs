use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::api::{GrokApi, GrokToken, RefreshRequest};
use super::live::{self, GrokPaths, Session};
use super::signin::GrokSignIn;
use crate::codex::live::CodexPaths;
use crate::codex::tests::FakeCodexApi;
use crate::store::{Store, Tool};
use crate::tests::FakeApi;
use crate::vault::{MemoryVault, Vault};
use crate::{Error, Rota, SyncOutcome};

const FAR: &str = "2096-01-01T00:00:00.000000Z";
const PAST: &str = "2000-01-01T00:00:00.000000Z";
const SCOPE: &str = "https://auth.x.ai::client-1";

#[derive(Default)]
pub(crate) struct FakeGrokApi {
    refreshes: Mutex<Vec<RefreshRequest>>,
    usage_calls: Mutex<Vec<(String, String)>>,
    vault_at_usage: Mutex<Vec<Option<String>>>,
    watch: Mutex<Option<(Arc<MemoryVault>, String)>>,
    reject_refresh: Mutex<bool>,
}

impl GrokApi for FakeGrokApi {
    async fn refresh(&self, req: &RefreshRequest) -> crate::Result<GrokToken> {
        self.refreshes.lock().unwrap().push(req.clone());
        if *self.reject_refresh.lock().unwrap() {
            return Err(Error::Unauthorized);
        }
        Ok(GrokToken {
            access_token: format!("{}-acc2", req.refresh_token),
            refresh_token: Some(format!("{}-2", req.refresh_token)),
            expires_in: Some(3600),
        })
    }

    async fn usage(&self, access_token: &str, user_id: &str) -> crate::Result<Value> {
        self.usage_calls.lock().unwrap().push((access_token.into(), user_id.into()));
        if let Some((vault, id)) = self.watch.lock().unwrap().as_ref() {
            self.vault_at_usage.lock().unwrap().push(vault.get(id).unwrap());
        }
        Ok(json!({"config": {"creditUsagePercent": 40, "currentPeriod": {"periodType": "USAGE_PERIOD_TYPE_WEEKLY", "end": FAR}}, "subscriptionTier": "SuperGrok"}))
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

fn entry(user: &str, tag: &str, expires: &str) -> Value {
    json!({
        "key": format!("acc-{tag}"), "auth_mode": "oidc", "create_time": "2026-12-05T19:55:12.345678Z",
        "user_id": user, "email": format!("{user}@x.com"), "team_name": "Northwind",
        "principal_type": "user", "principal_id": format!("p-{user}"),
        "refresh_token": format!("ref-{tag}"), "expires_at": expires,
        "oidc_issuer": "https://auth.x.ai", "oidc_client_id": "client-1", "custom_field": "keep",
    })
}

fn session(user: &str, tag: &str, expires: &str) -> Session {
    let mut m = Map::new();
    m.insert(SCOPE.into(), entry(user, tag, expires));
    m
}

fn sign_in(user: &str, tag: &str) -> GrokSignIn {
    GrokSignIn { session: session(user, tag, FAR) }
}

struct Env {
    _dir: tempfile::TempDir,
    grok: GrokPaths,
    vault: Arc<MemoryVault>,
    rota: Rota<FakeApi, FakeGrokApi, FakeCodexApi>,
}

impl Env {
    fn api(&self) -> &FakeGrokApi {
        self.rota.grok_api_for_tests()
    }

    fn auth(&self) -> Value {
        serde_json::from_slice(&fs::read(self.grok.auth_file()).unwrap()).unwrap()
    }

    fn live_refresh(&self) -> String {
        self.auth()[SCOPE]["refresh_token"].as_str().unwrap().to_string()
    }

    async fn write_live(&self, s: &Session) {
        let lock = live::acquire(&self.grok).await.unwrap();
        live::write_session(&lock, &self.grok, s).unwrap();
    }
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let claude = crate::live::ClaudePaths::files_in(&dir.path().join("claude"));
    fs::create_dir_all(dir.path().join("claude")).unwrap();
    let mut grok = GrokPaths::for_home(dir.path().join("grok"));
    grok.lock_timeout = Duration::from_millis(400);
    fs::create_dir_all(&grok.home).unwrap();
    fs::write(grok.auth_file(), r#"{"xai::api_key":{"key":"xai-plain-key"}}"#).unwrap();
    let vault = Arc::new(MemoryVault::default());
    let store = Store::new(dir.path().join("rota").join("accounts.json"));
    let codex = CodexPaths::for_home(dir.path().join("codex"));
    let rota = Rota::new(
        claude,
        grok.clone(),
        codex,
        store,
        Box::new(SharedVault(vault.clone())),
        FakeApi::default(),
        FakeGrokApi::default(),
        FakeCodexApi::default(),
    );
    Env { _dir: dir, grok, vault, rota }
}

#[tokio::test]
async fn live_write_keeps_the_api_key_and_entry_fields() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();

    e.rota.switch(&a.id).await.unwrap();

    let auth = e.auth();
    assert_eq!(auth["xai::api_key"], json!({"key": "xai-plain-key"}));
    assert_eq!(auth[SCOPE]["custom_field"], "keep");
    assert_eq!(auth[SCOPE]["refresh_token"], "ref-a");
    assert!(e.grok.auth_file().is_file());
    assert!(e.grok.lock_file().is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: std::path::PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(e.grok.auth_file()), 0o600);
        assert_eq!(mode(e.grok.lock_file()), 0o600);
    }

    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    let auth = e.auth();
    assert_eq!(auth["xai::api_key"], json!({"key": "xai-plain-key"}));
    assert_eq!(auth.as_object().unwrap().len(), 2);
    assert!(e.grok.lock_file().is_file());
}

#[tokio::test]
async fn a_write_waits_for_a_held_lock() {
    let e = env();
    fs::write(e.grok.lock_file(), "").unwrap();
    let holder = fs::OpenOptions::new().read(true).write(true).open(e.grok.lock_file()).unwrap();
    holder.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(250));
        drop(holder);
    });
    let started = Instant::now();
    let lock = live::acquire(&e.grok).await.unwrap();
    assert!(started.elapsed() >= Duration::from_millis(200));
    drop(lock);
    release.join().unwrap();
}

#[tokio::test]
async fn a_switch_fails_cleanly_when_the_lock_stays_held() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let before = fs::read(e.grok.auth_file()).unwrap();
    fs::write(e.grok.lock_file(), "").unwrap();
    let holder = fs::OpenOptions::new().read(true).write(true).open(e.grok.lock_file()).unwrap();
    holder.lock().unwrap();

    let err = e.rota.switch(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::GrokBusy), "{err:?}");
    assert_eq!(fs::read(e.grok.auth_file()).unwrap(), before);
    assert!(e.rota.store().load().unwrap().active_id(Tool::Grok).is_none());
    assert!(e.grok.lock_file().is_file());
}

#[tokio::test]
async fn switch_saves_the_outgoing_accounts_renewed_login() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();

    e.write_live(&session("A", "a9", FAR)).await;
    e.rota.switch(&b.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-b");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a9"));

    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-a9");
    let views = e.rota.list().unwrap();
    assert!(views.iter().find(|v| v.account.id == a.id).unwrap().is_live);
    assert!(!views.iter().find(|v| v.account.id == b.id).unwrap().is_live);
    assert_eq!(e.rota.store().load().unwrap().active_id(Tool::Grok), Some(a.id.as_str()));
}

#[tokio::test]
async fn switch_leaves_a_removed_account_behind() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.remove(&a.id, false).await.unwrap();

    e.rota.switch(&b.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-b");
}

#[tokio::test]
async fn switch_refuses_to_overwrite_an_unknown_login() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.write_live(&session("Z", "z", FAR)).await;
    let before = fs::read(e.grok.auth_file()).unwrap();

    let err = e.rota.switch(&a.id).await.unwrap_err();

    assert!(matches!(err, Error::UnknownLiveLogin { tool: Tool::Grok, .. }), "{err:?}");
    assert!(err.to_string().contains("Grok Build login (Z@x.com)"));
    assert_eq!(fs::read(e.grok.auth_file()).unwrap(), before);
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_write_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    drop(live::acquire(&e.grok).await.unwrap());
    let before = fs::read(e.grok.auth_file()).unwrap();
    fs::set_permissions(&e.grok.home, fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::File::create(e.grok.home.join("probe")).is_ok();

    let result = e.rota.switch(&a.id).await;

    fs::set_permissions(&e.grok.home, fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        return;
    }
    assert!(matches!(result, Err(Error::SwitchVerifyFailed(_))), "{result:?}");
    assert_eq!(fs::read(e.grok.auth_file()).unwrap(), before);
    assert!(e.rota.store().load().unwrap().active_id(Tool::Grok).is_none());
}

#[tokio::test]
async fn restore_puts_back_the_exact_file() {
    let e = env();
    let snap = live::snapshot(&e.grok).unwrap();
    e.write_live(&session("A", "a", FAR)).await;
    let lock = live::acquire(&e.grok).await.unwrap();
    live::restore(&lock, &e.grok, snap.as_deref()).unwrap();
    assert_eq!(fs::read(e.grok.auth_file()).unwrap(), snap.unwrap());
}

#[tokio::test]
async fn importing_the_live_login_makes_it_active() {
    let e = env();
    e.write_live(&session("B", "b", FAR)).await;
    let before = fs::read(e.grok.auth_file()).unwrap();
    let b = e.rota.import_grok_live("", "rose").await.unwrap();
    assert_eq!(b.name, "B");
    assert_eq!(b.org_name.as_deref(), Some("Northwind"));
    assert_eq!(b.oauth_account["user_id"], "B");
    assert!(b.oauth_account.get("refresh_token").is_none());
    assert_eq!(fs::read(e.grok.auth_file()).unwrap(), before);
    assert!(e.rota.list().unwrap().iter().any(|v| v.account.id == b.id && v.is_live));
    assert_eq!(e.rota.sync_grok().await.unwrap(), SyncOutcome::Unchanged);
    let dup = e.rota.add_grok_from_sign_in("Again", "teal", sign_in("B", "b2")).await.unwrap_err();
    assert!(matches!(dup, Error::DuplicateAccount(_)));
}

#[tokio::test]
async fn sync_undoes_an_old_session_switching_back() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    e.write_live(&session("A", "a7", FAR)).await;
    let out = e.rota.sync_grok().await.unwrap();

    assert_eq!(out, SyncOutcome::Restored { from_id: a.id.clone(), to_id: b.id.clone() });
    assert_eq!(e.live_refresh(), "ref-b");
    assert_eq!(e.auth()["xai::api_key"], json!({"key": "xai-plain-key"}));
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-a7");
}

#[tokio::test]
async fn sync_saves_a_normal_renewal_and_reports_unknown_users() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.rota.sync_grok().await.unwrap(), SyncOutcome::Unchanged);

    e.write_live(&session("A", "a5", FAR)).await;
    assert_eq!(e.rota.sync_grok().await.unwrap(), SyncOutcome::Saved { account_id: a.id.clone() });
    assert_eq!(e.rota.sync_grok().await.unwrap(), SyncOutcome::Unchanged);
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a5"));

    e.write_live(&session("Z", "z", FAR)).await;
    assert_eq!(e.rota.sync_grok().await.unwrap(), SyncOutcome::UnknownLogin { email: "Z@x.com".into(), tool: Tool::Grok });
}

#[tokio::test]
async fn an_idle_account_is_renewed_and_saved_before_use() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", GrokSignIn { session: session("A", "a", PAST) }).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    *e.api().watch.lock().unwrap() = Some((e.vault.clone(), a.id.clone()));

    let usage = e.rota.usage(&a.id).await.unwrap();

    assert_eq!(usage.limits[0].kind, "grok_weekly");
    let req = e.api().refreshes.lock().unwrap()[0].clone();
    assert_eq!(
        req,
        RefreshRequest {
            issuer: "https://auth.x.ai".into(),
            client_id: "client-1".into(),
            refresh_token: "ref-a".into(),
            principal_type: Some("user".into()),
            principal_id: Some("p-A".into()),
        }
    );
    assert_eq!(*e.api().usage_calls.lock().unwrap(), vec![("ref-a-acc2".to_string(), "A".to_string())]);
    assert!(e.api().vault_at_usage.lock().unwrap()[0].as_ref().unwrap().contains("ref-a-2"));

    let saved: Value = serde_json::from_str(&e.vault.get(&a.id).unwrap().unwrap()).unwrap();
    let entry = &saved[SCOPE];
    assert_eq!(entry["key"], "ref-a-acc2");
    assert_eq!(entry["refresh_token"], "ref-a-2");
    assert_eq!(entry["custom_field"], "keep");
    assert_eq!(entry["user_id"], "A");
    let expires = live::expires_at_ms(entry).unwrap();
    let now = crate::login::now_ms();
    assert!((expires - (now + 3_600_000)).abs() < 5_000);
    let created = live::expires_at_ms(&json!({"expires_at": entry["create_time"]})).unwrap();
    assert!((created - now).abs() < 5_000);

    let account = e.rota.store().load().unwrap().get(&a.id).unwrap().clone();
    assert_eq!(account.plan.as_deref(), Some("SuperGrok"));
    assert_eq!(account.login_expires_at, Some(expires));
    assert_eq!(account.last_usage.unwrap().limits[0].percent, 40.0);
}

#[tokio::test]
async fn a_rejected_renewal_marks_the_account_signed_out() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", GrokSignIn { session: session("A", "a", PAST) }).await.unwrap();
    *e.api().reject_refresh.lock().unwrap() = true;

    let err = e.rota.usage(&a.id).await.unwrap_err();
    assert!(matches!(err, Error::Unauthorized));
    let at = e.rota.store().load().unwrap().get(&a.id).unwrap().refresh_expires_at.unwrap();
    assert!((at - crate::login::now_ms()).abs() < 5_000);

    assert!(matches!(e.rota.usage(&a.id).await, Err(Error::Unauthorized)));
    assert_eq!(e.api().refreshes.lock().unwrap().len(), 1);

    e.rota.relink_grok_from_sign_in(&a.id, sign_in("A", "a2")).await.unwrap();
    assert_eq!(e.rota.store().load().unwrap().get(&a.id).unwrap().refresh_expires_at, None);
}

#[tokio::test]
async fn the_live_account_is_never_renewed() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.write_live(&session("A", "a", PAST)).await;

    assert!(e.rota.usage(&a.id).await.is_err());
    assert!(e.api().refreshes.lock().unwrap().is_empty());

    e.write_live(&session("A", "a", FAR)).await;
    e.rota.usage(&a.id).await.unwrap();
    assert_eq!(e.api().usage_calls.lock().unwrap()[0], ("acc-a".to_string(), "A".to_string()));
    assert!(e.api().refreshes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn relink_rejects_a_different_account_and_updates_the_live_login() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let err = e.rota.relink_grok_from_sign_in(&a.id, sign_in("B", "b")).await.unwrap_err();
    assert!(matches!(err, Error::WrongAccount { .. }));

    e.rota.switch(&a.id).await.unwrap();
    e.rota.relink_grok_from_sign_in(&a.id, sign_in("A", "a3")).await.unwrap();
    assert_eq!(e.live_refresh(), "ref-a3");
    assert_eq!(e.auth()["xai::api_key"], json!({"key": "xai-plain-key"}));
}

#[tokio::test]
async fn removing_a_grok_account_clears_its_active_marker_and_switches() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.remove(&a.id, false).await.unwrap();
    let data = e.rota.store().load().unwrap();
    assert!(data.active_id(Tool::Grok).is_none() && data.switches.is_empty());
    assert!(e.vault.get(&a.id).unwrap().is_none());
}

#[test]
fn old_accounts_files_load_as_claude() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.json");
    fs::write(
        &path,
        r#"{"version":1,"accounts":[{"id":"x","name":"Work","color":"teal","accountUuid":"u","email":"a@b.c","oauthAccount":{"accountUuid":"u"},"addedAt":1}],"activeId":"x","switches":[]}"#,
    )
    .unwrap();
    let data = Store::new(&path).load().unwrap();
    assert_eq!(data.accounts[0].tool, Tool::Claude);
    assert_eq!(data.active_id(Tool::Claude), Some("x"));
    assert!(data.active_id(Tool::Grok).is_none());
    let json = serde_json::to_value(&data.accounts[0]).unwrap();
    assert_eq!(json["tool"], "claude");
}

#[tokio::test]
async fn claude_paths_ignore_grok_accounts() {
    use crate::live as claude_live;
    use crate::signin::SignIn;

    let e = env();
    let claude_paths = e.rota.paths().clone();
    claude_live::write_login(&claude_paths, &json!({"accessToken":"acc-u","refreshToken":"ref-u","expiresAt":4_000_000_000_000_i64,"refreshTokenExpiresAt":4_000_000_000_000_i64})).unwrap();
    claude_live::write_oauth_account(&claude_paths, &json!({"accountUuid":"U","emailAddress":"U@x.com"})).unwrap();
    // A Grok account whose user id equals the live Claude account's uuid.
    let g = e.rota.add_grok_from_sign_in("Grok", "teal", sign_in("U", "g")).await.unwrap();

    assert!(matches!(e.rota.sync_live().await.unwrap(), SyncOutcome::UnknownLogin { tool: Tool::Claude, .. }));
    let views = e.rota.list().unwrap();
    assert!(!views.iter().find(|v| v.account.id == g.id).unwrap().is_live);

    let c = e
        .rota
        .add_from_sign_in(
            "Claude",
            "rose",
            SignIn {
                login: json!({"accessToken":"acc-u","refreshToken":"ref-u","expiresAt":4_000_000_000_000_i64}),
                oauth_account: json!({"accountUuid":"U","emailAddress":"U@x.com"}),
            },
        )
        .await
        .unwrap();
    assert_eq!(c.tool, Tool::Claude);
    let views = e.rota.list().unwrap();
    assert!(views.iter().find(|v| v.account.id == c.id).unwrap().is_live);
    assert!(!views.iter().find(|v| v.account.id == g.id).unwrap().is_live);
    assert!(matches!(e.rota.sync_live().await.unwrap(), SyncOutcome::Saved { .. } | SyncOutcome::Unchanged));
    assert_eq!(e.rota.store().load().unwrap().active_id(Tool::Claude), Some(c.id.as_str()));
    assert!(e.rota.store().load().unwrap().active_id(Tool::Grok).is_none());
}

#[tokio::test]
async fn each_tools_switches_stay_separate() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    let data = e.rota.store().load().unwrap();
    assert_eq!(data.switches_for(Tool::Grok).len(), 2);
    assert!(data.switches_for(Tool::Claude).is_empty());
}

fn hold_lock(e: &Env) -> fs::File {
    let holder = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(e.grok.lock_file()).unwrap();
    holder.lock().unwrap();
    holder
}

#[tokio::test]
async fn a_busy_lock_during_a_put_back_changes_nothing_and_the_next_sync_retries() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    e.write_live(&session("A", "a7", FAR)).await;

    let holder = hold_lock(&e);
    assert!(matches!(e.rota.sync_grok().await.unwrap_err(), Error::GrokBusy));
    assert!(!e.vault.get(&a.id).unwrap().unwrap().contains("ref-a7"));
    assert_eq!(e.rota.store().load().unwrap().active_id(Tool::Grok), Some(b.id.as_str()));
    drop(holder);

    let out = e.rota.sync_grok().await.unwrap();
    assert_eq!(out, SyncOutcome::Restored { from_id: a.id.clone(), to_id: b.id.clone() });
    assert_eq!(e.live_refresh(), "ref-b");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a7"));
}

#[tokio::test]
async fn relinking_the_live_account_keeps_the_old_login_when_grok_is_busy() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();

    let holder = hold_lock(&e);
    assert!(matches!(e.rota.relink_grok_from_sign_in(&a.id, sign_in("A", "a3")).await.unwrap_err(), Error::GrokBusy));
    drop(holder);

    assert_eq!(e.live_refresh(), "ref-a");
    assert!(e.vault.get(&a.id).unwrap().unwrap().contains("ref-a\""));
    assert_eq!(e.rota.sync_grok().await.unwrap(), SyncOutcome::Unchanged);
}

#[tokio::test]
async fn entries_without_a_token_are_left_alone() {
    let e = env();
    fs::write(e.grok.auth_file(), r#"{"xai::api_key":{"key":"xai-plain-key"},"some::setting":{"enabled":true}}"#).unwrap();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.auth()["some::setting"], json!({"enabled": true}));
    assert!(!e.vault.get(&a.id).unwrap().unwrap().contains("some::setting"));
}

#[tokio::test]
async fn each_tool_keeps_its_own_switch_history() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    let b = e.rota.add_grok_from_sign_in("Home", "rose", sign_in("B", "b")).await.unwrap();
    let mut data = e.rota.store().load().unwrap();
    data.switches.push(crate::store::Switch { at: 1, id: "claude-account".into() });
    for i in 0..30 {
        data.record_switch(if i % 2 == 0 { &a.id } else { &b.id }, 10 + i);
    }
    assert_eq!(data.switches_for(Tool::Grok).len(), 20);
    assert_eq!(data.switches.iter().filter(|w| w.id == "claude-account").count(), 1);
}

#[test]
fn old_active_fields_move_into_the_map_and_are_not_written_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.json");
    fs::write(&path, r#"{"version":1,"accounts":[],"activeId":"c","grokActiveId":"g","switches":[]}"#).unwrap();
    let store = Store::new(&path);
    let data = store.load().unwrap();
    assert_eq!(data.active_id(Tool::Claude), Some("c"));
    assert_eq!(data.active_id(Tool::Grok), Some("g"));
    store.save(&data).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["active"], json!({"claude": "c", "grok": "g"}));
    assert!(json.get("activeId").is_none() && json.get("grokActiveId").is_none());
}

#[test]
fn switches_for_keeps_each_tools_switches_apart() {
    let mut data = crate::store::StoreData::default();
    for (id, tool) in [("c", Tool::Claude), ("g", Tool::Grok)] {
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
    data.record_switch("c", 1);
    data.record_switch("g", 2);
    data.record_switch("c", 3);
    assert_eq!(data.switches_for(Tool::Claude).iter().map(|w| w.at).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(data.switches_for(Tool::Grok).iter().map(|w| w.at).collect::<Vec<_>>(), [2]);
}

#[tokio::test]
async fn remove_and_sign_out_preserves_the_grok_api_key() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.remove(&a.id, true).await.unwrap();
    assert_eq!(e.auth(), json!({"xai::api_key":{"key":"xai-plain-key"}}));
    assert!(e.vault.get(&a.id).unwrap().is_none());
    assert!(e.rota.list().unwrap().is_empty());
}

#[tokio::test]
async fn sign_out_refuses_mixed_grok_identities() {
    let e = env();
    let a = e.rota.add_grok_from_sign_in("Work", "teal", sign_in("A", "a")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    let mut mixed = session("A", "a", FAR);
    mixed.insert("other".into(), entry("B", "b", FAR));
    e.write_live(&mixed).await;
    let before = e.auth();
    assert!(matches!(e.rota.remove(&a.id, true).await, Err(Error::LoginChanged)));
    assert_eq!(e.auth(), before);
    assert!(e.vault.get(&a.id).unwrap().is_some());
    e.rota.remove(&a.id, false).await.unwrap();
    assert_eq!(e.auth(), before);
}
