# 0020. Antigravity sign-in and usage through agy

Status: Superseded by [0021](0021-antigravity-helper.md) · 2026-12-13

## Context

Antigravity shares its live Google login across clients. The official CLI reports the current email and model quotas. It has no saved-account selector. The desktop app may need a restart.

## Decision

For Antigravity only, amend [0005](0005-sign-in-in-a-throwaway-folder.md) and [0004](0004-never-renew-the-live-login.md). Import the current identity or explicitly sign out and sign in through agy. Verify the selected email, the only identity exposed by login status. Google owns all credentials and renewals. Rota records account metadata and the last verified usage. Follow external changes without restoring earlier logins.

Keep [0010](0010-network-vendor-endpoints-only.md) unchanged. Use agy for network operations. Check identity before and after reading usage. Label inactive readings as cached.

## Rejected alternatives

- Separate homes split conversation history.
- A second encrypted vault duplicates storage. Direct Google credential reuse for private quota calls falls outside the supported CLI interface.

## Consequences

A switch requires Google sign-in. Cancellation after logout can leave the CLI signed out. Revisit if Google adds supported account selection or inactive quota queries.
