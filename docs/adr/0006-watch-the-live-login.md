# 0006. Watch the live login and undo stale switch-backs

Status: Accepted · 2026-11-27

Amended by [0023](0023-switch-away-from-removed-accounts.md) for accounts removed from Rota.

## Context

Sessions that started before a switch still hold the old account. When one of them renews its login, it writes the old account back into the live file. That silently switches everyone back, and the old account's newest key then exists only in that file.

## Decision

- The shell watches each tool's live login with a file watcher, plus a check every 60 seconds in case the watcher misses something. A Mac Keychain item can't be watched, so it's checked every 15 seconds. After a change, the shell waits 700 ms for writes to settle, then calls the core's `sync_live` or `sync_grok`.
- The core works out whose login is live. For Claude Code that takes a profile call, because the keys and the identity live in different places. For Grok Build, the entry's `user_id` is enough. Then:
  - **The account in use:** save the renewed keys.
  - **Another account Rota knows:** save that account's keys, put the chosen account back, and tell the person to restart the old session.
  - **An account Rota doesn't know:** don't overwrite it. Ask the person to add it first, so it isn't lost.
- Rota records the last 20 switches and lists running tool processes (with `sysinfo`). Any session that started on a different account than the one in use is counted and shown with the app it runs in. Sessions with their own `CLAUDE_CONFIG_DIR` or `GROK_HOME` are left out, since they never follow switches.

## Consequences

- No renewal is lost, and an old session can't quietly undo a switch.
- The watcher only protects renewals while Rota is running, so Rota keeps running in the tray when its window closes, and can start at login.
- Session-to-app labels are a best guess from parent processes. When a terminal isn't recognised, the session shows under its process name.
