use std::collections::HashMap;
use std::fs;
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::api::{Api, Profile, ProfileAccount, TokenResponse};
use crate::codex::live::CodexPaths;
use crate::codex::tests::FakeCodexApi;
use crate::grok::live::GrokPaths;
use crate::grok::tests::FakeGrokApi;
use crate::live::{self, ClaudePaths};
use crate::login;
use crate::signin::SignIn;
use crate::store::Store;
use crate::vault::MemoryVault;
use crate::{Error, Rota, SyncOutcome};

const FAR: i64 = 4_000_000_000_000; // year 2096

#[derive(Default)]
pub(crate) struct FakeApi {
    /// access token -> (account uuid, email)
    owners: Mutex<HashMap<String, (String, String)>>,
    refreshes: Mutex<Vec<String>>,
}

impl FakeApi {
    fn own(&self, token: &str, uuid: &str) {
        self.owners.lock().unwrap().insert(token.into(), (uuid.into(), format!("{uuid}@x.com")));
    }
}

impl Api for FakeApi {
    async fn refresh(&self, refresh_token: &str, _scopes: &[String]) -> crate::Result<TokenResponse> {
        self.refreshes.lock().unwrap().push(refresh_token.into());
        if refresh_token == "ref-rejected" {
            return Err(Error::Unauthorized);
        }
        Ok(TokenResponse {
            access_token: format!("{refresh_token}-acc2"),
            refresh_token: Some(format!("{refresh_token}-2")),
            expires_in: 28_800,
            refresh_token_expires_in: Some(1_000),
            scope: None,
        })
    }
    async fn profile(&self, access_token: &str) -> crate::Result<Profile> {
        let owners = self.owners.lock().unwrap();
        let (uuid, email) = owners.get(access_token).cloned().ok_or(Error::Unauthorized)?;
        Ok(Profile { account: ProfileAccount { uuid, email }, organization: None })
    }
    async fn usage(&self, _access_token: &str) -> crate::Result<Value> {
        Ok(json!({"limits":[{"kind":"session","group":"session","percent":42}]}))
    }
}

fn login_json(tag: &str, expires: i64) -> Value {
    json!({"accessToken": format!("acc-{tag}"), "refreshToken": format!("ref-{tag}"), "expiresAt": expires,
           "refreshTokenExpiresAt": FAR, "scopes": ["user:inference"], "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"})
}

fn acct_json(uuid: &str) -> Value {
    json!({"accountUuid": uuid, "emailAddress": format!("{uuid}@x.com"), "organizationName": "Org"})
}

fn sign_in(tag: &str, uuid: &str) -> SignIn {
    SignIn { login: login_json(tag, FAR), oauth_account: acct_json(uuid) }
}

struct Env {
    _dir: tempfile::TempDir,
    paths: ClaudePaths,
    rota: Rota<FakeApi, FakeGrokApi, FakeCodexApi>,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let paths = ClaudePaths::files_in(&dir.path().join("claude"));
    fs::create_dir_all(dir.path().join("claude")).unwrap();
    fs::write(paths.credentials_file().unwrap(), r#"{"mcpOAuth":{"slack":{"accessToken":"keep-me"}}}"#).unwrap();
    fs::write(&paths.global_config, r#"{"projects":{"p":1},"cachedUsageUtilization":{"x":1}}"#).unwrap();
    let store = Store::new(dir.path().join("rota").join("accounts.json"));
    let api = FakeApi::default();
    api.own("acc-a", "A");
    api.own("acc-b", "B");
    let grok_paths = GrokPaths::for_home(dir.path().join("grok"));
    let codex_paths = CodexPaths::for_home(dir.path().join("codex"));
    let rota = Rota::new(
        paths.clone(),
        grok_paths,
        codex_paths,
        store,
        Box::new(MemoryVault::default()),
        api,
        FakeGrokApi::default(),
        FakeCodexApi::default(),
    );
    Env { _dir: dir, paths, rota }
}

fn read(p: &std::path::Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}

#[tokio::test]
async fn adding_never_touches_the_live_login() {
    let e = env();
    let before = fs::read(e.paths.credentials_file().unwrap()).unwrap();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    assert_eq!(a.plan.as_deref(), Some("Max 20x"));
    assert_eq!(fs::read(e.paths.credentials_file().unwrap()).unwrap(), before);
}

#[tokio::test]
async fn importing_the_live_login_makes_it_switchable() {
    let e = env();
    live::write_login(&e.paths, &login_json("b", FAR)).unwrap();
    live::write_oauth_account(&e.paths, &acct_json("B")).unwrap();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let before = fs::read(e.paths.credentials_file().unwrap()).unwrap();

    let b = e.rota.import_live("", "rose").await.unwrap();

    assert_eq!(b.name, "B");
    assert_eq!(fs::read(e.paths.credentials_file().unwrap()).unwrap(), before);
    assert!(e.rota.list().unwrap().iter().any(|v| v.account.id == b.id && v.is_live));
    assert!(matches!(e.rota.sync_live().await.unwrap(), SyncOutcome::Unchanged));
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    assert_eq!(live::read_login(&e.paths).unwrap().unwrap()["accessToken"], "acc-b");
}

#[tokio::test]
async fn duplicate_account_is_rejected() {
    let e = env();
    e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let err = e.rota.add_from_sign_in("Again", "rose", sign_in("a2", "A")).await.unwrap_err();
    assert!(matches!(err, Error::DuplicateAccount(n) if n == "Work"));
}

#[tokio::test]
async fn switch_swaps_only_the_claude_login() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();

    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    let creds = read(e.paths.credentials_file().unwrap());
    assert_eq!(creds["claudeAiOauth"]["refreshToken"], "ref-b");
    assert_eq!(creds["mcpOAuth"]["slack"]["accessToken"], "keep-me");
    let cfg = read(&e.paths.global_config);
    assert_eq!(cfg["oauthAccount"]["accountUuid"], "B");
    assert_eq!(cfg["projects"]["p"], 1);
    assert!(cfg.get("cachedUsageUtilization").is_none());
    let views = e.rota.list().unwrap();
    assert!(views.iter().find(|v| v.account.id == b.id).unwrap().is_live);
    assert!(!views.iter().find(|v| v.account.id == a.id).unwrap().is_live);
}

#[tokio::test]
async fn switch_saves_the_outgoing_accounts_renewed_login() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();

    // Claude Code renews A's login while it's live.
    e.rota_api_owns("acc-a9", "A");
    live::write_login(&e.paths, &login_json("a9", FAR)).unwrap();

    e.rota.switch(&b.id).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-a9");
}

#[tokio::test]
async fn switch_leaves_a_removed_account_behind() {
    // The second round has an expired key, so only the identity block says whose it is.
    for expires in [FAR, 0] {
        let e = env();
        let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
        let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
        e.rota.switch(&a.id).await.unwrap();
        live::write_login(&e.paths, &login_json("a", expires)).unwrap();
        e.rota.remove(&a.id, false).await.unwrap();

        e.rota.switch(&b.id).await.unwrap();
        assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-b");
    }
}

#[tokio::test]
async fn a_login_without_keys_never_blocks_a_switch_or_replaces_a_saved_one() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let blank = json!({"accessToken": "", "refreshToken": "", "expiresAt": 0});

    live::write_login(&e.paths, &blank).unwrap();
    live::write_oauth_account(&e.paths, &acct_json("Z")).unwrap();
    assert!(matches!(e.rota.import_live("", "rose").await.unwrap_err(), Error::Unauthorized));
    e.rota.switch(&a.id).await.unwrap();

    live::write_login(&e.paths, &blank).unwrap();
    assert_eq!(e.rota.sync_live().await.unwrap(), SyncOutcome::Unchanged);
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-a");
}

#[tokio::test]
async fn switch_refuses_to_overwrite_an_unknown_login() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    e.rota_api_owns("acc-z", "Z");
    live::write_login(&e.paths, &login_json("z", FAR)).unwrap();

    let err = e.rota.switch(&a.id).await.unwrap_err();
    assert!(matches!(err, Error::UnknownLiveLogin { .. }));
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-z");
}

#[tokio::test]
async fn watcher_undoes_an_old_session_switching_back() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    // An old session still on A renews its login and writes it into the live file
    // (identity block still says B).
    e.rota_api_owns("acc-a7", "A");
    live::write_login(&e.paths, &login_json("a7", FAR)).unwrap();

    let out = e.rota.sync_live().await.unwrap();
    assert_eq!(out, SyncOutcome::Restored { from_id: a.id.clone(), to_id: b.id.clone() });
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-b");

    // A's newest keys weren't lost.
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-a7");
}

#[tokio::test]
async fn watcher_saves_a_normal_renewal() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(e.rota.sync_live().await.unwrap(), SyncOutcome::Unchanged);

    e.rota_api_owns("acc-a5", "A");
    live::write_login(&e.paths, &login_json("a5", FAR)).unwrap();
    assert_eq!(e.rota.sync_live().await.unwrap(), SyncOutcome::Saved { account_id: a.id.clone() });
    assert_eq!(e.rota.sync_live().await.unwrap(), SyncOutcome::Unchanged);
}

#[tokio::test]
async fn switch_renews_an_expired_target_before_making_it_live() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", SignIn { login: login_json("a", 0), oauth_account: acct_json("A") }).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    let switched = e.rota.switch(&a.id).await.unwrap();
    assert!(switched.login_expires_at.unwrap() > crate::login::now_ms());
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-a-2");
    e.rota.switch(&b.id).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(*e.rota_api().refreshes.lock().unwrap(), vec!["ref-a"]);
}

#[tokio::test]
async fn rejected_renewal_leaves_the_current_login_intact() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", SignIn { login: login_json("rejected", 0), oauth_account: acct_json("A") }).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();
    let before = read(e.paths.credentials_file().unwrap());
    let identity = read(&e.paths.global_config);

    assert!(matches!(e.rota.switch(&a.id).await, Err(Error::Unauthorized)));
    assert_eq!(read(e.paths.credentials_file().unwrap()), before);
    assert_eq!(read(&e.paths.global_config), identity);
}

#[tokio::test]
async fn usage_renews_idle_accounts_but_never_the_live_one() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", SignIn { login: login_json("a", 0), oauth_account: acct_json("A") }).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
    e.rota.switch(&b.id).await.unwrap();

    let u = e.rota.usage(&a.id).await.unwrap();
    assert_eq!(u.limits[0].percent, 42.0);
    assert_eq!(*e.rota_api().refreshes.lock().unwrap(), vec!["ref-a".to_string()]);

    // The renewed login was saved: switching to A puts the new key live.
    e.rota_api_owns("ref-a-acc2", "A");
    e.rota.switch(&a.id).await.unwrap();
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-a-2");

    // Live account with an expired short key: no renewal by us.
    live::write_login(&e.paths, &json!({"accessToken":"ref-a-acc2","refreshToken":"ref-a-2","expiresAt":0,"refreshTokenExpiresAt":FAR})).unwrap();
    assert!(e.rota.usage(&a.id).await.is_err());
    assert_eq!(e.rota_api().refreshes.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn relink_rejects_a_different_account() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let err = e.rota.relink_from_sign_in(&a.id, sign_in("b", "B")).await.unwrap_err();
    assert!(matches!(err, Error::WrongAccount { .. }));
}

#[tokio::test]
async fn relink_of_live_account_updates_live_login() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.relink_from_sign_in(&a.id, sign_in("a3", "A")).await.unwrap();
    assert_eq!(read(e.paths.credentials_file().unwrap())["claudeAiOauth"]["refreshToken"], "ref-a3");
    assert!(login::same_login(
        &read(e.paths.credentials_file().unwrap())["claudeAiOauth"],
        &login_json("a3", FAR)
    ));
}

impl Env {
    fn rota_api(&self) -> &FakeApi {
        self.rota.api_for_tests()
    }
    fn rota_api_owns(&self, token: &str, uuid: &str) {
        self.rota_api().own(token, uuid);
    }
}

#[tokio::test]
async fn antigravity_wrong_google_account_keeps_the_real_identity_and_cached_usage_separate() {
    let e = env();
    let first = e.rota.save_agy(None, "Work", "teal", "work@example.com".into()).await.unwrap();
    let second = e.rota.save_agy(None, "Home", "sky", "home@example.com".into()).await.unwrap();
    let result = e.rota.save_agy(Some(&first.id), "", "", second.email.clone()).await;
    assert!(matches!(result, Err(Error::Antigravity(_))));
    let data = e.rota.store().load().unwrap();
    assert_eq!(data.active_id(crate::store::Tool::Antigravity), Some(second.id.as_str()));
    assert_eq!(data.get(&first.id).unwrap(), &first);
    assert_eq!(data.get(&second.id).unwrap(), &second);
}

#[test]
fn antigravity_rejects_ambiguous_accounts_and_mismatched_quota() {
    use crate::antigravity::{parse_usage, saved_id};

    let email = "a@example.com";
    let list = json!({"accounts": [{"id":"acct_ab","email":email},{"id":"acct_cd","email":email}]});
    assert!(saved_id(&list, email).is_err());
    assert!(saved_id(&list, "a@exam").is_err());
    let quota = json!({"account":{"id":"acct_ab"}, "email":email, "groups":[
        {"name":"Gemini","buckets":[{"window":"5h","remaining_fraction":0.25}]}
    ]});
    assert!(parse_usage(&quota, "acct_cd", email).is_err());
    assert!(parse_usage(&quota, "acct_ab", "other@example.com").is_err());
    let usage = parse_usage(&quota, "acct_ab", email).unwrap();
    assert_eq!(usage.limits[0].percent, 75.0);
    assert_eq!(usage.limits[0].resets_at, None);
}

#[cfg(target_os = "macos")]
#[test]
fn missing_keychain_helper_fails_closed_for_every_operation() {
    use crate::mac_vault::MacVault;
    use crate::vault::Vault;

    let dir = tempfile::tempdir().unwrap();
    let vault = MacVault {
        helper: dir.path().join("missing"),
        certificate: "0000000000000000000000000000000000000000",
    };
    let id = uuid::Uuid::new_v4().to_string();
    assert!(matches!(vault.get(&id), Err(Error::Vault(_))));
    let error = vault.set(&id, "private fixture").unwrap_err();
    assert!(!error.to_string().contains("private fixture"));
    assert!(matches!(vault.delete(&id), Err(Error::Vault(_))));
}

#[cfg(target_os = "macos")]
#[test]
fn incomplete_keychain_login_preserves_manifest_and_remaining_pieces() {
    use crate::vault::{KeyringVault, Vault};

    let service = "RotaTest-incomplete-login";
    let id = uuid::Uuid::new_v4().to_string();
    let vault = KeyringVault::new(service);
    let main = keyring::Entry::new(service, &format!("account:{id}")).unwrap();
    let first = keyring::Entry::new(service, &format!("account:{id}#0")).unwrap();
    first.set_password("first piece").unwrap();
    main.set_password("rota-pieces:2").unwrap();

    assert!(matches!(vault.get(&id), Err(Error::Vault(_))));
    assert_eq!(main.get_password().unwrap(), "rota-pieces:2");
    assert_eq!(first.get_password().unwrap(), "first piece");
    vault.delete(&id).unwrap();
}

#[tokio::test]
async fn remove_and_sign_out_clears_only_claude_account_fields() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    e.rota.remove(&a.id, true).await.unwrap();

    assert_eq!(read(e.paths.credentials_file().unwrap()), json!({"mcpOAuth":{"slack":{"accessToken":"keep-me"}}}));
    assert_eq!(read(&e.paths.global_config), json!({"projects":{"p":1}}));
    assert!(e.rota.list().unwrap().is_empty());
    assert!(e.rota.vault.get(&a.id).unwrap().is_none());
}

#[tokio::test]
async fn sign_out_refuses_inactive_or_externally_changed_claude_logins() {
    let e = env();
    let a = e.rota.add_from_sign_in("Work", "teal", sign_in("a", "A")).await.unwrap();
    let b = e.rota.add_from_sign_in("Home", "rose", sign_in("b", "B")).await.unwrap();
    e.rota.switch(&a.id).await.unwrap();
    assert!(matches!(e.rota.remove(&b.id, true).await, Err(Error::LoginChanged)));
    live::write_login(&e.paths, &login_json("b", FAR)).unwrap();
    assert!(matches!(e.rota.remove(&a.id, true).await, Err(Error::LoginChanged)));
    assert_eq!(live::read_login(&e.paths).unwrap(), Some(login_json("b", FAR)));
    assert_eq!(e.rota.list().unwrap().len(), 2);
    assert!(e.rota.vault.get(&a.id).unwrap().is_some());
    e.rota.remove(&a.id, false).await.unwrap();
    assert_eq!(live::read_login(&e.paths).unwrap(), Some(login_json("b", FAR)));
}

#[cfg(unix)]
#[tokio::test]
async fn antigravity_removal_checks_identity_and_verifies_logout() {
    use std::os::unix::fs::PermissionsExt;

    // Isolate PATH in a child test process so no other tests can pick up the fake CLI.
    let Ok(dir) = std::env::var("ROTA_AGY_TEST_DIR") else {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("agy");
        fs::write(&script, r#"#!/bin/sh
case "$*" in
  "login --status")
    if [ -f "$ROTA_AGY_TEST_DIR/out" ]; then echo "not signed in"; exit 1; fi
    read email < "$ROTA_AGY_TEST_DIR/email"
    echo "Signed in as $email";;
  logout)
    touch "$ROTA_AGY_TEST_DIR/called"
    if [ -f "$ROTA_AGY_TEST_DIR/allow" ]; then touch "$ROTA_AGY_TEST_DIR/out"; fi;;
  *) exit 2;;
esac
"#).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::antigravity_removal_checks_identity_and_verifies_logout"])
            .env("ROTA_AGY_TEST_DIR", dir.path())
            .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
            .status().unwrap();
        assert!(status.success());
        return;
    };
    let dir = std::path::Path::new(&dir);
    assert_eq!(crate::antigravity::find_agy(), Some(dir.join("agy")));
    let e = env();
    let a = e.rota.save_agy(None, "Work", "teal", "work@example.com".into()).await.unwrap();
    fs::write(dir.join("email"), "other@example.com\n").unwrap();
    assert!(matches!(e.rota.remove(&a.id, true).await, Err(Error::LoginChanged)));
    assert!(!dir.join("called").exists());
    fs::write(dir.join("email"), "work@example.com\n").unwrap();
    assert!(matches!(e.rota.remove(&a.id, true).await, Err(Error::SignOutFailed)));
    assert!(dir.join("called").exists());
    assert!(e.rota.store().load().unwrap().get(&a.id).is_ok());
    fs::write(dir.join("allow"), "").unwrap();
    e.rota.remove(&a.id, true).await.unwrap();
    assert!(e.rota.list().unwrap().is_empty());
}
