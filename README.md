<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" height="96" alt="Rota icon">
</p>

<h1 align="center">Rota</h1>

<p align="center">
  <strong>Hit a limit. Switch accounts. Keep coding.</strong><br>
  A menu bar app that swaps your Claude Code or Grok Build login in one click, while your history, skills and settings stay exactly where they are.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2fc0ab" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-555" alt="macOS, Windows and Linux">
  <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%202-555" alt="Built with Rust and Tauri 2">
  <a href="https://github.com/JC-Coder/rota/actions/workflows/ci.yml"><img src="https://github.com/JC-Coder/rota/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

<p align="center">
  <img src="docs/app.png" width="380" alt="Rota's main window with a Claude Code section and a Grok Build section, each showing the account in use with its usage meters and other accounts ready to switch to">
  &nbsp;&nbsp;
  <img src="docs/panel.png" width="300" alt="Rota's menu bar panel with Claude Code and Grok Build accounts, usage meters and one-click switch buttons">
</p>

## Why

If you use a coding agent with more than one account (work and personal, or a team seat and your own plan), the usual fix is a separate config folder per account: `CLAUDE_CONFIG_DIR` for Claude Code, `GROK_HOME` for Grok Build. That splits everything. Each folder gets its own history, skills, plugins and MCP logins, and every editor has to be told which folder to use. VS Code quietly falls back to a login screen.

Rota takes the other route. Every app keeps using the default folder (`~/.claude` or `~/.grok`), and Rota swaps only the login inside it. The Claude Code CLI, its VS Code extension, T3 Code, the `grok` CLI and anything else built on them follow the switch on their own, with nothing to configure.

| Tool | What Rota swaps | What it never touches |
|---|---|---|
| Claude Code | The Claude login (Keychain on Mac, `~/.claude/.credentials.json` on Windows and Linux) and the account details in `~/.claude.json` | History, projects, skills, plugins, settings, MCP tool logins |
| Grok Build | The session login in `~/.grok/auth.json` | Your xAI API key in the same file, `config.toml`, sessions, MCP tool logins |

## What it does

- **Claude Code and Grok Build, side by side.** Accounts for both tools live in one menu, each tool with its own account in use.
- **One-click switching** from the menu bar, the main window, or a global shortcut. Press `1`–`9` to pick an account, and Undo if you picked the wrong one.
- **Usage at a glance.** Claude Code's 5-hour and weekly limits and Grok Build's weekly or monthly allowance for every account, with reset countdowns, so you can see who has room before you stall.
- **Heads-up before you hit a wall.** Notifications when the account in use nears a limit (80% by default), naming the idle account with the most room, plus warnings 5 days and 1 day before a login needs a fresh sign-in.
- **Knows what didn't follow.** Rota lists running sessions that started on the old account and which app they're in, so you know what to restart.
- **Fixes what would block a switch.** It finds `CLAUDE_CONFIG_DIR` pins and VS Code, Cursor or Windsurf settings that point at an account folder, and fixes the editor setting in one click (with a backup).
- **Moves you off per-account folders.** Imports existing `~/.claude-acc-*` folders, and later moves the ones nothing uses to the Trash. It never deletes anything outright.
- **Screen-share friendly.** One button hides account names and emails everywhere, including the tray menu and notifications.

## How a switch works

Logins are the only thing Rota touches, so it treats them carefully:

1. Save the outgoing account's latest login first, since Claude Code may have renewed it since the last switch.
2. Write the target account's login in one step.
3. Read it back to check. If anything fails, the previous state is restored and nothing changes.

Saved logins live in **macOS Keychain**, **Windows Credential Manager**, or **Linux Secret Service** (GNOME Keyring / KWallet), and only Rota's Rust core reads or writes them. They never reach the web UI. Inside each tool's own files, Rota swaps just the login, as the table above shows.

Both tools renew their logins in the background, and a renewal replaces the old key for good. So Rota saves every renewal it sees, never renews the login a tool is using right now, and for Grok Build waits on Grok's own `auth.json.lock` before writing, so a renewal in progress is never overwritten. New accounts always sign in through the tool's own login: `claude auth login` or `grok login`.

The full design, including what was learned by testing against real accounts, is in [docs/design.md](docs/design.md).

## Install

Download the latest version from [Releases](https://github.com/JC-Coder/rota/releases/latest):

- **Mac** (macOS 11 or newer, Apple silicon or Intel): `Rota_<version>_universal.dmg`. Open it and drag Rota to Applications.
- **Windows** (10 or 11): `Rota_<version>_x64-setup.exe`.
- **Linux** (`x86_64` or `arm64`): `Rota_<version>_amd64.AppImage` / `Rota_<version>_aarch64.AppImage` (runs on any distro), or the `.deb` (Ubuntu/Debian) / `.rpm` (Fedora/RHEL) package. Updates to the `.deb` and `.rpm` ask for your password.

You also need [Claude Code](https://docs.claude.com/en/docs/claude-code), [Grok Build](https://github.com/xai-org/grok-build), or both. Rota updates itself from then on: when a new version is out, it shows **Restart to update**.

**First launch on a Mac.** Rota is signed but not yet notarised by Apple, so macOS blocks the first launch with "Apple could not verify Rota". Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You only do this once; updates open normally.

**First launch on Windows.** SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.

**First launch on Linux.** For the `.AppImage`, make it executable first (`chmod +x Rota_*.AppImage`). Saved logins require a running Secret Service keyring (such as GNOME Keyring or KWallet, included by default on Ubuntu/GNOME and KDE). On Wayland, apps can't set global shortcuts, so add one in your desktop's keyboard settings that runs Rota.

## Build from source

You need:

- Rust 1.89 or newer, via [rustup](https://rustup.rs)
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

The script creates a local signing certificate so every build you make has the same identity, and macOS remembers "Always Allow" across rebuilds. Rota reads Claude Code's Keychain item through macOS's `security` tool, the same way Claude Code does, so that item never prompts. Rota's own saved logins ask once each, the first time a newly signed build reads them.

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

In Settings (the gear button), it's worth doing three things once:

- Turn on **Start Rota when you log in**, so renewed logins are always saved.
- Press **Send a test notification**, so your OS asks to allow Rota's notifications.
- Record a **global shortcut** to bring Rota up from any app.

Sessions that are already running keep their account until they restart. Rota tells you which apps still have them open. In VS Code, **Developer: Reload Window** picks up the new login.

### Moving over from per-account folders

Add every account to Rota first, then remove any per-account Claude providers in T3 Code and any `CLAUDE_CONFIG_DIR` pins. Settings lists what's still pinned and fixes the VS Code setting for you. Your old `~/.claude-acc-*` folders can stay until you're happy.

## FAQ

**Does switching sign me out of my other accounts?**
No. Each account's login is kept in your system keychain and swapped in place. Removing an account from Rota doesn't sign it out anywhere.

**Can I use Claude Code and Grok Build accounts at the same time?**
Yes. Each tool has its own account in use, so switching Grok accounts never touches your Claude login, and the other way round.

**Why does a Claude account need a fresh sign-in about once a month?**
Claude Code logins last about 30 days, and renewing one doesn't extend that. Rota warns you ahead of time instead of letting it lapse mid-task. If a Grok login stops renewing, Rota marks that account as needing a new sign-in.

**Is this affiliated with Anthropic or xAI?**
No. Rota is an independent project and isn't affiliated with or endorsed by Anthropic or xAI. Use it with accounts you own, under the terms that apply to them.

## Roadmap

- Notarised Mac downloads, so the first launch needs no extra step
- Codex support, using the same keep-the-folder, swap-the-login approach
- Other coding agents that have accounts and usage limits

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers running the app, the sample-data UI mode, the CLI and the tests. To report a security issue, please see [SECURITY.md](SECURITY.md) instead of opening a public issue.

## License

[MIT](LICENSE)
