# Architecture decisions

Each file here records one decision that shapes Rota: what we chose, why, and what it costs. The rules these decisions add up to are in [architecture.md](../architecture.md).

ADRs 0001–0011 were written on 2026-12-08 from decisions already made and recorded in [design.md](../design.md). They carry the date each decision was originally made.

## Adding one

1. Copy [template.md](template.md) to the next number, for example `0015-short-title.md`.
2. Write it before or with the change, not after.
3. Don't rewrite an accepted ADR to change the decision. Write a new one, and set the old one's status to `Superseded by NNNN`.
4. Add it to the table below.

Write one when a change would break a rule in [architecture.md](../architecture.md), adds a platform, tool or outside service, changes how logins are stored or written, or would be hard to undo.

## Index

| # | Decision | Status |
|---|---|---|
| [0001](0001-one-shared-folder-swap-only-the-login.md) | One shared folder; swap only the login | Accepted |
| [0002](0002-saved-logins-in-os-credential-store.md) | Saved logins live in the OS credential store and never reach the UI | Accepted |
| [0003](0003-live-writes-locked-atomic-verified.md) | Live writes are locked, atomic, verified and rolled back | Accepted |
| [0004](0004-never-renew-the-live-login.md) | Never renew the live login; save every renewal first | Accepted |
| [0005](0005-sign-in-in-a-throwaway-folder.md) | Sign-in runs in a throwaway folder | Accepted |
| [0006](0006-watch-the-live-login.md) | Watch the live login and undo stale switch-backs | Accepted |
| [0007](0007-core-shell-ui-layers.md) | Core, shell and UI layers with one typed bridge | Accepted |
| [0008](0008-tools-side-by-side.md) | Tools side by side, one account in use per tool | Accepted |
| [0009](0009-mac-keychain-through-security-tool.md) | On a Mac, Claude Code's Keychain item goes through `security` | Accepted |
| [0010](0010-network-vendor-endpoints-only.md) | Network: vendor endpoints only, OS certificate store | Accepted |
| [0011](0011-releases-and-signed-updates.md) | Releases from tags, signed updates, `latest.json` written once | Accepted |
| [0012](0012-linux-support.md) | Linux support | Accepted |
| [0013](0013-no-tray-panel-on-linux.md) | No tray panel on Linux | Accepted |
| [0014](0014-no-global-shortcut-on-wayland.md) | No global shortcut on Wayland | Accepted |
| [0015](0015-codex.md) | Codex: swap `tokens` in `auth.json`, follow Codex's two locks | Accepted |
| [0016](0016-openai-endpoints.md) | Network: add OpenAI's renewal and usage endpoints | Accepted |
| [0017](0017-codex-login-identity-and-renewal-window.md) | Codex: an account is a login; refuse switches only around expiry | Accepted |
| [0018](0018-offer-to-turn-off-claude-account-dialog.md) | Offer to turn off Claude Code's "another account" check | Accepted |
| [0019](0019-codex-banked-resets.md) | Codex: show banked resets, use one only when asked | Accepted |
| [0020](0020-antigravity.md) | Antigravity sign-in and usage through agy | Superseded by 0021 |
| [0021](0021-antigravity-helper.md) | Switch saved Antigravity sessions through agy-auth | Accepted |
| [0022](0022-bundled-antigravity-helper.md) | Bundle the Antigravity account helper | Accepted |
| [0023](0023-switch-away-from-removed-accounts.md) | A switch may replace the login of a removed account | Accepted |
| [0024](0024-stable-macos-keychain-helper.md) | Stable signed macOS Keychain helper | Accepted |
| [0025](0025-one-keychain-item-per-macos-login.md) | One Keychain item per saved macOS login | Accepted |
| [0026](0026-optional-local-sign-out.md) | Optional local sign-out when removing the active account | Accepted |
