//! Claude Code sessions running on this computer. A session reads the login once when it
//! starts, so after a switch the ones started earlier still use the old account until
//! they're restarted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::store::Switch;

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub pid: u32,
    /// Milliseconds since the epoch.
    pub started_at: i64,
    /// The app it runs in, such as "VS Code", "T3 Code" or "Terminal".
    pub app: String,
    /// Set when the session runs from its own folder, so it never follows Rota.
    pub config_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stale {
    pub count: usize,
    /// The account they're still on, when every one of them started on the same one.
    pub account_id: Option<String>,
    /// Apps with how many stale sessions each, most first.
    pub apps: Vec<AppCount>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppCount {
    pub app: String,
    pub count: usize,
}

/// Every Claude Code session running now, one per session (not its helper processes).
pub fn running() -> Vec<Session> {
    collect(is_claude, "CLAUDE_CONFIG_DIR")
}

/// Every Grok Build session running now. `GROK_HOME` plays the part of the config folder.
pub fn running_grok() -> Vec<Session> {
    collect(is_grok, "GROK_HOME")
}

/// Every Codex session running now, including the editor extension's and the desktop
/// app's. `CODEX_HOME` plays the part of the config folder.
pub fn running_codex() -> Vec<Session> {
    collect(is_codex, "CODEX_HOME")
}

// Desktop and CLI can retain the old Google session until restarted.
pub fn running_agy() -> Vec<Session> {
    collect(|p| {
        let name = p.name().to_string_lossy().to_ascii_lowercase();
        matches!(name.trim_end_matches(".exe"), "agy" | "antigravity" | "antigravity ide")
    }, "")
}

fn collect(is_tool: fn(&Process) -> bool, dir_var: &str) -> Vec<Session> {
    let Ok(mut sys) = System::new() else { return vec![] };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_environ(UpdateKind::OnlyIfNotSet),
    );
    let procs = sys.processes();
    let is_session = |pid: &Pid| procs.get(pid).is_some_and(is_tool);
    procs
        .iter()
        .filter(|(pid, _)| is_session(pid))
        // A session can start helper copies of itself; count the outermost one.
        .filter(|(pid, _)| !ancestors(procs, **pid).any(|a| is_session(&a)))
        .map(|(pid, p)| Session {
            pid: pid.as_u32(),
            started_at: p.start_time() as i64 * 1000,
            app: app_of(procs, *pid),
            config_dir: (!dir_var.is_empty()).then(|| env_var(p, dir_var)).flatten().filter(|v| !v.is_empty()).map(PathBuf::from),
        })
        .collect()
}

/// Sessions still on an account other than `live_id`. A session is on whichever account
/// was live when it started; one that started before the earliest switch Rota recorded is
/// counted too, since a switch has happened since. Sessions with their own folder don't
/// follow switches at all, so they're left out.
pub fn stale(sessions: &[Session], switches: &[Switch], live_id: &str, default_dir: &Path) -> Stale {
    if switches.is_empty() {
        return Stale::default();
    }
    let mut accounts: Vec<Option<&str>> = vec![];
    let mut apps: HashMap<&str, usize> = HashMap::new();
    for s in sessions {
        if s.config_dir.as_deref().is_some_and(|d| !same_dir(d, default_dir)) {
            continue;
        }
        let on = switches.iter().rev().find(|w| w.at <= s.started_at).map(|w| w.id.as_str());
        if on == Some(live_id) {
            continue;
        }
        accounts.push(on);
        *apps.entry(&s.app).or_default() += 1;
    }
    let account_id = match accounts.first() {
        Some(Some(a)) if accounts.iter().all(|x| *x == Some(*a)) => Some(a.to_string()),
        _ => None,
    };
    let mut apps: Vec<AppCount> = apps.into_iter().map(|(app, count)| AppCount { app: app.into(), count }).collect();
    apps.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.app.cmp(&b.app)));
    Stale { count: accounts.len(), account_id, apps }
}

/// How many sessions are known to have started on `id` (by the recorded switches) and
/// follow the default folder.
pub fn on_account(sessions: &[Session], switches: &[Switch], id: &str, default_dir: &Path) -> usize {
    sessions
        .iter()
        .filter(|s| s.config_dir.as_deref().is_none_or(|d| same_dir(d, default_dir)))
        .filter(|s| switches.iter().rev().find(|w| w.at <= s.started_at).is_some_and(|w| w.id == id))
        .count()
}

pub fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let s = p.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    norm(a) == norm(b)
}

fn is_claude(p: &Process) -> bool {
    let exe = p.exe().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(p.name()));
    let path = exe.to_string_lossy();
    let stem = exe.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let args: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().to_string()).collect();
    // The Claude desktop app is also called Claude; it isn't a Claude Code session.
    let desktop_app = path.contains(".app/Contents/MacOS/Claude") || path.contains("AnthropicClaude");
    let native = !desktop_app && (stem == "claude" || (cfg!(windows) && stem.eq_ignore_ascii_case("claude")));
    let via_node = stem.to_lowercase().starts_with("node")
        && args.iter().any(|a| {
            let a = a.replace('\\', "/");
            a.contains("@anthropic-ai/claude-code/") && (a.ends_with("cli.js") || a.ends_with("cli.mjs"))
        });
    let first_arg = args.iter().skip(if via_node { 2 } else { 1 }).find(|a| !a.starts_with('-'));
    (native || via_node) && first_arg.is_none_or(|a| a != "auth")
}

fn is_grok(p: &Process) -> bool {
    let exe = p.exe().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(p.name()));
    let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    // The installer links `~/.grok/bin/grok` to a download named like `grok-macos-aarch64`,
    // and the resolved executable is what the OS reports.
    let named = stem == "grok" || ["grok-macos-", "grok-linux-", "grok-windows-"].iter().any(|p| stem.starts_with(p));
    // `grok login` is a sign-in, such as the ones Rota runs itself.
    named && p.cmd().get(1).is_none_or(|a| a.to_string_lossy() != "login")
}

fn is_codex(p: &Process) -> bool {
    let exe = p.exe().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(p.name()));
    let args: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().to_string()).collect();
    codex_session(&exe, &args)
}

/// Whether this program is a running Codex: the CLI, the copy bundled in the VS Code
/// extension, the desktop app's `codex app-server`, or the npm launcher under Node. Not
/// `codex login` (such as the ones Rota runs itself) and not the app-server daemon's
/// `pid-update-loop` helper.
fn codex_session(exe: &Path, args: &[String]) -> bool {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let via_node = stem.starts_with("node")
        && args.iter().skip(1).any(|a| {
            let a = a.replace('\\', "/");
            a.contains("@openai/codex/") && (a.ends_with("codex.js") || a.ends_with("codex.mjs"))
        });
    if stem != "codex" && !via_node {
        return false;
    }
    if is_codex_desktop_window(exe) {
        return false;
    }
    if args.iter().any(|a| a == "pid-update-loop") {
        return false;
    }
    let rest = &args[if via_node { 2.min(args.len()) } else { 1.min(args.len()) }..];
    !matches!(codex_subcommand(rest), Some("login" | "logout"))
}

/// The Codex desktop app's own window process, which shares the CLI's name but isn't a
/// session (its `codex app-server` child is).
fn is_codex_desktop_window(exe: &Path) -> bool {
    let path = exe.to_string_lossy().replace('\\', "/");
    if path.contains(".app/Contents/MacOS/Codex") {
        return true;
    }
    let cli_home = ["/npm/", "/node_modules/", ".vscode/extensions/", "/.codex/packages/", "openai.chatgpt"];
    path.rsplit('/').next() == Some("Codex.exe") && !cli_home.iter().any(|m| path.contains(m))
}

/// The first word of a Codex command line that isn't an option or an option's value.
fn codex_subcommand(args: &[String]) -> Option<&str> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if matches!(a.as_str(), "-c" | "--config" | "-m" | "--model" | "-p" | "--profile" | "-C" | "--cd") {
            it.next();
        } else if !a.starts_with('-') {
            return Some(a);
        }
    }
    None
}

/// Codex's desktop app runs its app-server from `~/.codex/packages/app-server-daemon`.
fn is_codex_daemon(exe: &Path) -> bool {
    exe.to_string_lossy().replace('\\', "/").contains(".codex/packages/app-server-daemon")
}

fn ancestors(procs: &HashMap<Pid, Process>, pid: Pid) -> impl Iterator<Item = Pid> + '_ {
    let mut cur = procs.get(&pid).and_then(Process::parent);
    let mut hops = 0;
    std::iter::from_fn(move || {
        let p = cur.filter(|p| p.as_u32() > 1 && hops < 40)?;
        hops += 1;
        cur = procs.get(&p).and_then(Process::parent).filter(|next| *next != p);
        Some(p)
    })
}

fn app_of(procs: &HashMap<Pid, Process>, pid: Pid) -> String {
    if procs.get(&pid).and_then(Process::exe).is_some_and(is_codex_daemon) {
        return "Codex app".into();
    }
    for a in ancestors(procs, pid) {
        let Some(p) = procs.get(&a) else { continue };
        let exe = p.exe().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(p.name()));
        if let Some(bundle) = exe.components().find_map(|c| c.as_os_str().to_str()?.strip_suffix(".app").map(String::from)) {
            return app_label(&bundle);
        }
        let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !cfg!(target_os = "macos") && !PASS_THROUGH.contains(&stem.as_str()) {
            return if matches!(stem.as_str(), "explorer" | "systemd" | "sshd") { "Terminal".into() } else { app_label(&stem) };
        }
    }
    "Terminal".into()
}

/// Shells and launchers between an app and the session it started.
const PASS_THROUGH: &[&str] = &[
    "claude", "grok", "codex", "node", "npm", "npx", "bun", "deno", "sh", "bash", "zsh", "fish", "cmd", "powershell", "pwsh",
    "conhost", "openconsole", "wsl", "wslhost", "login", "sudo", "tmux", "screen",
];

fn app_label(name: &str) -> String {
    let base = name.split(" (").next().unwrap_or(name).trim();
    match base.to_lowercase().as_str() {
        "visual studio code" | "code" | "code helper" => "VS Code".into(),
        "code - insiders" | "visual studio code - insiders" => "VS Code Insiders".into(),
        "windowsterminal" | "terminal" | "gnome-terminal" | "gnome-terminal-server" | "ptyxis" | "xfce4-terminal" => {
            "Terminal".into()
        }
        "konsole" => "Konsole".into(),
        "kitty" => "Kitty".into(),
        "alacritty" => "Alacritty".into(),
        "ghostty" => "Ghostty".into(),
        "foot" => "Foot".into(),
        "tilix" => "Tilix".into(),
        "iterm" | "iterm2" => "iTerm".into(),
        "wezterm-gui" | "wezterm" => "WezTerm".into(),
        "t3 code" | "t3code" => "T3 Code".into(),
        _ => {
            let mut c = base.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_else(|| "Terminal".into())
        }
    }
}

fn env_var(p: &Process, key: &str) -> Option<String> {
    p.environ().iter().find_map(|e| {
        let e = e.to_string_lossy();
        let (k, v) = e.split_once('=')?;
        (k == key).then(|| v.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(started_at: i64, app: &str) -> Session {
        Session { pid: started_at as u32, started_at, app: app.into(), config_dir: None }
    }

    fn sw(at: i64, id: &str) -> Switch {
        Switch { at, id: id.into() }
    }

    #[test]
    fn sessions_on_the_live_account_are_fine() {
        let home = Path::new("/home/me/.claude");
        let switches = [sw(100, "work"), sw(200, "personal")];
        let sessions = [s(150, "VS Code"), s(250, "Terminal"), s(160, "VS Code"), s(50, "T3 Code")];
        let st = stale(&sessions, &switches, "personal", home);
        assert_eq!(st.count, 3);
        assert_eq!(st.account_id, None);
        assert_eq!(st.apps[0], AppCount { app: "VS Code".into(), count: 2 });
    }

    #[test]
    fn names_the_old_account_when_they_all_share_it() {
        let switches = [sw(100, "work"), sw(200, "personal")];
        let st = stale(&[s(150, "VS Code"), s(170, "Terminal")], &switches, "personal", Path::new("/x"));
        assert_eq!(st.count, 2);
        assert_eq!(st.account_id.as_deref(), Some("work"));
    }

    #[test]
    fn switching_back_makes_old_sessions_current_again() {
        let switches = [sw(100, "work"), sw(200, "personal"), sw(300, "work")];
        assert_eq!(stale(&[s(150, "VS Code")], &switches, "work", Path::new("/x")).count, 0);
    }

    #[test]
    fn no_switch_recorded_means_nothing_is_stale() {
        assert_eq!(stale(&[s(150, "VS Code")], &[], "work", Path::new("/x")).count, 0);
    }

    #[test]
    fn sessions_with_their_own_folder_never_count() {
        let mut own = s(150, "VS Code");
        own.config_dir = Some("/home/me/.claude-acc-work".into());
        let switches = [sw(100, "work"), sw(200, "personal")];
        assert_eq!(stale(&[own], &switches, "personal", Path::new("/home/me/.claude")).count, 0);
    }

    #[test]
    fn grok_sessions_use_their_own_home_folder() {
        let mut own = s(150, "Terminal");
        own.config_dir = Some("/home/me/.grok-work".into());
        let mut default = s(160, "Terminal");
        default.config_dir = Some("/home/me/.grok".into());
        let switches = [sw(100, "grok-a"), sw(200, "grok-b")];
        let st = stale(&[own, default], &switches, "grok-b", Path::new("/home/me/.grok"));
        assert_eq!(st.count, 1);
        assert_eq!(st.account_id.as_deref(), Some("grok-a"));
    }

    #[test]
    fn counts_sessions_known_to_be_on_an_account() {
        let early = s(50, "Terminal");
        let on_a = s(150, "Terminal");
        let mut own = s(160, "Terminal");
        own.config_dir = Some("/home/me/.grok-work".into());
        let on_b = s(250, "VS Code");
        let switches = [sw(100, "a"), sw(200, "b")];
        let all = [early, on_a, own, on_b];
        assert_eq!(on_account(&all, &switches, "a", Path::new("/home/me/.grok")), 1);
        assert_eq!(on_account(&all, &switches, "b", Path::new("/home/me/.grok")), 1);
        assert_eq!(on_account(&all, &switches, "c", Path::new("/home/me/.grok")), 0);
    }

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn recognises_codex_sessions() {
        let cli = Path::new("/opt/homebrew/bin/codex");
        let vscode = Path::new("/Users/me/.vscode/extensions/openai.chatgpt-26.5.0-darwin-arm64/bin/macos-aarch64/codex");
        assert!(codex_session(cli, &args(&["codex"])));
        assert!(codex_session(cli, &args(&["codex", "resume", "--last"])));
        assert!(codex_session(vscode, &args(&["codex", "app-server", "--analytics-default-enabled"])));
        assert!(codex_session(Path::new("codex.exe"), &args(&["codex.exe"])));
        let node = Path::new("/usr/local/bin/node");
        assert!(codex_session(node, &args(&["node", "/usr/lib/node_modules/@openai/codex/bin/codex.js"])));
        assert!(!codex_session(node, &args(&["node", "server.js"])));
        assert!(!codex_session(Path::new("/usr/bin/codex-helper"), &args(&["codex-helper"])));
    }

    #[test]
    fn the_codex_desktop_apps_window_is_not_a_session() {
        let app = Path::new("/Applications/Codex.app/Contents/MacOS/Codex");
        assert!(!codex_session(app, &args(&["Codex"])));
        assert!(!codex_session(Path::new("/c/Users/me/AppData/Local/Programs/Codex/Codex.exe"), &args(&["Codex.exe"])));
        assert!(codex_session(Path::new("/Applications/Codex.app/Contents/Resources/codex"), &args(&["codex", "app-server"])));
        assert!(codex_session(Path::new("/c/Users/me/AppData/Roaming/npm/node_modules/@openai/codex/bin/Codex.exe"), &args(&["Codex.exe"])));
    }

    #[test]
    fn codex_logins_and_the_daemon_helper_are_not_sessions() {
        let cli = Path::new("/opt/homebrew/bin/codex");
        assert!(!codex_session(cli, &args(&["codex", "login"])));
        assert!(!codex_session(cli, &args(&["codex", "-c", "cli_auth_credentials_store=\"file\"", "login"])));
        assert!(!codex_session(cli, &args(&["codex", "logout"])));
        assert!(!codex_session(cli, &args(&["codex", "pid-update-loop"])));
        assert!(codex_session(cli, &args(&["codex", "-c", "model=\"login\""])));
        assert!(codex_session(cli, &args(&["codex", "exec", "login page"])));
    }

    #[test]
    fn the_desktop_apps_daemon_is_labelled() {
        assert!(is_codex_daemon(Path::new("/Users/me/.codex/packages/app-server-daemon/0.176.0/codex")));
        assert!(is_codex_daemon(Path::new("C:\\Users\\me\\.codex\\packages\\app-server-daemon\\codex.exe")));
        assert!(!is_codex_daemon(Path::new("/opt/homebrew/bin/codex")));
    }

    #[test]
    fn codex_sessions_use_their_own_home_folder() {
        let mut own = s(150, "Terminal");
        own.config_dir = Some("/home/me/.codex-work".into());
        let switches = [sw(100, "a"), sw(200, "b")];
        assert_eq!(stale(&[own], &switches, "b", Path::new("/home/me/.codex")).count, 0);
    }

    #[test]
    fn app_names_read_plainly() {
        assert_eq!(app_label("Visual Studio Code"), "VS Code");
        assert_eq!(app_label("T3 Code (Beta)"), "T3 Code");
        assert_eq!(app_label("windowsterminal"), "Terminal");
        assert_eq!(app_label("gnome-terminal-server"), "Terminal");
        assert_eq!(app_label("konsole"), "Konsole");
        assert_eq!(app_label("kitty"), "Kitty");
        assert_eq!(app_label("cursor"), "Cursor");
    }
}
