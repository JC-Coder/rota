<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" height="96" alt="Rota icon">
</p>

<h1 align="center">Rota</h1>

<p align="center">
  <strong>Hit a limit. Switch accounts. Keep coding.</strong><br>
  Switch Claude Code, Grok Build, Codex or Antigravity accounts from your menu bar without rebuilding your workspace.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2fc0ab" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-555" alt="macOS, Windows and Linux">
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%202-555" alt="Built with Rust and Tauri 2">
  <a href="https://github.com/JC-Coder/rota/actions/workflows/ci.yml"><img src="https://github.com/JC-Coder/rota/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

<p align="center">
  <img src="docs/app.png" width="380" alt="Rota showing Antigravity model usage and saved accounts below the provider switcher">
  &nbsp;&nbsp;
  <img src="docs/panel.png" width="300" alt="Rota's menu bar panel showing Codex usage and a second account ready to switch to">
</p>

## Why

If you use a coding agent with more than one account (work and personal, or a team seat and your own plan), the usual fix is a separate config folder per account: `CLAUDE_CONFIG_DIR` for Claude Code, `GROK_HOME` for Grok Build, `CODEX_HOME` for Codex. That splits everything. Each folder gets its own history, skills, plugins and MCP logins, and every editor has to be told which folder to use. VS Code quietly falls back to a login screen.

For Claude Code, Grok Build and Codex, every app keeps using the default folder (`~/.claude`, `~/.grok` or `~/.codex`), and Rota swaps only the login inside it. The Claude Code CLI, its VS Code extension, T3 Code, the `grok` and `codex` CLIs and anything else built on them follow the switch on their own, with nothing to configure.

| Tool | What Rota swaps | What it never touches |
|---|---|---|
| Claude Code | The Claude login (Keychain on Mac, `~/.claude/.credentials.json` on Windows and Linux) and the account details in `~/.claude.json` | History, projects, skills, plugins, settings, MCP tool logins. The one exception: when you press Fix on the "stops open conversations after a switch" check, Rota adds `CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG` to `~/.claude/settings.json` (a backup is kept) |
| Grok Build | The session login in `~/.grok/auth.json` | Your xAI API key in the same file, `config.toml`, sessions, MCP tool logins |
| Antigravity | Saved CLI sessions and available desktop profiles through bundled `agy-auth` | Rota never reads the underlying Google tokens. |
| Codex | `tokens`, `last_refresh` and `agent_identity` in `~/.codex/auth.json` | `OPENAI_API_KEY`, `config.toml`, sessions, history, MCP tool logins |

## Antigravity

Install [Antigravity CLI](https://antigravity.google/docs/install/?tab=cli). Rota includes a [patched build](docs/adr/0022-bundled-antigravity-helper.md) of [agy-auth](https://github.com/fikrilal/agy-auth) for the unified credential store. You do not need npm or a separate helper installation.

1. Choose **Add account → Antigravity**. Use **Save current login** to import an existing session or **Continue with Google** to sign in.
2. To add another account, choose **Continue with Google** again. Rota saves the active CLI session before signing out. If it cannot save that session, it stops.
3. Choose **Switch** to activate a saved account, or **Undo** to switch back. Restart open clients so they pick up the change.

The account card shows the two most-used limits. Open **Details** for every reported model. Removing an account from Rota leaves its snapshot in the helper’s registry.

The helper manages Google credentials, including a live file mirror, and calls Google services for usage. Review [Google’s terms](https://antigravity.google/terms/) before using it. Third-party credential use can put Antigravity access at risk.

## What it does

- **One provider at a time.** Select a provider logo to see its accounts and usage. Rota remembers your selection across windows. Browsing providers leaves each login in place.
- **One-click switching** from the menu bar, the main window, or a global shortcut. Press `1`–`9` to pick an account from the visible provider, and Undo if you picked the wrong one.
- **Usage at a glance.** Claude Code's 5-hour and weekly limits, Grok Build's weekly or monthly allowance, and Codex's 5-hour and weekly windows (Plus and Pro) or single monthly window (Go) for every account, with reset countdowns, where available. Antigravity shows usage by model.
- **Heads-up before you hit a wall.** Notifications when the account in use nears a limit (80% by default), naming the idle account with the most room, plus warnings 5 days and 1 day before a login needs a fresh sign-in.
- **Knows what didn't follow.** Rota lists running sessions that started on the old account and which app they're in, so you know what to restart.
- **Fixes what would block a switch.** It finds `CLAUDE_CONFIG_DIR` pins and VS Code, Cursor or Windsurf settings that point at an account folder, and fixes the editor setting in one click (with a backup). It also offers to turn off Claude Code's "this conversation belongs to another account" check, so open conversations carry on after a switch. You can ignore that offer.
- **Moves you off per-account folders.** Imports existing `~/.claude-acc-*` folders, and later moves the ones nothing uses to the Trash. It never deletes anything outright.
- **Screen-share friendly.** One button hides account names and emails everywhere, including the tray menu and notifications.

## How a switch works

For Claude Code, Grok Build and Codex, Rota takes three steps when switching:

1. Save the outgoing account's latest login first, since Claude Code may have renewed it since the last switch.
2. Write the target account's login in one step.
3. Read it back to check. If anything fails, the previous state is restored and nothing changes.

For these three tools, saved logins live in **macOS Keychain**, **Windows Credential Manager**, or **Linux Secret Service** (GNOME Keyring / KWallet), and only Rota's Rust core reads or writes them. They never reach the web UI. Inside each tool's own files, Rota swaps just the login, as the table above shows.

These tools renew their logins in the background, and a renewal replaces the old key for good. So Rota saves every renewal it sees, never renews the login a tool is using right now, and waits on the tool's own lock before writing, so a renewal in progress is never overwritten. Grok Build has one lock, `auth.json.lock`. Codex has two, `auth.lock` and then `auth.json.lock`, and Rota takes them in that order. Codex renews only when its access token is about to expire, so Rota also holds off a switch for a few minutes around that moment and asks you to try again. New accounts always sign in through the tool's own login: `claude auth login`, `grok login` or `codex login`.

For Codex, Rota needs the default file storage (`cli_auth_credentials_store = "file"`) and a ChatGPT sign-in, not an API key. If Codex keeps its login in the keychain or is signed in with an API key, Rota says so and changes nothing.

The full design, including what was learned by testing against real accounts, is in [docs/design.md](docs/design.md).

## Install

Download the latest version from [Releases](https://github.com/JC-Coder/rota/releases/latest):

- **Mac** (macOS 11 or newer, Apple silicon or Intel): `Rota_<version>_universal.dmg`. Open it and drag Rota to Applications.
- **Windows** (10 or 11): `Rota_<version>_x64-setup.exe`.
- **Linux** (`x86_64` or `arm64`): `Rota_<version>_amd64.AppImage` / `Rota_<version>_aarch64.AppImage` (runs on any distro), or the `.deb` (Ubuntu/Debian) / `.rpm` (Fedora/RHEL) package. Updates to the `.deb` and `.rpm` ask for your password.

You also need at least one of [Claude Code](https://docs.claude.com/en/docs/claude-code), [Grok Build](https://github.com/xai-org/grok-build), [Codex](https://github.com/openai/codex) or [Antigravity CLI](https://antigravity.google/docs/install/?tab=cli). Rota updates itself from then on: when a new version is out, it shows **Restart to update**.

**First launch on a Mac.** Rota is signed but not yet notarised by Apple, so macOS blocks the first launch with "Apple could not verify Rota". Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You only do this once; updates open normally.

**First launch on Windows.** SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.

**First launch on Linux.** For the `.AppImage`, make it executable first (`chmod +x Rota_*.AppImage`). Saved logins require a running Secret Service keyring (such as GNOME Keyring or KWallet, included by default on Ubuntu/GNOME and KDE). On Wayland, apps can't set global shortcuts, so add one in your desktop's keyboard settings that runs Rota.

## Build from source

You need:

- Rust 1.89 or newer, via [rustup](https://rustup.rs)
- Go 1.24+ and Git to build the bundled helper
- Node 20+ and pnpm (`npm i -g pnpm`)
- **Mac:** Xcode Command Line Tools (`xcode-select --install`)
- **Windows:** Visual Studio Build Tools with "Desktop development with C++", and WebView2 (built into Windows 11)
- **Linux (Debian/Ubuntu):** `sudo apt install build-essential curl wget file libssl-dev libdbus-1-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf rpm`

### Mac

```sh
git clone https://github.com/JC-Coder/rota.git && cd rota
pnpm install
./scripts/mac-signing-cert.sh          # once per Mac
pnpm tauri build --bundles app
ditto target/release/bundle/macos/Rota.app /Applications/Rota.app
open /Applications/Rota.app
```

The script creates a local signing certificate. The packaged app and its Keychain helper use it to verify each other. Rota stores each macOS login in one Keychain item. The first time it reads a login saved in pieces by an older version, macOS may ask for permission for each piece. Rota verifies the combined login before removing the pieces. Choose **Always Allow** for the verified Rota helper to remember access. Ordinary app updates reuse the signed helper. Replacing the helper or switching between local and published builds can trigger new prompts.

### Windows

```powershell
git clone https://github.com/JC-Coder/rota.git; cd rota
pnpm install
pnpm tauri build
```

The installers land in `target/release/bundle/nsis` and `target/release/bundle/msi`. An installer built on your own PC doesn't need signing. If you want to sign it anyway, see [Signing on Windows](CONTRIBUTING.md#signing-on-windows).

### Linux

```sh
git clone https://github.com/JC-Coder/rota.git && cd rota
pnpm install
pnpm tauri build
```

The packages land in `target/release/bundle/appimage`, `target/release/bundle/deb` and `target/release/bundle/rpm`.

## Using it

Rota lives in the menu bar (the system tray on Windows and Linux). Click the icon for a compact panel with your meters and switch buttons; right-click for a plain menu. On Linux, clicking the icon opens the menu. Closing the main window keeps Rota running.

Choose **Add account** in the main window to pick a provider. The **+** in the panel opens the selected provider directly. If Rota detects an unsaved login, choose **Save current login** to keep it without signing in again.

In **Settings**, it's worth doing three things once:

- Turn on **Start Rota when you log in**, so renewed logins are always saved.
- Press **Send a test notification**, so your OS asks to allow Rota's notifications.
- Record a **global shortcut** to bring Rota up from any app.

Sessions that are already running keep their account until they restart. Rota tells you which apps still have them open. In VS Code, **Developer: Reload Window** picks up the new login. For Codex, that covers the CLI, the VS Code extension and the desktop app: each follows a switch once it restarts.

### Moving over from per-account folders

Add every account to Rota first, then remove any per-account Claude providers in T3 Code and any `CLAUDE_CONFIG_DIR` pins. Settings lists what's still pinned and fixes the VS Code setting for you. Your old `~/.claude-acc-*` folders can stay until you're happy.

## FAQ

**Does switching sign me out of my other accounts?**
Antigravity switches saved sessions through agy-auth. Adding another Google account signs out the current CLI session first. For Claude Code, Grok Build and Codex, each account's login is kept in your system keychain and swapped in place. **Remove from Rota** leaves the provider signed in. For the account in use, **Remove and sign out** also clears its local CLI login. Restart open sessions if they still show the old account. Other devices and Antigravity’s saved agy-auth snapshot are unaffected.

**Can I use accounts for different tools at the same time?**
Yes. Each tool has its own account in use, so switching Grok accounts never touches your Claude, Codex or Antigravity login, and the other way round.

**Why does a Claude account need a fresh sign-in about once a month?**
Claude Code logins last about 30 days, and renewing one doesn't extend that. Rota warns you ahead of time instead of letting it lapse mid-task. If a Grok or Codex login stops renewing, Rota marks that account as needing a new sign-in.

**Is this affiliated with Anthropic, xAI or OpenAI?**
No. Rota is an independent project and isn't affiliated with or endorsed by Anthropic, xAI or OpenAI. Use it with accounts you own, under the terms that apply to them.

## Roadmap

- Notarised Mac downloads, so the first launch needs no extra step
- Other coding agents that have accounts and usage limits

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers running the app, the sample-data UI mode, the CLI and the tests. To report a security issue, please see [SECURITY.md](SECURITY.md) instead of opening a public issue.

## License

[MIT](LICENSE)
