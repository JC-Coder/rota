# 0023. A switch may replace the login of a removed account

Status: Accepted · 2026-12-22

Amends [0006](0006-watch-the-live-login.md). The rest of 0006 still holds.

Amended by [0026](0026-optional-local-sign-out.md) for explicit local sign-out.

## Context

0006 says Rota never overwrites the login of an account it doesn't know. Removing an account from Rota doesn't sign it out, so removing the account in use turned its login into an unknown one. Every later switch was then refused with "add it first so it isn't lost", even though the person had just removed it.

Claude Code can also leave a login block with empty tokens behind. Rota treated that as an unknown login too, and blocked switches to protect keys that didn't exist.

## Decision

- When a Claude Code, Grok Build or Codex account is removed, Rota keeps its account id (`account_uuid`) in the `removed` list in `accounts.json`. No key, name or email is kept.
- A switch may replace a live login whose account is in that list. It isn't saved first.
- A login that can't be renewed (no refresh token, or past its expiry) is never saved over an account's keys, and never blocks a switch.
- Any other unknown login still blocks the switch, as in 0006.
- Adding an account back makes it a known account again. Known accounts are matched before the list is checked, so its renewals are saved as usual.
- Antigravity is unchanged. Its helper saves the outgoing session itself ([0021](0021-antigravity-helper.md)).

## Rejected alternatives

- **Remember the removal only until the next switch.** A session still running on the removed account can write its login back later, and switches would be blocked again.
- **Sign the account out when it's removed.** Removing is meant to affect Rota only, and running sessions would lose their login.

## Consequences

- Removing the account in use no longer blocks switching.
- If someone signs back in to a removed account outside Rota, the next switch replaces that login and they have to sign in again. While Rota is running, its "isn't in Rota" notice still tells them to add it.
- Accounts removed by versions before this change aren't in the list. They have to be added and removed once more.
