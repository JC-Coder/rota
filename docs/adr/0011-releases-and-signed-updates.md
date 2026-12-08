# 0011. Releases from tags, signed updates, `latest.json` written once

Status: Accepted · 2026-12-05 (`latest.json` assembly changed 2026-12-08)

## Context

Rota updates itself, so an update must only ever come from us. The release builds for each platform run in parallel. When tauri-action uploaded `latest.json` from every build, each upload read the file, added its own platforms and wrote it back. Builds finishing close together could overwrite each other's platforms, and users on a dropped platform would never be offered the update.

## Decision

- Pushing a `v*` tag runs [release.yml](../../.github/workflows/release.yml):
  1. Check the tag matches the version in `tauri.conf.json`.
  2. Create a draft release.
  3. Build every platform in parallel.
  4. Publish.
- Update files are signed with a minisign key. The public key is in `tauri.conf.json` and the private key is in the repo's secrets. Rota refuses an update that isn't signed with it. Updater files are only made in CI, through `tauri.release.conf.json`, so local builds need no keys.
- The builds upload their installers and `.sig` files but not `latest.json` (`uploadUpdaterJson: false`). The publish job writes `latest.json` once from the `.sig` files. It adds a plain key for each platform (`linux-x86_64`) and a key per download format (`linux-x86_64-deb`), so each format updates with the right file. If any required key is missing, it stops and leaves the release as a draft.
- Rota checks for updates 10 seconds after it starts and every 6 hours after that, then offers **Restart to update**.

## Consequences

- One signing key protects every install. Losing it means users have to reinstall by hand.
- Adding a platform or download format means updating the release matrix and the publish job's list of keys ([architecture.md](../architecture.md#checklists)).
- The publish job's mapping from file names to keys depends on Tauri's file naming. If a release stops on "Unknown signature", the naming changed.
