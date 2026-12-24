# Contributing to Rota

Thanks for helping out. Rota handles people's logins, so the bar for changes to the switching code is high, but everything else (UI, copy, docs, platform fixes) is easy to jump into.

## Project layout

| Path | What's there |
|---|---|
| `crates/rota-core` | The Rust core: the vault, switching with rollback, usage, sign-in, alerts, app setup checks. No UI. |
| `src-tauri` | The Tauri app: windows, tray, notifications, and the commands the UI calls. |
| `src` | The React UI. `src/mock.ts` provides sample data when it runs outside Tauri. |
| `landing` | The landing page, a small Vite site (`pnpm dev` / `pnpm build` inside `landing`). |
| `docs/architecture.md` | How the parts connect, the rules every change keeps, and checklists for adding a command, setting, tool or platform. |
| `docs/adr` | One record per architecture decision. Write a new one before breaking a rule in `architecture.md`. |
| `docs/design.md` | How Rota works and what was learned testing against real accounts. Read it before changing the core. |

## Bundled Antigravity helper

Tauri runs `pnpm build:helper` before development and packaging. The [build script](scripts/agy-auth/build.mjs) verifies the Go module checksum, applies [the patch](scripts/agy-auth/unified.patch) to a temporary copy and builds target-specific binaries. Only the official agy CLI is required at runtime. To upgrade the helper, review the upstream diff, update the version and checksum together, and refresh [the notices](src-tauri/agy-auth-NOTICES.txt). Check that the bundled helper and `agy login --status` agree before testing Switch and Undo with test accounts.

## Run it

Set up the tools listed under [Install](README.md#install), then:

```sh
pnpm install
pnpm tauri dev
```

This runs against your real Claude Code, Grok Build, Codex and Antigravity logins. To work on the UI without touching any accounts, run the browser version with sample data:

```sh
pnpm dev
```

Then open http://localhost:1420 (main window) or http://localhost:1420/#panel (menu bar panel).

## The CLI

A small CLI exercises the core without the app:

```sh
cargo run -p rota-core --bin rota-cli -- list
cargo run -p rota-core --bin rota-cli -- setup
```

Add `--claude-dir <folder> --data <file> --vault RotaTest` to point it at a scratch folder and a separate vault instead of your real login. Please test switching changes this way first.

## Checks

Run these before opening a pull request:

```sh
cargo test -p rota-core
pnpm build:helper
cargo clippy --workspace -- -D warnings
pnpm build
```

On a Mac, the core tests include Keychain round trips that write and delete their own test items. After running `scripts/mac-signing-cert.sh`, run `scripts/test-mac-keychain.sh` to check two signed caller builds, a long disposable login stored in one item and rejected callers and helpers. The CLI and debug builds still use Keychain directly.

Release builds reuse the signed universal helper from the tag pinned in `scripts/build-mac-keychain.sh`. For an intentional helper update, set that tag to the upcoming release, test both architectures and expect another round of permissions. A missing or invalid pinned helper blocks packaging. Local builds cache the signed helper under `src-tauri/binaries`.

## Pull requests

- Keep each pull request to one change, and say in the description how you tested it (which OS, real accounts or scratch folder).
- Changes to switching, the vault or sign-in need a test in `crates/rota-core/src/tests.rs` that covers the failure case, not just the happy path.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `docs:` and so on).
- UI copy is short and plain. Say what happened and what to do next.

## Releasing

1. Bump the version in `src-tauri/tauri.conf.json`, the root `Cargo.toml` and `package.json`.
2. Commit, then tag and push: `git tag v0.2.0 && git push origin main v0.2.0`.

The [Release workflow](.github/workflows/release.yml) builds the Mac, Windows and Linux installers, signs the update files, and publishes the release. Installed copies of Rota find it within six hours and offer **Restart to update**. The workflow stops if the tag doesn't match the version in `tauri.conf.json`.

## Branding

The icon sources are in [branding/](branding). To regenerate the app icons after changing them:

```sh
rsvg-convert -w 1024 -h 1024 branding/app-icon-full.svg -o /tmp/rota-full.png
rsvg-convert -w 1024 -h 1024 branding/app-icon-mac.svg -o /tmp/rota-mac.png
pnpm tauri icon /tmp/rota-full.png -o /tmp/rota-icons-full
pnpm tauri icon /tmp/rota-mac.png -o /tmp/rota-icons-mac
```

Copy the PNGs and `icon.ico` from `rota-icons-full` and `icon.icns` from `rota-icons-mac` into `src-tauri/icons`. The menu bar icon is `branding/tray-template.svg`, rendered at 36×36 to `src-tauri/icons/tray-template.png`.

## Signing on Windows

Signing is optional when you're the only user: an installer built on your own PC gets no SmartScreen warning, and Windows Credential Manager doesn't ask for permission. To sign it anyway with a local certificate:

1. In PowerShell, create the certificate and copy the thumbprint it prints:

   ```powershell
   $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=Rota Local Signing" -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(10)
   $cert.Thumbprint
   ```

2. Create `src-tauri/tauri.windows.conf.json` (git ignores it, since the thumbprint is per machine):

   ```json
   { "bundle": { "windows": { "certificateThumbprint": "PASTE-THUMBPRINT", "digestAlgorithm": "sha256" } } }
   ```

3. Run `pnpm tauri build` again. Tauri signs the app and installers with `signtool`, which comes with the Windows SDK in the Visual Studio Build Tools.
