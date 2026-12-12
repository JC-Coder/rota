# 0015. Codex: swap `tokens` in `auth.json`, follow Codex's two locks

Status: Accepted · 2026-12-10

Amended by [0017](0017-codex-login-identity-and-renewal-window.md): accounts are matched by login, the switch refusal covers only the time around expiry, and `agent_identity` is swapped with the login.

Amends [0003](0003-live-writes-locked-atomic-verified.md) (adds Codex's locks) and [0008](0008-tools-side-by-side.md) (how the account in use is stored).

## Context

Codex keeps one home folder (`~/.codex`, or `$CODEX_HOME`) shared by the CLI, the VS Code extension and the desktop app's app-server. These facts come from a real install (CLI 0.172.0, app-server 0.176.0) and the matching source in `openai/codex` (`codex-rs/login/src/auth/`):

- The login is in `auth.json`: `auth_mode`, `OPENAI_API_KEY`, `tokens` (`id_token`, `access_token`, `refresh_token`, `account_id`, `login_owner_id`, `oauth_provenance`) and `last_refresh`.
- `cli_auth_credentials_store` can be `file` (the default), `keyring`, `auto` or `ephemeral`. Keyring mode stores the login under the OS credential store service `Codex Auth`. On a Mac, `auto` means keyring.
- Codex takes two OS file locks. It holds `auth.lock` for the whole read, change and write. It holds `auth.json.lock`, which sits next to the resolved `auth.json`, around each save, and waits up to 5 s for it. It never deletes either file. Writes go to a temp file and are renamed into place, following a symlinked `auth.json` to its target.
- Codex renews when the access token is within 5 minutes of expiry, or when `last_refresh` is older than 8 days. Access tokens last 240 hours. Refresh tokens rotate, and a reused one is rejected.
- Neither lock is held during the network call to renew. Afterwards Codex does a compare-and-save, and drops its write if `auth.json` changed in the meantime. Codex therefore never overwrites a switch, but a switch made mid-renewal throws away the outgoing account's new refresh token after its old one is already spent.
- Before renewing, a running Codex re-reads `auth.json`. If the `account_id` there differs from the one it started with, it refuses to renew. Old sessions keep their in-memory access token until it expires, then stop working until they're restarted. They never spend another account's refresh token.
- `tokens.account_id` is the ChatGPT workspace. One person in a personal and a team workspace has two different IDs.

## Decision

- **What gets swapped.** The login is `tokens` and `last_refresh`, and a switch sets `auth_mode` to `"chatgpt"`. `OPENAI_API_KEY` and every other top-level field stay as they are.
- **Matching.** A Codex account is matched by `tokens.account_id` (rule 6), which goes in `Account.account_uuid`. Each workspace is its own account.
- **Locks.** Every write to the live `auth.json` takes `auth.lock`, then `auth.json.lock`, in the same order Codex uses. Each lock is a polled `try_lock` with a 10 s limit. If either can't be taken, the operation fails and nothing changes. Rota never deletes, truncates or breaks either lock. Lock and write against the resolved `auth.json` target, so a symlinked setup stays intact. The rest of 0003 (core lock, snapshot, re-read, atomic write, read back, restore) applies unchanged.
- **No switch while a renewal is due.** Rota refuses a switch, with "Codex is renewing this login, try again in a moment", when the live access token expires within 10 minutes or `last_refresh` is older than 8 days, and a Codex process is running. The watcher saves the renewal when it lands, and the switch then goes through.
- **Renewals.** 0004 applies as written: Rota never renews the live Codex login. It renews an idle account only when that account's access token is about to expire, and not while a Codex session is still on that account. The new tokens go into the vault before anything else. A rejected renewal (`invalid_grant`, `refresh_token_reused`) marks the account as needing a new sign-in.
- **Sign-in.** Following 0005, run `codex -c cli_auth_credentials_store="file" login` with `CODEX_HOME` set to a fresh temp folder. Keep the result only if it has a refresh token and an `account_id`.
- **Supported storage.** Rota supports only file storage. When `config.toml` sets `keyring`, `auto` or `ephemeral`, or Codex is signed in with an API key and no `tokens`, Rota explains why it can't manage the login and changes nothing.
- **Account in use (amends 0008).** The store keeps one map, `active: Tool → account id`, in place of a field per tool. Loading an older `accounts.json` moves `active_id` and `grok_active_id` into the map. Code that splits work by tool uses a `match` on `Tool` with an arm for every tool, never "Grok, otherwise Claude".

## Rejected alternatives

- **Swap the whole `auth.json`.** That would carry `OPENAI_API_KEY` from one account to another and break rule 2.
- **Take only `auth.json.lock`**, the way Grok has one lock. Codex holds `auth.lock` across its whole read, change and write, so writing between its read and its save would race it.
- **Match by email or `chatgpt_user_id`.** The same person can have a personal and a team workspace with different plans and limits. Codex itself keys on `account_id` (rule 6).
- **Support keyring mode in the first version.** It means writing to `Codex Auth`, under a name made from a hash of the home folder path, on three operating systems, and it's rarely used. It can come later with its own ADR.
- **Allow switches during a renewal and recover afterwards.** Once the new refresh token is dropped and the old one is spent, nothing can bring the account back except a new sign-in.
- **Add a `codex_active_id` field.** That's a third copy of the same field and more "is it this tool, otherwise that one" checks. That pattern already sorts every switch that isn't Grok's as Claude's in `switches_for`.

## Consequences

- The CLI, the VS Code extension and the desktop app all follow a switch, but only after they're restarted. Rota's list of sessions on the old account matters more for Codex than for the other tools.
- A switch can be refused for up to a minute while Codex renews. That happens about once every 8 to 10 days.
- People who use keyring storage or an API key can't use Rota for Codex yet.
- Codex can change its file format or locks in any release. Check `AuthDotJson`, `storage.rs` and `storage_commit.rs` whenever we test against a new Codex version. Revisit this ADR if Codex adds account-bound top-level fields, or holds a lock across the renewal network call (the refuse-while-due rule could then go).
