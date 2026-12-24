# 0007. Core, shell and UI layers with one typed bridge

Status: Accepted · 2026-11-27

Amended by [0024](0024-stable-macos-keychain-helper.md) for saved logins in macOS release builds.

## Context

Switching logic has to be testable without real accounts or a running app. The UI needs to be designed and reviewed without touching anyone's logins.

## Decision

- **`crates/rota-core`** holds every account decision and has no Tauri dependency. `Rota` is generic over the `Api` and `GrokApi` traits and takes a `Box<dyn Vault>`, so tests swap in `FakeApi`, `FakeGrokApi` and `MemoryVault`. `rota-cli` drives it against scratch folders.
- **`src-tauri`** is a thin shell. It builds the core with the real HTTP clients and `KeyringVault("Rota")`, exposes commands, runs the background loops, and owns windows, the tray, notifications, the shortcut and the updater. Commands turn core errors into strings, and those messages are written to be shown to people as they are.
- **`src`** is the React UI. Only [src/api.ts](../../src/api.ts) imports `@tauri-apps/*`. The `RotaApi` interface has two implementations: the Tauri one, and `src/mock.ts` with sample data for `pnpm dev` in a browser.
- The shell pushes background changes to the UI as events: `accounts-changed`, `live-sync`, `update-available`, `panel-shown` and `open-target`.

## Consequences

- The risky logic is covered by fast tests that never touch a real login.
- The UI can be designed in a browser.
- Adding a command touches five places: core, command, `generate_handler!`, `api.ts` and `mock.ts`. The checklist is in [architecture.md](../architecture.md#checklists).
