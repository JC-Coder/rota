# 0021. Switch saved Antigravity sessions through agy-auth

Status: Accepted · 2026-12-13

Amended by [0022](0022-bundled-antigravity-helper.md) for helper distribution.

Supersedes [0020](0020-antigravity.md).

## Context

The official CLI can verify a Google email but has no saved-account selector. Requiring browser sign-in for every switch breaks Rota's switch and Undo flow.

## Decision

Use the installed agy-auth CLI for encrypted snapshots, user-requested switches and per-account usage. Never request raw credentials or enable rotation. Use agy for initial Google sign-in and verification. Refuse to replace a session the helper cannot save. Match the exact saved identity, verify the live result and offer Undo through the same switch path. Warn about sessions that need restarting.

For Antigravity only, the helper owns storage, including its live file mirror, installation identifiers and desktop profile. It can contact Google directly for quotas. These are exceptions to the shared-login, vault, isolated sign-in, renewal and network rules. Follow external changes without automatically reversing them.

## Rejected alternatives

- Reimplementing the helper duplicates sensitive credential handling.
- Signing out on every switch requires repeated browser authorization.

## Consequences

Users must install a compatible helper and trust its storage and network behavior. Google's restrictions on third-party credentials still apply. Removing a Rota entry leaves the helper's independently managed session intact. Review this choice if Google adds native account selection.
