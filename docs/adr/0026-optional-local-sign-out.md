# 0026. Offer local sign-out when removing the active account

Status: Accepted · 2026-12-23

Amends [0023](0023-switch-away-from-removed-accounts.md) for explicit sign-out only.

## Context

Removing an account leaves its login in the provider's default profile. People may want to stop using that login on this computer as well as remove it from Rota.

## Decision

Keep **Remove from Rota** as the default. Only an active account offers **Remove and sign out**. Recheck the active selection and the provider's live identity under the core lock. Refuse if either changed or ownership is uncertain. Clear only the matching local login, preserve unrelated settings and credentials, and verify sign-out before removing the saved account. Use the provider file locks and rollback rules for local writes. For Antigravity use agy logout and verify its status. Its agy-auth snapshot stays in the helper.

If sign-out fails, keep the saved account and report the error. A failure removing the saved copy after successful sign-out must be reported separately. This action does not revoke other devices or terminate running sessions.

## Rejected alternatives

- Automatic sign-out can interrupt running work without consent.
- Trusting the UI alone can sign out a different account after an external switch.
- Deleting whole credential files can erase unrelated logins.

## Consequences

Codex reports a signed-in account even for an empty JSON object. Under both Codex locks, remove the resolved auth file only if it contains just the verified ChatGPT login and an optional null API key. Refuse to remove a file with unrelated data.

Existing sessions may retain cached access until restarted. A user can still choose removal alone if a provider cannot confirm the live identity.
