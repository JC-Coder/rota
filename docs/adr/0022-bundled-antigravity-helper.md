# 0022. Bundle the Antigravity account helper

Status: Accepted · 2026-12-15

Amends [0021](0021-antigravity-helper.md) for helper distribution only.

## Context

The published agy-auth 0.5.3 cannot see the unified Keychain account used by agy 1.5.30 on macOS. Depending on a separate installation makes switching depend on the user's PATH and the upstream release schedule.

## Decision

Build a pinned, checksum-verified agy-auth with a reviewed local patch and distribute it as a Tauri sidecar. Run only the copy beside Rota. The user installs the official agy CLI. The helper retains ownership of snapshots, Google credentials and quota requests. Rota verifies the active identity and never rotates accounts automatically.

## Rejected alternatives

- A separately installed fork can drift from the version Rota tested.
- Moving credential handling into Rota duplicates sensitive code and changes the trust boundary.

## Consequences

Rota must maintain the patch, licence notices and platform builds. Replace the patch when a compatible upstream version passes the same checks. Updates ship with Rota.
