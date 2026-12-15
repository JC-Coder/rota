# 0004. Never renew the live login; save every renewal first

Status: Accepted · 2026-11-27

Amended by [0020](0020-antigravity.md) for Antigravity CLI.

## Context

Testing against real accounts showed that:
- every renewal hands back a new long-lived key and kills the old one
- a renewal never extends the 30-day limit
- Claude Code renews only the account in use, and only while it's running

If two parties renew the same login, one ends up holding a dead key.

## Decision

- Rota never renews the login a tool is using right now. The tool owns it. If its short key has expired, Rota shows the last known usage and lets the tool renew it.
- Rota renews idle accounts itself when it needs a fresh short key to read their usage. The new keys go into the vault before anything else happens.
- Before a switch, the live login is saved back to its owner's slot if it changed, so the outgoing account's newest key is never lost.
- A rejected renewal (`invalid_grant`) marks the account as needing a new sign-in.
- There's no background job to keep logins alive, since renewing doesn't extend the 30 days. Instead, Rota warns 5 days and 1 day before a login expires.

## Consequences

- The account in use can show slightly old usage until its tool renews the login.
- Every account needs a real sign-in about once a month. The warnings and one-click "Sign in again" make that cheap.
