//! Rota desktop shell: wires the core to the UI, the tray and its panel, a file watcher on
//! the live login, a background usage check with notifications, and the global shortcut.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rota_core::alerts::Notified;
use rota_core::api::HttpApi;
use rota_core::codex::api::HttpCodexApi;
use rota_core::codex::live::{self as codex_live, CodexPaths};
use rota_core::codex::signin as codex_signin;
use rota_core::grok::api::HttpGrokApi;
use rota_core::grok::live::{self as grok_live, GrokPaths};
use rota_core::grok::signin as grok_signin;
use rota_core::live::{self, ClaudePaths};
use rota_core::sessions::{self, Stale};
use rota_core::signin;
use rota_core::store::{Account, Store, Tool};
use rota_core::settings::{Settings, SettingsStore};
#[cfg(not(all(target_os = "macos", not(debug_assertions))))]
use rota_core::vault::KeyringVault;
use rota_core::{AccountView, Rota, SyncOutcome};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::{Mutex, Notify};

type Core = Arc<Rota<HttpApi, HttpGrokApi, HttpCodexApi>>;

struct AppState {
    core: Core,
    sign_in: Mutex<Option<tokio::task::AbortHandle>>,
    settings: SettingsStore,
    notified: Notified,
    /// Starts a usage check straight away, e.g. after the interval changes.
    usage_wake: Arc<Notify>,
    panel: std::sync::Mutex<Panel>,
    /// Windows showing the system's translucent background.
    glass: std::sync::Mutex<HashSet<String>>,
    /// A newer version found by the last check, waiting to be installed.
    update: std::sync::Mutex<Option<Update>>,
}

#[derive(Serialize, Clone)]
struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

impl From<&Update> for UpdateInfo {
    fn from(u: &Update) -> Self {
        UpdateInfo { version: u.version.clone(), notes: u.body.clone() }
    }
}

/// Where the tray panel hangs from, and its height as the page last asked for.
struct Panel {
    anchor: Option<(PhysicalPosition<f64>, PhysicalSize<f64>)>,
    height: f64,
    /// When it last closed. Clicking the tray icon while the panel is open closes it on
    /// the way, and that same click mustn't open it again.
    hidden_at: Option<Instant>,
}

const TRAY_ID: &str = "rota";
const PANEL: &str = "panel";
const PANEL_WIDTH: f64 = 340.0;
/// Passed when started at login, so Rota opens straight to the tray.
const HIDDEN_ARG: &str = "--hidden";

fn err(e: impl ToString) -> String {
    e.to_string()
}

fn changed(app: &AppHandle) {
    let _ = app.emit("accounts-changed", ());
    refresh_tray(app);
}

// ---------- commands ----------

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<AccountView>, String> {
    state.core.list().map_err(err)
}

#[tauri::command]
async fn switch_account(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Account, String> {
    let result = state.core.switch(&id).await.map_err(err);
    changed(&app);
    let a = result?;
    if a.tool == Tool::Antigravity {
        spawn_usage(app, a.id.clone());
    }
    Ok(a)
}

/// Run a browser sign-in in a task we can cancel.
async fn run_cancellable<T: Send + 'static>(
    state: &AppState,
    work: impl std::future::Future<Output = rota_core::Result<T>> + Send + 'static,
) -> Result<T, String> {
    let task = tokio::spawn(work);
    if let Some(old) = state.sign_in.lock().await.replace(task.abort_handle()) {
        old.abort();
    }
    let out = task.await;
    state.sign_in.lock().await.take();
    match out {
        Ok(r) => r.map_err(err),
        Err(e) if e.is_cancelled() => Err("Sign-in cancelled.".into()),
        Err(e) => Err(err(e)),
    }
}

async fn run_claude_sign_in(state: &AppState, email: Option<String>) -> Result<signin::SignIn, String> {
    let claude = find_claude().await.ok_or_else(|| err(rota_core::Error::ClaudeNotFound))?;
    run_cancellable(state, async move { signin::sign_in(&claude, email.as_deref()).await }).await
}

async fn run_grok_sign_in(state: &AppState) -> Result<grok_signin::GrokSignIn, String> {
    let grok = find_grok().await.ok_or_else(|| err(rota_core::Error::GrokNotFound))?;
    run_cancellable(state, async move { grok_signin::sign_in(&grok).await }).await
}

async fn run_codex_sign_in(state: &AppState) -> Result<codex_signin::CodexSignIn, String> {
    let codex = find_codex().await.ok_or_else(|| err(rota_core::Error::CodexNotFound))?;
    run_cancellable(state, async move { codex_signin::sign_in(&codex).await }).await
}

#[tauri::command]
async fn add_account(
    app: AppHandle,
    state: State<'_, AppState>,
    tool: Tool,
    name: String,
    color: String,
    email: String,
) -> Result<Account, String> {
    let a = match tool {
        Tool::Antigravity => {
            let core = state.core.clone();
            let result = run_cancellable(&state, async move { core.agy_sign_in(None, &name, &color).await }).await;
            changed(&app);
            let account = result?;
            spawn_usage(app, account.id.clone());
            return Ok(account);
        }
        Tool::Claude => {
            let s = run_claude_sign_in(&state, Some(email).filter(|e| !e.trim().is_empty())).await?;
            state.core.add_from_sign_in(&name, &color, s).await
        }
        Tool::Grok => {
            let s = run_grok_sign_in(&state).await?;
            state.core.add_grok_from_sign_in(&name, &color, s).await
        }
        Tool::Codex => {
            let s = run_codex_sign_in(&state).await?;
            state.core.add_codex_from_sign_in(&name, &color, s).await
        }
    }
    .map_err(err)?;
    changed(&app);
    spawn_usage(app.clone(), a.id.clone());
    Ok(a)
}

#[tauri::command]
async fn import_current(app: AppHandle, state: State<'_, AppState>, tool: Tool, name: String, color: String) -> Result<Account, String> {
    let a = match tool {
        Tool::Antigravity => state.core.import_agy(&name, &color).await,
        Tool::Claude => state.core.import_live(&name, &color).await,
        Tool::Grok => state.core.import_grok_live(&name, &color).await,
        Tool::Codex => state.core.import_codex_live(&name, &color).await,
    }
    .map_err(err)?;
    changed(&app);
    spawn_usage(app.clone(), a.id.clone());
    Ok(a)
}

#[tauri::command]
async fn cancel_sign_in(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(h) = state.sign_in.lock().await.take() {
        h.abort();
    }
    Ok(())
}

#[tauri::command]
async fn relink_account(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Account, String> {
    let (tool, email) = {
        let data = state.core.store().load().map_err(err)?;
        let a = data.get(&id).map_err(err)?;
        (a.tool, a.email.clone())
    };
    let a = match tool {
        Tool::Antigravity => {
            let core = state.core.clone();
            let result = run_cancellable(&state, async move { core.agy_sign_in(Some(&id), "", "").await }).await;
            changed(&app);
            let account = result?;
            spawn_usage(app, account.id.clone());
            return Ok(account);
        }
        Tool::Claude => {
            let s = run_claude_sign_in(&state, Some(email)).await?;
            state.core.relink_from_sign_in(&id, s).await
        }
        Tool::Grok => {
            let s = run_grok_sign_in(&state).await?;
            state.core.relink_grok_from_sign_in(&id, s).await
        }
        Tool::Codex => {
            let s = run_codex_sign_in(&state).await?;
            state.core.relink_codex_from_sign_in(&id, s).await
        }
    }
    .map_err(err)?;
    changed(&app);
    spawn_usage(app.clone(), a.id.clone());
    Ok(a)
}

#[tauri::command]
fn update_account(app: AppHandle, state: State<'_, AppState>, id: String, name: Option<String>, color: Option<String>) -> Result<Account, String> {
    let a = state.core.rename(&id, name.as_deref(), color.as_deref()).map_err(err)?;
    changed(&app);
    Ok(a)
}

#[tauri::command]
async fn remove_account(app: AppHandle, state: State<'_, AppState>, id: String, sign_out: bool) -> Result<(), String> {
    let result = state.core.remove(&id, sign_out).await.map_err(err);
    changed(&app);
    result
}

#[tauri::command]
async fn refresh_usage(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let r = state.core.usage(&id).await.map(|_| ()).map_err(err);
    changed(&app);
    r
}

/// Spends one of a Codex account's banked resets. The UI asks first: it can't be undone.
#[tauri::command]
async fn use_reset(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<String, String> {
    let r = state.core.codex_use_reset(&id).await.map(|r| r.message().to_string()).map_err(err);
    changed(&app);
    r
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Importable {
    path: String,
    email: String,
    suggested_name: String,
    /// The login the tool uses now, which can be added without signing in.
    current: bool,
    tool: Tool,
}

/// Logins already on this computer that Rota doesn't have yet: Claude's old
/// folder-per-account setup and default folder, and the other tools’ current accounts.
#[tauri::command]
async fn find_importable(state: State<'_, AppState>) -> Result<Vec<Importable>, String> {
    let data = state.core.store().load().map_err(err)?;
    let home = dirs::home_dir().ok_or("no home folder")?;
    let mut dirs_found: Vec<(PathBuf, String)> = vec![(home.join(".claude"), String::new())];
    if let Ok(rd) = std::fs::read_dir(&home) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(suffix) = name.strip_prefix(".claude-acc-")
                && e.path().is_dir() {
                    dirs_found.push((e.path(), suffix.to_string()));
                }
        }
    }
    let now = rota_core::login::now_ms();
    let mut out = vec![];
    for (dir, suggested) in dirs_found {
        let paths = paths_for(&dir)?;
        let (Ok(Some(l)), Ok(Some(acct))) = (live::read_login(&paths), live::read_oauth_account(&paths)) else { continue };
        if rota_core::login::is_dead(&l, now) {
            continue;
        }
        let Some(uuid) = rota_core::uuid_of(&acct) else { continue };
        if data.by_uuid(Tool::Claude, &uuid).is_some() || out.iter().any(|i: &Importable| i.email == rota_core::email_of(&acct).unwrap_or_default()) {
            continue;
        }
        out.push(Importable {
            path: dir.to_string_lossy().into(),
            email: rota_core::email_of(&acct).unwrap_or_default(),
            suggested_name: suggested,
            current: dir == home.join(".claude"),
            tool: Tool::Claude,
        });
    }
    let grok = state.core.grok_paths();
    if let Ok(Some(session)) = grok_live::read_session(grok)
        && let Some(entry) = grok_live::primary(&session)
        && grok_live::refresh_token(entry).is_some()
        && let Some(uid) = grok_live::user_id(entry)
        && data.by_uuid(Tool::Grok, uid).is_none()
    {
        out.push(Importable {
            path: grok.home.to_string_lossy().into(),
            email: grok_live::email(entry).unwrap_or_default().into(),
            suggested_name: String::new(),
            current: true,
            tool: Tool::Grok,
        });
    }
    let codex = state.core.codex_paths();
    if codex_live::check_storage(codex).is_ok()
        && let Ok(Some(login)) = codex_live::read_login(codex)
        && codex_live::refresh_token(&login).is_some()
        && let Some(id) = codex_live::account_id(&login)
        && data.by_uuid(Tool::Codex, id).is_none()
    {
        out.push(Importable {
            path: codex.home.to_string_lossy().into(),
            email: codex_live::email(&login).unwrap_or_default(),
            suggested_name: String::new(),
            current: true,
            tool: Tool::Codex,
        });
    }
    if let Ok(Some(email)) = rota_core::antigravity::identity().await
        && data.by_uuid(Tool::Antigravity, &email).is_none()
    {
        out.push(Importable {
            path: "agy".into(),
            email,
            suggested_name: String::new(),
            current: true,
            tool: Tool::Antigravity,
        });
    }
    Ok(out)
}

#[tauri::command]
async fn stale_sessions(state: State<'_, AppState>, tool: Tool) -> Result<Stale, String> {
    let Some(live) = state.core.list().map_err(err)?.into_iter().find(|v| v.is_live && v.account.tool == tool) else {
        return Ok(Stale::default());
    };
    let data = state.core.store().load().map_err(err)?;
    let home = dirs::home_dir().ok_or("no home folder")?;
    let (running, default_dir) = match tool {
        Tool::Antigravity => (tauri::async_runtime::spawn_blocking(sessions::running_agy).await.map_err(err)?, home.join(".gemini")),
        Tool::Claude => (tauri::async_runtime::spawn_blocking(sessions::running).await.map_err(err)?, home.join(".claude")),
        Tool::Grok => (tauri::async_runtime::spawn_blocking(sessions::running_grok).await.map_err(err)?, home.join(".grok")),
        Tool::Codex => (tauri::async_runtime::spawn_blocking(sessions::running_codex).await.map_err(err)?, home.join(".codex")),
    };
    Ok(sessions::stale(&running, &data.switches_for(tool), &live.account.id, &default_dir))
}

#[tauri::command]
async fn old_folders(state: State<'_, AppState>) -> Result<Vec<rota_core::folders::OldFolder>, String> {
    let data = state.core.store().load().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || rota_core::folders::list(&data, &sessions::running())).await.map_err(err)
}

#[tauri::command]
async fn trash_folder(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let data = state.core.store().load().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || rota_core::folders::move_to_trash(&path, &data, &sessions::running()))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Bring up the main window from the panel, optionally at a screen ("settings") or an
/// account ("account:<id>").
#[tauri::command]
fn open_main(app: AppHandle, target: Option<String>) {
    hide_panel(&app);
    show_main(&app);
    if let Some(t) = target {
        let _ = app.emit("open-target", t);
    }
}

#[tauri::command]
fn close_panel(app: AppHandle) {
    hide_panel(&app);
}

#[tauri::command]
fn fit_panel(app: AppHandle, height: f64) {
    app.state::<AppState>().panel.lock().unwrap().height = height.clamp(120.0, 720.0);
    place_panel(&app);
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
fn update_status(state: State<'_, AppState>) -> Option<UpdateInfo> {
    state.update.lock().unwrap().as_ref().map(UpdateInfo::from)
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    check_for_update(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    install_pending_update(&app).await
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn window_glass(window: tauri::Window, state: State<'_, AppState>) -> bool {
    state.glass.lock().unwrap().contains(window.label())
}

#[tauri::command]
fn setup_checks(state: State<'_, AppState>) -> Vec<rota_core::setup::Issue> {
    let ignore = state.settings.load().unwrap_or_default().ignore_account_dialog_check;
    let has_claude = state
        .core
        .store()
        .load()
        .map(|d| d.accounts.iter().any(|a| a.tool == Tool::Claude))
        .unwrap_or(false);
    let mut issues = rota_core::setup::check();
    if ignore || !has_claude {
        issues.retain(|i| i.id != "claude:account-dialog");
    }
    issues
}

#[tauri::command]
fn fix_setup(id: String) -> Result<(), String> {
    rota_core::setup::fix(&id).map_err(err)
}

/// Finding `claude` may ask the login shell, which can take a moment.
async fn find_claude() -> Option<PathBuf> {
    tauri::async_runtime::spawn_blocking(signin::find_claude).await.ok().flatten()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeStatus {
    path: Option<String>,
}

#[tauri::command]
async fn claude_status() -> ClaudeStatus {
    ClaudeStatus { path: find_claude().await.map(|p| p.to_string_lossy().into()) }
}

async fn find_grok() -> Option<PathBuf> {
    tauri::async_runtime::spawn_blocking(grok_signin::find_grok).await.ok().flatten()
}

#[tauri::command]
async fn grok_status() -> ClaudeStatus {
    ClaudeStatus { path: find_grok().await.map(|p| p.to_string_lossy().into()) }
}

async fn find_codex() -> Option<PathBuf> {
    tauri::async_runtime::spawn_blocking(codex_signin::find_codex).await.ok().flatten()
}

#[tauri::command]
async fn antigravity_status() -> ClaudeStatus {
    let path = tauri::async_runtime::spawn_blocking(rota_core::antigravity::find_agy).await.ok().flatten();
    ClaudeStatus { path: path.map(|p| p.to_string_lossy().into()) }
}

#[tauri::command]
async fn codex_status() -> ClaudeStatus {
    ClaudeStatus { path: find_codex().await.map(|p| p.to_string_lossy().into()) }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    state.settings.load().map_err(err)
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> Result<Settings, String> {
    let old = state.settings.load().unwrap_or_default();
    let new = settings.sanitized();
    if new.shortcut != old.shortcut
        && let Err(e) = apply_shortcut(&app, &new.shortcut)
    {
        let _ = apply_shortcut(&app, &old.shortcut);
        return Err(e);
    }
    let saved = state.settings.save(&new).map_err(err)?;
    apply_theme(&app, &saved.theme);
    if saved.hide_details != old.hide_details {
        refresh_tray(&app);
    }
    if saved.usage_check_minutes != old.usage_check_minutes {
        state.usage_wake.notify_one();
    }
    Ok(saved)
}

#[tauri::command]
fn test_notification(app: AppHandle) -> Result<(), String> {
    app.notification()
        .builder()
        .title("Rota notifications are on")
        .body("This is how Rota tells you about usage limits and logins that need a new sign-in.")
        .show()
        .map_err(err)
}

#[tauri::command]
fn autostart_enabled(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(err)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    let launcher = app.autolaunch();
    if on { launcher.enable() } else { launcher.disable() }.map_err(err)
}

/// The default folder keeps its account info in `~/.claude.json`, not inside the folder.
fn paths_for(dir: &std::path::Path) -> Result<ClaudePaths, String> {
    let home = dirs::home_dir().ok_or("no home folder")?;
    Ok(if dir == home.join(".claude") { ClaudePaths::default_home().map_err(err)? } else { ClaudePaths::for_config_dir(dir) })
}

// ---------- background work ----------

fn spawn_usage(app: AppHandle, id: String) {
    tauri::async_runtime::spawn(async move {
        let core = app.state::<AppState>().core.clone();
        let _ = core.usage(&id).await;
        changed(&app);
    });
}

async fn usage_loop(app: AppHandle) {
    loop {
        let (core, wake) = {
            let s = app.state::<AppState>();
            (s.core.clone(), s.usage_wake.clone())
        };
        if let Ok(data) = core.store().load() {
            for a in data.accounts {
                let _ = core.usage(&a.id).await;
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
            changed(&app);
            send_alerts(&app);
        }
        let minutes = app.state::<AppState>().settings.load().map(|s| s.usage_check_minutes).unwrap_or(5);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(u64::from(minutes) * 60)) => {}
            _ = wake.notified() => {}
        }
    }
}

async fn check_for_update(app: &AppHandle) -> Result<Option<UpdateInfo>, String> {
    let found = app.updater().map_err(err)?.check().await.map_err(err)?;
    let info = found.as_ref().map(UpdateInfo::from);
    *app.state::<AppState>().update.lock().unwrap() = found;
    if let Some(info) = &info {
        let _ = app.emit("update-available", info);
        refresh_tray(app);
    }
    Ok(info)
}

static INSTALLING: AtomicBool = AtomicBool::new(false);

async fn install_pending_update(app: &AppHandle) -> Result<(), String> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("Rota is already updating.".into());
    }
    let result = download_and_restart(app).await;
    INSTALLING.store(false, Ordering::SeqCst);
    result
}

async fn download_and_restart(app: &AppHandle) -> Result<(), String> {
    let pending = app.state::<AppState>().update.lock().unwrap().clone();
    let update = match pending {
        Some(u) => u,
        None => {
            check_for_update(app).await?;
            app.state::<AppState>().update.lock().unwrap().clone().ok_or("Rota is up to date.")?
        }
    };
    update.download_and_install(|_, _| {}, || {}).await.map_err(err)?;
    app.restart()
}

async fn update_loop(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(10)).await;
    loop {
        if let Err(e) = check_for_update(&app).await {
            eprintln!("rota: update check failed: {e}");
        }
        tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
    }
}

fn send_alerts(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (Ok(settings), Ok(accounts)) = (state.settings.load(), state.core.list()) else { return };
    let now = rota_core::login::now_ms();
    match state.notified.take_new(rota_core::alerts::due(&accounts, &settings, now), now) {
        Ok(fresh) => {
            for a in fresh {
                if let Err(e) = app.notification().builder().title(a.title).body(a.body).show() {
                    eprintln!("rota: notification failed: {e}");
                }
            }
        }
        Err(e) => eprintln!("rota: can't record notifications: {e}"),
    }
}

/// Watch the live login. When it changes, save renewed keys to the right account and
/// undo an old session switching back. A file gets a file watcher plus a slow safety
/// poll; a Keychain item (Mac) can't be watched, so it's polled more often.
fn start_watcher(app: AppHandle, creds_file: Option<PathBuf>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let watcher = creds_file.as_deref().and_then(|f| watch_file(f, tx.clone(), true));
    let every = if watcher.is_some() { Duration::from_secs(60) } else { Duration::from_secs(15) };
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if tx.send(()).is_err() {
                break;
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        let _keep = watcher;
        sync_tool(app.clone(), Tool::Claude).await;
        while rx.recv().await.is_some() {
            // Let a burst of writes settle, then look once.
            tokio::time::sleep(Duration::from_millis(700)).await;
            while rx.try_recv().is_ok() {}
            sync_tool(app.clone(), Tool::Claude).await;
        }
    });
}

/// The same for Grok Build's `auth.json`. Its folder may not exist yet, so the safety
/// poll also keeps looking for it.
fn start_grok_watcher(app: AppHandle, auth_file: PathBuf) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    tauri::async_runtime::spawn(async move {
        let mut watcher = None;
        loop {
            if watcher.is_none() && auth_file.parent().is_some_and(|d| d.is_dir()) {
                watcher = watch_file(&auth_file, tx.clone(), false);
            }
            sync_tool(app.clone(), Tool::Grok).await;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => {}
                _ = rx.recv() => {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                    while rx.try_recv().is_ok() {}
                }
            }
        }
    });
}

/// The same for Codex's `auth.json`. It may be a symlink, so the real file's folder is
/// watched too, and the safety poll also keeps looking for `~/.codex` until it appears.
fn start_codex_watcher(app: AppHandle, paths: CodexPaths) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    tauri::async_runtime::spawn(async move {
        // The watchers stop when dropped, so they're kept with the path they watch.
        let mut watched: Option<(PathBuf, Vec<notify::RecommendedWatcher>)> = None;
        loop {
            if paths.home.is_dir() {
                let target = paths.auth_target();
                if watched.as_ref().map(|(t, _)| t) != Some(&target) {
                    let mut fresh = vec![];
                    let auth = paths.auth_file();
                    fresh.extend(watch_file(&auth, tx.clone(), false));
                    let mut wanted = 1;
                    // Compare parent folders rather than the symlinked file itself, since canonicalize resolves both to target.
                    let same_target = target
                        .parent()
                        .zip(auth.parent())
                        .is_some_and(|(a, b)| sessions::same_dir(a, b))
                        && target.file_name() == auth.file_name();
                    if !same_target {
                        wanted += 1;
                        fresh.extend(watch_file(&target, tx.clone(), false));
                    }
                    if fresh.len() == wanted {
                        watched = Some((target, fresh));
                    }
                }
            }
            sync_tool(app.clone(), Tool::Codex).await;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(60)) => {}
                _ = rx.recv() => {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                    while rx.try_recv().is_ok() {}
                }
            }
        }
    });
}

async fn sync_tool(app: AppHandle, tool: Tool) {
    let core = app.state::<AppState>().core.clone();
    let outcome = match tool {
        Tool::Antigravity => core.sync_agy().await,
        Tool::Claude => core.sync_live().await,
        Tool::Grok => core.sync_grok().await,
        Tool::Codex => core.sync_codex().await,
    };
    match outcome {
        Ok(SyncOutcome::Unchanged) => {}
        Ok(SyncOutcome::AntigravityChanged) => {
            changed(&app);
            if let Ok(data) = core.store().load()
                && let Some(id) = data.active_id(Tool::Antigravity)
            {
                spawn_usage(app, id.to_owned());
            }
        }
        Ok(o) => {
            let _ = app.emit("live-sync", &o);
            changed(&app);
        }
        Err(e) => eprintln!("rota: {} sync failed: {e}", tool.label()),
    }
}

fn watch_file(
    creds: &std::path::Path,
    tx: tokio::sync::mpsc::UnboundedSender<()>,
    create_dir: bool,
) -> Option<notify::RecommendedWatcher> {
    use notify::{RecursiveMode, Watcher};
    let file_name = creds.file_name().map(|f| f.to_owned());
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res
            && ev.paths.iter().any(|p| p.file_name() == file_name.as_deref())
        {
            let _ = tx.send(());
        }
    })
    .map_err(|e| eprintln!("rota: can't watch the login file: {e}"))
    .ok()?;
    let dir = creds.parent()?;
    if create_dir {
        let _ = std::fs::create_dir_all(dir);
    }
    watcher
        .watch(dir, RecursiveMode::NonRecursive)
        .map_err(|e| eprintln!("rota: can't watch {}: {e}", dir.display()))
        .ok()?;
    Some(watcher)
}

// ---------- tray ----------

fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    if let Ok(menu) = build_menu(app) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    let state = app.state::<AppState>();
    let accounts = state.core.list().unwrap_or_default();
    let settings = state.settings.load().unwrap_or_default();
    let with_accounts = Tool::ALL.iter().filter(|t| accounts.iter().any(|v| v.account.tool == **t)).count();
    let mixed = with_accounts > 1;
    let mut first = true;
    for tool in Tool::ALL {
        let group: Vec<_> = accounts.iter().filter(|v| v.account.tool == tool).collect();
        if group.is_empty() {
            continue;
        }
        if mixed {
            if !first {
                menu.append(&PredefinedMenuItem::separator(app)?)?;
            }
            menu.append(&MenuItem::with_id(app, format!("header:{tool:?}"), tool.label(), false, None::<&str>)?)?;
        }
        first = false;
        for v in group {
            let a = &v.account;
            let limit = a.last_usage.as_ref().and_then(|u| match tool {
                Tool::Claude => u.limits.iter().find(|l| l.kind == "session"),
                Tool::Grok | Tool::Codex => u.limits.first(),
                Tool::Antigravity => u.limits.iter().max_by(|a, b| a.percent.total_cmp(&b.percent)),
            });
            let meter = limit.map(|l| format!("  {:.0}%", l.percent)).unwrap_or_default();
            let name = settings.shown(&a.name);
            let label = if v.is_live { format!("● {name}{meter}") } else { format!("    {name}{meter}") };
            menu.append(&MenuItem::with_id(app, format!("switch:{}", a.id), label, !v.is_live, None::<&str>)?)?;
        }
    }
    if !accounts.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    if let Some(u) = state.update.lock().unwrap().as_ref() {
        menu.append(&MenuItem::with_id(app, "update", format!("Update to Rota {}", u.version), true, None::<&str>)?)?;
    }
    menu.append(&MenuItem::with_id(app, "open", "Open Rota", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit Rota", true, None::<&str>)?)?;
    Ok(menu)
}

/// On Mac, Rota lives in the menu bar and only shows in the Dock while its window is open.
fn show_in_dock(app: &AppHandle, visible: bool) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(visible);
    #[cfg(not(target_os = "macos"))]
    let _ = (app, visible);
}

fn show_main(app: &AppHandle) {
    show_in_dock(app, true);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    show_in_dock(app, false);
}

/// The global shortcut brings Rota forward, or puts it away if it's already in front.
fn toggle_main(app: &AppHandle) {
    let in_front = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    if in_front { hide_main(app) } else { show_main(app) }
}

fn apply_shortcut(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(err)?;
    if shortcut.is_empty() {
        return Ok(());
    }
    // Registration "succeeds" on Wayland but the keys only arrive while an X11 app is focused.
    #[cfg(target_os = "linux")]
    if std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Err("Wayland doesn't let apps set global shortcuts. Add one in your desktop's keyboard settings that runs Rota instead; it brings the open window forward.".into());
    }
    shortcuts
        .register(shortcut)
        .map_err(|e| format!("Couldn't use that shortcut ({e}). Another app may already have it."))
}

fn apply_theme(app: &AppHandle, theme: &str) {
    let theme = match theme {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    for w in app.webview_windows().values() {
        let _ = w.set_theme(theme);
    }
}

// ---------- panel ----------

#[cfg(not(target_os = "linux"))]
fn create_panel(app: &AppHandle) -> tauri::Result<()> {
    let w = tauri::WebviewWindowBuilder::new(app, PANEL, tauri::WebviewUrl::default())
        .title("Rota")
        .inner_size(PANEL_WIDTH, 420.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .visible(false)
        .focused(false)
        .build()?;
    apply_glass(app, &w);
    Ok(())
}

fn toggle_panel(app: &AppHandle, rect: tauri::Rect) {
    let Some(w) = app.get_webview_window(PANEL) else { return show_main(app) };
    if w.is_visible().unwrap_or(false) {
        return hide_panel(app);
    }
    {
        let state = app.state::<AppState>();
        let mut p = state.panel.lock().unwrap();
        if p.hidden_at.is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
            return;
        }
        let scale = w.scale_factor().unwrap_or(1.0);
        p.anchor = Some((rect.position.to_physical(scale), rect.size.to_physical(scale)));
    }
    place_panel(app);
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to(PANEL, "panel-shown", ());
}

fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(PANEL)
        && w.is_visible().unwrap_or(false)
    {
        let _ = w.hide();
        app.state::<AppState>().panel.lock().unwrap().hidden_at = Some(Instant::now());
    }
}

/// Size the panel to its content and hang it from the tray icon: below it when the icon
/// is at the top of the screen (the Mac menu bar), above it when it's at the bottom (the
/// Windows taskbar), kept inside the screen.
fn place_panel(app: &AppHandle) {
    let Some(w) = app.get_webview_window(PANEL) else { return };
    let (anchor, height) = {
        let state = app.state::<AppState>();
        let p = state.panel.lock().unwrap();
        (p.anchor, p.height)
    };
    let Some((pos, size)) = anchor else { return };
    let (cx, cy) = (pos.x + size.width / 2.0, pos.y + size.height / 2.0);
    let monitors = app.available_monitors().unwrap_or_default();
    let Some(m) = monitors
        .iter()
        .find(|m| {
            let (p, s) = (m.position(), m.size());
            cx >= p.x as f64 && cx < p.x as f64 + s.width as f64 && cy >= p.y as f64 && cy < p.y as f64 + s.height as f64
        })
        .or(monitors.first())
    else {
        return;
    };
    let scale = m.scale_factor();
    let (ww, wh) = (PANEL_WIDTH * scale, height * scale);
    let gap = 6.0 * scale;
    let area = m.work_area();
    let (ax, ay) = (area.position.x as f64, area.position.y as f64);
    let (aw, ah) = (area.size.width as f64, area.size.height as f64);
    let x = (cx - ww / 2.0).min(ax + aw - ww - gap).max(ax + gap);
    let below = cy < m.position().y as f64 + m.size().height as f64 / 2.0;
    let y = if below { (pos.y + size.height + gap).max(ay + gap) } else { (pos.y - wh - gap).min(ay + ah - wh - gap) };
    let _ = w.set_size(LogicalSize::new(PANEL_WIDTH, height));
    let _ = w.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

/// The system's translucent window background: vibrancy on a Mac, Mica on Windows 11.
/// Where it isn't available (Windows 10, Linux) the page keeps its solid background.
fn apply_glass(app: &AppHandle, w: &WebviewWindow) {
    let panel = w.label() == PANEL;
    #[cfg(target_os = "macos")]
    let ok = {
        use window_vibrancy::{NSVisualEffectMaterial, NSVisualEffectState, apply_vibrancy};
        let (material, state, radius) = if panel {
            (NSVisualEffectMaterial::Popover, NSVisualEffectState::Active, Some(12.0))
        } else {
            (NSVisualEffectMaterial::Sidebar, NSVisualEffectState::FollowsWindowActiveState, None)
        };
        apply_vibrancy(w, material, Some(state), radius).is_ok()
    };
    #[cfg(target_os = "windows")]
    let ok = {
        let _ = panel;
        window_vibrancy::apply_mica(w, None).is_ok()
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let ok = {
        let _ = panel;
        false
    };
    if ok {
        app.state::<AppState>().glass.lock().unwrap().insert(w.label().to_string());
    }
}

// ---------- app ----------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = ClaudePaths::default_home().expect("home folder");
    let grok_paths = GrokPaths::default_home().expect("home folder");
    let grok_auth = grok_paths.auth_file();
    let codex_paths = CodexPaths::default_home().expect("home folder");
    let store = Store::new(Store::default_path().expect("app data folder"));
    #[cfg(all(target_os = "macos", not(debug_assertions)))]
    let vault = rota_core::mac_vault::MacVault {
        helper: std::env::current_exe().expect("Rota executable").with_file_name("../Helpers/rota-keychain"),
        certificate: include_str!("../binaries/rota-keychain.cert"),
    };
    #[cfg(not(all(target_os = "macos", not(debug_assertions))))]
    let vault = KeyringVault::new("Rota");
    let core: Core = Arc::new(Rota::new(
        paths.clone(),
        grok_paths,
        codex_paths.clone(),
        store,
        Box::new(vault),
        HttpApi::new(),
        HttpGrokApi::new(),
        HttpCodexApi::new(),
    ));
    let settings = SettingsStore::new(SettingsStore::default_path().expect("app data folder"));
    let notified = Notified::new(Notified::default_path().expect("app data folder"));

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_autostart::Builder::new().arg(HIDDEN_ARG).build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle_main(app);
                    }
                })
                .build(),
        )
        .manage(AppState {
            core,
            sign_in: Mutex::new(None),
            settings,
            notified,
            usage_wake: Arc::new(Notify::new()),
            panel: std::sync::Mutex::new(Panel { anchor: None, height: 420.0, hidden_at: None }),
            glass: std::sync::Mutex::new(HashSet::new()),
            update: std::sync::Mutex::new(None),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let prefs = handle.state::<AppState>().settings.load().unwrap_or_default();
            if let Err(e) = apply_shortcut(&handle, &prefs.shortcut) {
                eprintln!("rota: {e}");
            }
            let on_click = handle.clone();
            let _ = handle.notification().on_action(move |_| show_main(&on_click));
            let tray = TrayIconBuilder::with_id(TRAY_ID);
            #[cfg(target_os = "macos")]
            let tray = tray.icon(tauri::include_image!("icons/tray-template.png")).icon_as_template(true);
            #[cfg(not(target_os = "macos"))]
            let tray = tray.icon(app.default_window_icon().cloned().expect("app icon"));
            tray.tooltip("Rota")
                .menu(&build_menu(&handle)?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| {
                    let id = e.id().as_ref().to_string();
                    if id == "open" {
                        show_main(app);
                    } else if id == "update" {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            if let Err(e) = install_pending_update(&app).await {
                                eprintln!("rota: update failed: {e}");
                            }
                        });
                    } else if id == "quit" {
                        app.exit(0);
                    } else if let Some(acc) = id.strip_prefix("switch:") {
                        let app = app.clone();
                        let acc = acc.to_string();
                        tauri::async_runtime::spawn(async move {
                            let core = app.state::<AppState>().core.clone();
                            match core.switch(&acc).await {
                                Ok(a) if a.tool == Tool::Antigravity => spawn_usage(app.clone(), a.id),
                                Err(rota_core::Error::Antigravity(message)) => {
                                    let _ = app.notification().builder().title("Antigravity switch failed").body(message).show();
                                }
                                Err(e) => eprintln!("rota: switch failed: {e}"),
                                Ok(_) => {}
                            }
                            changed(&app);
                        });
                    }
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = e {
                        toggle_panel(tray.app_handle(), rect);
                    }
                })
                .build(app)?;
            if let Some(main) = handle.get_webview_window("main") {
                apply_glass(&handle, &main);
            }
            // Linux uses the native AppIndicator tray menu directly and Wayland blocks
            // absolute window positioning, so skip the floating popover panel there.
            #[cfg(not(target_os = "linux"))]
            create_panel(&handle)?;
            apply_theme(&handle, &prefs.theme);

            if std::env::args().any(|a| a == HIDDEN_ARG) {
                show_in_dock(&handle, false);
            } else {
                show_main(&handle);
            }
            start_watcher(handle.clone(), paths.credentials_file().map(PathBuf::from));
            start_grok_watcher(handle.clone(), grok_auth.clone());
            start_codex_watcher(handle.clone(), codex_paths.clone());
            let agy = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    sync_tool(agy.clone(), Tool::Antigravity).await;
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            });
            tauri::async_runtime::spawn(update_loop(handle.clone()));
            tauri::async_runtime::spawn(usage_loop(handle));
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) if window.label() == PANEL => hide_panel(window.app_handle()),
            // Closing the window keeps Rota running in the tray, so the watcher keeps
            // logins safe.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if window.label() == PANEL {
                    hide_panel(window.app_handle());
                } else {
                    hide_main(window.app_handle());
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            list_accounts,
            switch_account,
            add_account,
            cancel_sign_in,
            relink_account,
            update_account,
            remove_account,
            refresh_usage,
            use_reset,
            find_importable,
            import_current,
            setup_checks,
            fix_setup,
            autostart_enabled,
            set_autostart,
            claude_status,
            grok_status,
            antigravity_status,
            codex_status,
            get_settings,
            save_settings,
            test_notification,
            stale_sessions,
            old_folders,
            trash_folder,
            open_main,
            close_panel,
            fit_panel,
            quit_app,
            window_glass,
            app_version,
            update_status,
            check_update,
            install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Rota");
}
