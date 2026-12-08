# 0012. Linux support

Status: Accepted · 2026-12-08

## Context

Claude Code and Grok Build both run on Linux, and both keep their logins in plain files there, the same way Claude Code does on Windows. Tauri 2 builds Linux apps. The open questions were where to keep saved logins, which download formats to ship, and how the tray and global shortcut behave on Linux desktops.

## Decision

- Ship for `x86_64` and `arm64` as AppImage, `.deb` and `.rpm`, built on `ubuntu-22.04` runners so the builds run on older glibc versions too.
- Saved logins go in the Secret Service through `keyring`'s `sync-secret-service` feature. When it fails, the error tells the person to start or unlock GNOME Keyring or KWallet. There's no plain-file fallback ([0002](0002-saved-logins-in-os-credential-store.md)).
- Claude Code's live login is `~/.claude/.credentials.json`, the same as on Windows. Rota's data lives in `~/.local/share/Rota/`. Editor settings are found under `~/.config`.
- The window is solid. `tauri.linux.conf.json` turns off transparency, since Linux has no vibrancy or Mica.
- Sessions running in common Linux terminals get proper labels (GNOME Terminal, Konsole, Kitty, Alacritty, Ghostty, Foot, Tilix and others). Sessions under `systemd` or `sshd` show as Terminal.
- All three formats update themselves. The AppImage replaces itself. `.deb` and `.rpm` updates ask for the person's password through the updater (pkexec).
- The tray and shortcut behave differently on Linux: see [0013](0013-no-tray-panel-on-linux.md) and [0014](0014-no-global-shortcut-on-wayland.md).

## Consequences

- Rota needs a Secret Service. Minimal window managers without one can't store logins.
- Code that only compiles on Linux (`#[cfg(target_os = "linux")]`) is checked only by CI's Linux job, never on a Mac or Windows machine.
- CI runs the core tests on Ubuntu, plus a Linux job that builds the UI and runs clippy across the workspace.
