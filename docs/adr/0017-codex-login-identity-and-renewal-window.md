# 0017. Codex: an account is a login, refuse switches only around expiry

Status: Accepted · 2026-12-11

Amends [0015](0015-codex.md). The rest of 0015 still holds.

## Context

The review of the first Codex build checked 0015 against Codex's source (tag `rust-v0.172.0`). Three facts in 0015 were wrong or missing:

- **In-app workspace switching.** Codex can switch ChatGPT workspace without a new sign-in (`login/src/auth/manager/workspace_switching.rs`). It exchanges the access token for one scoped to the new workspace and rewrites `tokens.account_id`, but keeps the same `refresh_token`. Because 0015 matches by `account_id`, Rota would treat the old workspace's account as idle after such a switch. It would then renew that account with the refresh token the live Codex still holds, and Codex's next renewal would fail with `refresh_token_reused`.
- **Renewal is on demand.** Codex renews only when it needs a token and the access token's `exp` is within 5 minutes (`proactive_refresh_reason` in `manager.rs`). The 8-day `last_refresh` rule applies only when the expiry can't be read. 0015's refusal also used the 8-day rule. With 240-hour tokens and an always-running app-server daemon, that would block switches for about the last 2 days of every 10.
- **`agent_identity`.** The top-level `agent_identity` record in `auth.json` holds a workspace's `account_id` and a private key. Codex clears it on a workspace switch, and only uses it when the `account_id` matches.

## Decision

- **An account is one ChatGPT login.** To identify the owner of a login, Rota matches by refresh token first (against each Codex account's saved login), then by `tokens.account_id`. When a known login shows up with a different `account_id`, it's the same account in another workspace: Rota updates that account's `account_uuid`, email and plan to follow it, and records no switch.
- **Two safety rules, checked everywhere a Codex login is renewed or saved:**
  - Never renew a saved login whose refresh token equals the live one.
  - Never save a login into an account when its refresh token belongs to another account's saved login.
- **The switch refusal covers only the time around expiry.** Rota refuses a switch with "Codex is renewing this login" only when a Codex session without its own `CODEX_HOME` is running and the live access token is between 5 minutes before and 10 minutes after its expiry. Outside that window the switch goes ahead. The 8-day rule is dropped. If the access token has been expired for more than 10 minutes, Codex is idle and won't renew until its next request.
- **`agent_identity` is part of the login.** Rota saves it with `tokens` and `last_refresh` and swaps it the same way. A saved login without one removes it from `auth.json`.

## Rejected alternatives

- **Keep matching only by workspace ID and add just the safety rules.** An in-app workspace switch would then show up as an unknown login, and the user would have to re-add an account they already have.
- **Drop the refusal entirely.** Losing a login then needs a switch during a sub-second renewal request. That's rare, but it costs a new sign-in, and the window around expiry is cheap to guard.
- **Keep the 8-day rule.** It doesn't match when Codex renews, and it would block switches for days.
- **Clear `agent_identity` on every switch**, the way Codex's own workspace switch does. Codex would then register a new agent identity on every switch, when Rota can simply keep each account's own.

## Consequences

- One Rota account can move between workspaces when the user switches workspace in Codex. Its meters then show that workspace's limits.
- Two Rota accounts can still be the same person in two workspaces, as long as each was signed in separately and so has its own refresh token.
- A switch can be refused for up to about 15 minutes. That only happens if Codex is running and the access token is near expiry. It usually clears as soon as Codex sends its next request.
- 0015's Consequences line "refused for up to a minute ... about once every 8 to 10 days" is replaced by the line above.
