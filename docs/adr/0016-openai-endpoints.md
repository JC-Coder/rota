# 0016. Network: add OpenAI's renewal and usage endpoints

Status: Accepted · 2026-12-10

Amends [0010](0010-network-vendor-endpoints-only.md). Everything else in 0010 still holds.

Amended by [0019](0019-codex-banked-resets.md): the two banked-reset addresses.

## Context

Codex support ([0015](0015-codex.md)) needs two connections that 0010 doesn't allow:

- renewing idle accounts' logins, done at `https://auth.openai.com/oauth/token` with the client ID Codex uses
- reading usage, done at `https://chatgpt.com/backend-api/wham/usage` with `Authorization: Bearer <access token>` and `ChatGPT-Account-Id: <account_id>`

The usage endpoint isn't documented. It's the call Codex makes itself, defined in its open-source backend client (`codex-rs/backend-client`). On 2026-12-10 it returned 200 for a Go-plan account, with one 30-day window. Plus and Pro accounts have a 5-hour and a weekly window. The login file names its issuer (`oauth_provenance.issuer`), and Codex lets environment variables override the token URL.

## Decision

- Rota may connect to OpenAI at exactly these two addresses:
  - `https://auth.openai.com/oauth/token`, to renew idle Codex accounts
  - `https://chatgpt.com/backend-api/wham/usage`, for usage
- Both addresses are fixed in Rota's code. Rota never takes a token or usage URL from `auth.json`, `config.toml` or environment variables, so a changed file can't send a refresh token anywhere else.
- Requests identify themselves as `Rota/<version>`, as 0010 requires. If the usage endpoint turns that away, Rota may add the client headers Codex sends, as it already sends Grok's version header, but keeps `Rota/<version>` in the user agent.
- 0010's failure rule applies: when the usage endpoint fails or changes shape, Codex accounts show "Usage unavailable" and switching keeps working.
- SECURITY.md and architecture rule 9 list OpenAI alongside Anthropic, xAI and GitHub.

## Rejected alternatives

- **Use the token URL from the login file**, the way Grok's discovery reads its issuer. OpenAI has one fixed token endpoint, and following the file would let anyone who can edit it collect refresh tokens.
- **Get usage by running `codex` and reading its `/status`.** It's slow, needs a session per account, and would run under the live login, not the idle account being checked.
- **No usage meters for Codex.** Meters and limit warnings are the main reason to have several accounts in Rota at all.
- **Fall back to the `api/codex/usage` path** that some third-party tools use. The Codex client only uses that path when its base URL isn't `chatgpt.com`, and an extra address is one more thing to keep track of.

## Consequences

- Rota now talks to three vendors. Any further OpenAI address needs another ADR.
- The usage endpoint can change without notice. Watching `codex-backend-openapi-models` in `openai/codex` gives early warning, and when it changes only the meters break.
