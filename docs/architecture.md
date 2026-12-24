# How Rota fits together

This page covers the parts of Rota, how they talk to each other, and the rules every change has to keep. [design.md](design.md) tells the story of how Rota came to work this way. The decisions behind each rule are recorded in [adr/](adr/README.md).

If a change would break one of these rules, write a new ADR first. Don't quietly work around a rule.

## The parts

```
 React UI (src)                          tray menu, notifications
     │  one typed bridge: src/api.ts            ▲
     ▼                                          │
 Tauri shell (src-tauri)  ── watchers, usage loop, update loop, alerts
     │  plain Rust calls
     ▼
 Rota core (crates/rota-core)  ── vault, live files, vendor APIs, store
     │
     ▼
 OS credential store · ~/.claude · ~/.claude.json · ~/.grok · ~/.codex · Anthropic, xAI and OpenAI
 agy CLI · bundled agy-auth · Google
```

| Part | Owns | Never does |
|---|---|---|
| `crates/rota-core` | Every decision about accounts: switching, syncing, renewing, usage, sign-in, alerts, setup checks, the store and the vault. | Depend on Tauri, open windows or know about the UI. |
| `src-tauri` | Wiring: builds the core, turns it into commands, runs the background loops, owns windows, the tray, notifications, the shortcut and the updater. | Touch login files or the vault directly, or make account decisions the core should make. |
| `src` | What people see. Talks to the shell only through [src/api.ts](../src/api.ts). | Import `@tauri-apps/*` anywhere except `api.ts`, or see a token. |
| `crates/rota-core/src/bin/rota-cli.rs` | A small CLI over the core for testing against scratch folders. | Ship to users. |
| `landing` | The website. Separate Vite project, shares no code with the app. | |

[ADR 0007](adr/0007-core-shell-ui-layers.md) explains why the work is split this way.

## Rules

[ADR 0021](adr/0021-antigravity-helper.md) covers Antigravity. [ADR 0022](adr/0022-bundled-antigravity-helper.md) pins the helper shipped next to the executable. The bundled agy-auth owns snapshots, switching and quota requests. Rota verifies the CLI email, resolves an exact helper account and follows external changes without automatic rotation.

For Antigravity, the helper owns credential storage (including a live file mirror), renewal, desktop state and Google requests. The direct storage, sign-in, identity and network rules below describe Claude Code, Grok Build and Codex.

1. **Logins never leave the Rust core.** Saved logins live only in the OS credential store, under Rota's own items. Commands return names, emails, plans, usage and dates, never keys. Nothing that looks like a key goes into logs, notifications or error messages. There is no plain-text fallback when the credential store is unavailable. ([0002](adr/0002-saved-logins-in-os-credential-store.md))
2. **Only the login changes.** Every app keeps using the tool's default folder. Rota changes the login fields and nothing else. It never touches MCP tool logins, the xAI or OpenAI API key, history or settings. The one exception is `CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG` in `~/.claude/settings.json`, written only when the person presses Fix. Fields Rota doesn't recognise are kept exactly as they were. ([0001](adr/0001-one-shared-folder-swap-only-the-login.md), [0018](adr/0018-offer-to-turn-off-claude-account-dialog.md))
3. **Every write to a live login is locked, atomic, checked and undoable.** Take the core's lock, snapshot, write to a temp file and swap it in, read it back, and restore the snapshot on any failure. Re-read a file just before writing it, because Claude Code writes `~/.claude.json` often. For Grok Build, also hold Grok's own `auth.json.lock`. For Codex, hold `auth.lock` and then `auth.json.lock`, always in that order, against the resolved `auth.json` if it's a symlink. Never delete or break any of these locks. ([0003](adr/0003-live-writes-locked-atomic-verified.md), [0015](adr/0015-codex.md))
4. **Never renew the login a tool is using right now, and save every renewal before anything else.** A renewal replaces the long-lived key for good. If the new key isn't saved, that account is logged out. ([0004](adr/0004-never-renew-the-live-login.md))
5. **Sign-ins happen in a throwaway folder.** Run the tool's own login with its home folder pointed at a fresh temp folder. Check whose login came back by account ID, save it to that one account, then delete the folder. Never copy keys out of another tool folder. ([0005](adr/0005-sign-in-in-a-throwaway-folder.md))
6. **Logins are matched by account ID**, never by name or email text. Codex accounts are matched by the login first (its refresh token), then by the workspace `account_id`, because Codex can change workspace without a new sign-in. ([0017](adr/0017-codex-login-identity-and-renewal-window.md))
7. **Every renewal of the live login gets saved, and a switch back from an old session gets undone.** That's the watcher's job, and it has to keep running. ([0006](adr/0006-watch-the-live-login.md))
8. **Each tool has its own account in use.** Switching one tool never touches another tool's files. ([0008](adr/0008-tools-side-by-side.md))
9. **Rota talks only to the vendors and GitHub.** Network calls go only to Anthropic, xAI, OpenAI and GitHub releases, using the OS certificate store. For OpenAI that is `auth.openai.com/oauth/token`, `chatgpt.com/backend-api/wham/usage` and the banked-reset list and use addresses under `wham/rate-limit-reset-credits`, all fixed in code and never read from a login file or environment variable. A Codex reset is used only when the person confirms it, never automatically. There's no Rota server and no analytics. When an undocumented endpoint fails, usage shows as unavailable and switching keeps working. ([0010](adr/0010-network-vendor-endpoints-only.md), [0016](adr/0016-openai-endpoints.md), [0019](adr/0019-codex-banked-resets.md))
10. **Updates must be signed.** Rota refuses an update that isn't signed with the release key. `latest.json` is written once, by the publish job. ([0011](adr/0011-releases-and-signed-updates.md))

## Where things live

| What | Mac | Windows | Linux |
|---|---|---|---|
| Saved logins (service `Rota`, item `account:<id>`, plus `account:<id>#<n>` pieces for long ones on Windows and Linux) | [One Keychain item per login](adr/0025-one-keychain-item-per-macos-login.md) through the [signed helper](adr/0024-stable-macos-keychain-helper.md) in release builds | Credential Manager | Secret Service (GNOME Keyring, KWallet) |
| `accounts.json`, `settings.json`, `notified.json` | `~/Library/Application Support/Rota/` | `%APPDATA%\Rota\` | `~/.local/share/Rota/` |
| Claude Code's live login | Keychain item `Claude Code-credentials`, account `$USER` | `~/.claude/.credentials.json` → `claudeAiOauth` | `~/.claude/.credentials.json` → `claudeAiOauth` |
| Claude Code account details | `~/.claude.json` → `oauthAccount` | same | same |
| Grok Build's live login | `~/.grok/auth.json` (or `$GROK_HOME`), every entry except `xai::api_key`, guarded by `auth.json.lock` | same | same |
| Codex's live login | `~/.codex/auth.json` (or `$CODEX_HOME`): `tokens`, `last_refresh` and `agent_identity`, guarded by `auth.lock` and `auth.json.lock` | same | same |

## How the pieces talk

**Commands.** The UI calls the shell with `invoke`, through the `RotaApi` interface in `api.ts`. Each command is a thin wrapper in [src-tauri/src/lib.rs](../src-tauri/src/lib.rs). It calls the core, emits change events, and turns errors into strings. The core's error messages are written to be shown to people as they are.

**Events from the shell to the UI.**

| Event | When |
|---|---|
| `accounts-changed` | Anything about accounts changed (switch, renewal, usage). The UI reloads the list. |
| `live-sync` | The watcher saved a renewal, undid a switch back, or found an unknown login. Carries a `SyncOutcome`. |
| `update-available` | The update check found a newer version. |
| `panel-shown` | The tray panel opened (not on Linux). |
| `open-target` | The panel asked the main window to open Settings or an account. |

**Background work in the shell.**

| Loop | What it does | How often |
|---|---|---|
| Claude watcher | Watches the live login and calls `sync_live` once the writes settle (700 ms). | On every file change plus a check every 60 s. On a Mac it checks the Keychain item every 15 s, since that can't be watched. |
| Grok watcher | The same for `auth.json`, calling `sync_grok`. Keeps looking until `~/.grok` appears. | On every file change plus a check every 60 s. |
| Codex watcher | The same for `~/.codex/auth.json`, calling `sync_codex`. Also watches the target when `auth.json` is a symlink. | On every file change plus a check every 60 s. |
| Usage loop | Checks usage for every account, then sends any alerts that are due. | Every 1–60 minutes, as set in Settings (5 by default). It also runs right away when that setting changes. |
| Update loop | Checks GitHub for a newer signed release. | 10 s after start, then every 6 hours. |

## Platform code

Put platform branches at the lowest layer that differs: `vault.rs`, `live.rs`, `signin.rs` and `sessions.rs` in the core, and windows, tray, glass and shortcut in the shell. Use `cfg!(...)` inside expressions when both branches compile everywhere, so every platform's code is type-checked on any machine. Use `#[cfg(...)]` only for code that can't compile elsewhere. Code that only compiles on Linux gets checked only by the Linux CI job, so keep it small.

The UI tells platforms apart by `navigator.userAgent`. `isMac` lives in [src/shortcut.ts](../src/shortcut.ts).

| | Mac | Windows | Linux |
|---|---|---|---|
| Tray click | Opens the panel | Opens the panel | Opens the menu ([0013](adr/0013-no-tray-panel-on-linux.md)) |
| Translucent window | Vibrancy | Mica on Windows 11 | None |
| Global shortcut | Yes | Yes | On X11 only, not Wayland ([0014](adr/0014-no-global-shortcut-on-wayland.md)) |
| Update format | `.app.tar.gz` | NSIS or MSI installer | AppImage, `.deb` or `.rpm` |

## Checklists

**Adding a command.** Do all five, or the browser preview breaks:
1. Add the logic to the core.
2. Add a `#[tauri::command]` wrapper in `src-tauri/src/lib.rs`.
3. Register it in `generate_handler!`.
4. Add it to `RotaApi` and `tauriApi()` in `src/api.ts`.
5. Add a sample version to `src/mock.ts`.

**Adding a setting.**
1. Add the field, its default and its allowed range (`sanitized`) to `crates/rota-core/src/settings.rs`.
2. Add the type in `src/types.ts` and the default in `src/mock.ts`.
3. Add the control in `src/SettingsSheet.tsx`.
4. Add any side effect to `save_settings` in `lib.rs`.

**Adding a tool.** Copy the Grok Build or Codex layout:
1. Create `live`, `signin`, `api` and `usage` modules under `crates/rota-core/src/<tool>/`.
2. Add a `Tool` variant with its own active account. Replace any code that assumes two tools ("Grok, otherwise Claude") with an exhaustive `match` on `Tool`, or a lookup keyed by tool in the UI.
3. Add a watcher in the shell, and a section in the README's "What Rota swaps" table.
4. Write an ADR for anything about the tool that breaks the pattern, such as a lock or how its login names the user.

**Adding a platform or a download format.** This is where things got missed last time. Update every one of these:
- the build matrices in `.github/workflows/ci.yml` and `release.yml`
- the list of required update keys in the release workflow's publish job
- `README.md` (badge, install, first launch, build from source, where logins are stored)
- `.github/release-notes.md`
- `CONTRIBUTING.md` (releasing)
- `SECURITY.md` (where logins are stored)
- `landing/index.html` (download buttons, version line, security section, FAQ)
- `landing/public/assets/og.svg`, then regenerate `og.png` with `rsvg-convert -w 1200 -h 630`
- the table in this file

Before you finish, search the whole repo for the old platform list, for example `grep -rni "mac and windows\|mac or windows"`.

## Checks

```sh
cargo test -p rota-core
cargo clippy --workspace -- -D warnings
pnpm build
(cd landing && pnpm build)
```

Changes to switching, the vault or sign-in need a test in `crates/rota-core/src/tests.rs` (or `grok/tests.rs`, `codex/tests.rs`) that covers the failure case. Those tests use `MemoryVault`, `FakeApi`, `FakeGrokApi` and `FakeCodexApi`, so they never touch real logins. For a real-world check, run `rota-cli` with `--claude-dir`, `--data` and `--vault` pointed at scratch copies.
