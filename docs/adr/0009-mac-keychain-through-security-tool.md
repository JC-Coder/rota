# 0009. On a Mac, Claude Code's Keychain item goes through `security`

Status: Accepted · 2026-11-27

Amended by [0024](0024-stable-macos-keychain-helper.md) for saved logins in macOS release builds.

## Context

On a Mac, Claude Code keeps its login in the Keychain as a generic password: service `Claude Code-credentials` (plus `-<first 8 hex of sha256(dir)>` for a custom folder), account `$USER`. Long values are split into `#m` and `#0..n` items. Writing that item through the Keychain API would add Rota to its access list and trigger "allow access" prompts.

## Decision

- Rota reads and writes Claude Code's item through `/usr/bin/security`, the same way Claude Code does. That item already trusts the tool, so there's no prompt. The login is passed on stdin, so it never appears in the process list.
- Rota reads both the single-item and the split forms, and writes the single-item form.
- Rota's own saved logins stay in its own Keychain items ([0002](0002-saved-logins-in-os-credential-store.md)), which only Rota can read.
- Builds are signed with a stable self-signed identity, "Rota Local Signing" for local builds and "Rota Release Signing" in CI. That way "Always Allow" survives rebuilds and updates.

## Consequences

- No Keychain prompts for Claude Code's item, even across updates.
- Rota is tied to Claude Code's Keychain naming. If Claude Code changes it, this has to change too.
- Release builds aren't notarised, so the first launch after a browser download needs **Open Anyway**. A Developer ID would remove that step.
