# 0002. Saved logins live in the OS credential store and never reach the UI

Status: Accepted · 2026-11-27

Amended by [0025](0025-one-keychain-item-per-macos-login.md) for the macOS saved login format.

## Context

On Windows and Linux, Claude Code keeps its login in a plain-text file. Rota holds several accounts' long-lived keys at once, so it must not add more plain-text copies. The UI runs in a webview, which is the part most exposed to injected content.

## Decision

- Each account's saved login lives in the OS credential store under service `Rota`, item `account:<id>`. The `keyring` crate gives us macOS Keychain, Windows Credential Manager and the Linux Secret Service.
- Windows Credential Manager holds at most 2560 bytes per item, and a Grok Build login is longer. So a secret over 1000 characters is split into `account:<id>#0..n` pieces, and the main item stores `rota-pieces:<n>`. All the pieces are written before the main item points at them.
- Only the Rust core reads or writes saved logins. Commands return account names, emails, plans, usage and dates, never keys. Logs, notifications and error messages never include keys.
- If the credential store can't be reached, Rota fails with a clear message. It never falls back to a plain file.

## Consequences

- A compromised webview can't read keys, because there's no command that returns one.
- On Linux, Rota needs a running, unlocked Secret Service (GNOME Keyring or KWallet). The error message says so ([0012](0012-linux-support.md)).
- Core tests use `MemoryVault`, so they never touch real credential stores. The Mac-only Keychain tests write and delete their own test items.
