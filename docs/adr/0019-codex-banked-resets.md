# 0019. Codex: show banked resets, use one only when asked

Status: Accepted · 2026-12-14

Amends [0016](0016-openai-endpoints.md). Everything else in 0016 still holds.

## Context

ChatGPT accounts can bank Codex resets. Each one puts the 5-hour, weekly or monthly limit back to 100% once, and they expire. OpenAI's help page ("How resets work in Codex") says a reset only works when a covered window has less than 80% left, so at least one of those meters must be more than 20% used.

Codex itself reads and spends them through its open-source backend client (`codex-rs/backend-client/src/client/rate_limit_resets.rs` and `types.rs`), with the same bearer token and `ChatGPT-Account-Id` header as the usage call:

- `wham/usage` already carries `rate_limit_reset_credits.available_count`.
- `GET https://chatgpt.com/backend-api/wham/rate-limit-reset-credits` lists each credit: `id`, `reset_type`, `status` (`available`, `redeeming`, `redeemed`), `granted_at`, `expires_at`, `title` and `description`, plus `available_count`.
- `POST https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume` spends one. The JSON body has `redeem_request_id`, an idempotency key, and an optional `credit_id`. The reply has `code` (`reset`, `nothing_to_reset`, `no_credit`, `already_redeemed`) and `windows_reset`.

On 2026-12-14 a read-only check against a real Plus account returned 200 for both GETs, in that shape, with a few extra fields (`applicable_available_count`, `total_earned_count`, `is_supported_by_plan`). `expires_at` was set, in RFC 3339 with microseconds. The POST was not called.

None of these endpoints is documented.

## Decision

- Rota may connect to OpenAI at two more fixed addresses, alongside 0016's two:
  - `https://chatgpt.com/backend-api/wham/rate-limit-reset-credits` (GET), for when each banked reset expires
  - `https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume` (POST), to use one
- Both are fixed in code, like 0016's, and use the same token rules as the usage call: the live account's access token is never renewed (0004), and an idle account is renewed only under 0017's rules.
- **Showing resets.** The count comes from `wham/usage`. Only when it's above zero does Rota call the list, for the expiry dates of `available` credits. If the list fails, Rota keeps the count and the usage check still succeeds (0010's failure rule). Unknown fields and statuses are ignored.
- **Using one.** Only from an explicit button in an account's details, shown when a reset is available and a 5-hour, weekly or monthly meter is more than 20% used. A second press confirms, and says it can't be undone. The button is disabled while the request runs. Rota never uses a reset on its own: no automatic use, no use from the tray, no retry.
- Each press sends exactly one request with a fresh UUID v4 as `redeem_request_id` and no `credit_id`, so OpenAI picks which reset to spend. Rota then checks usage again, even if the request failed, since it may have gone through.
- The reply's code becomes a plain message: "Limits back to 100%", "Nothing to reset yet", "No resets left" or "That reset was already used". Errors carry only the HTTP status, never the body or a token.

## Rejected alternatives

- **Use a reset automatically when a limit runs out.** A reset can't be given back, and the person may want to save it for a busier day.
- **Pick the credit that expires first and send its `credit_id`.** Codex lets the server pick, and a stale list could name a credit that's already gone.
- **Show the count only and skip the list.** Expiry is what tells someone to use a reset before it's lost. The list is only called when there's something to show.

## Consequences

- Rota now talks to four OpenAI addresses. Any further one needs another ADR.
- These endpoints can change or disappear without notice. When they do, resets stop showing or the button fails with a message, and meters and switching keep working. Check `rate_limit_resets.rs` and `types.rs` in `openai/codex` whenever we test against a new Codex version.
- Pressing the button spends something the person can't get back. That's why it takes two clicks and is covered by tests that use a fake API, never a real account.
