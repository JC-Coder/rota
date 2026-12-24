# 0024. Give the macOS vault a stable signed helper

Status: Accepted · 2026-12-23

Amends [0007](0007-core-shell-ui-layers.md) for desktop wiring and [0009](0009-mac-keychain-through-security-tool.md) for update continuity.

Amended by [0025](0025-one-keychain-item-per-macos-login.md) for the macOS saved login format.

## Context

On macOS, seven prompts followed an update to 0.6.2. The security log showed a partition mismatch for the new executable's code directory hash. Self-signed builds can have the same certificate and different hashes. Each existing Keychain item has its own access list.

## Decision

Ship a hardened, signed universal helper with the macOS app. Reuse its signed bytes across releases. Only this helper opens Rota's saved items in packaged builds. It runs the Rust core's existing KeyringVault with service Rota, including the existing piece format. Claude's live item, agy-auth, development CLI and other platforms keep their current paths.

Use a private, one-request Unix socket. Both ends check the kernel's peer audit token against the expected code identifier and pinned signing certificate before exchanging credentials. The helper can only get, set or delete one saved account. Fail closed on missing helpers, failed verification and protocol errors. Never pass secrets in arguments or logs.

Pin the first release of each helper revision. Subsequent releases must retrieve and verify it or stop. Review and deliberately advance that pin for security fixes, protocol changes or signing key rotation.

## Rejected alternatives

- Rebuilding the helper on every release risks changing its hash.
- A shared vault encryption key introduces a new encrypted file format and recovery procedure.
- Trusting arbitrary callers or a general-purpose command-line tool would expose saved credentials.
- Developer ID signing requires a paid membership.

## Consequences

Existing items may ask for Always Allow once per item when the helper first accesses them. A replacement helper may prompt again. No migration or changes to access lists are needed. Verify the signed helper survives packaging intact and test updates with two distinct callers and a disposable Keychain item. Release and local builds use different certificates.
