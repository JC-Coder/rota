# 0025. Store each saved macOS login in one Keychain item

Status: Accepted · 2026-12-23

Amends [0002](0002-saved-logins-in-os-credential-store.md) and [0024](0024-stable-macos-keychain-helper.md) for the macOS saved login format.

## Context

The Windows size limit led Rota to split long logins on every platform. macOS grants access per item. The first signed helper requested 20 approvals on one installation.

## Decision

On macOS, store each complete login under the existing Rota account key. When reading an older split login, read every piece before replacing the manifest. Verify the complete value in Keychain before removing the old pieces. A missing piece must leave the original entries intact. Keep the signed helper, Claude's live login handling and the existing Windows and Linux formats unchanged.

## Rejected alternatives

- Keeping the Windows split format on macOS multiplies approvals.
- Combining all accounts in one item couples their updates and recovery.
- A separate encrypted file would require another storage and key recovery scheme.

## Consequences

Existing pieces may still need individual approvals during the first conversion. Changing this helper changes its code hash. Future updates can reuse the new helper. A failed cleanup may leave redundant pieces, but the verified login remains available. Removing the account deletes them. Reads and saves of one account take turns, so a conversion can't overwrite a login renewed in the meantime. An oversized write must fail without falling back to a file.
