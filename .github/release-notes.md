## Antigravity accounts

Install the [official Antigravity CLI](https://antigravity.google/docs/install/?tab=cli), then choose **Add account → Antigravity**. Save your current login or sign in with Google. Switch between saved accounts, undo a switch and check usage by model.

Rota includes a patched agy-auth helper for unified credentials. The helper manages local snapshots, a file mirror of the live login and Google quota requests. [Read the storage details](https://github.com/JC-Coder/rota/blob/main/SECURITY.md) before adding an account.

## Download

| System | File |
|---|---|
| macOS 11+ (Apple silicon and Intel) | `Rota_<version>_universal.dmg` |
| Windows 10 and 11 | `Rota_<version>_x64-setup.exe` |
| Linux (`x86_64`) | `Rota_<version>_amd64.AppImage`, `Rota_<version>_amd64.deb`, or `Rota-<version>-1.x86_64.rpm` |
| Linux (`arm64`) | `Rota_<version>_aarch64.AppImage`, `Rota_<version>_arm64.deb`, or `Rota-<version>-1.aarch64.rpm` |

Rota updates itself after this: when a new version is out, it shows **Restart to update**.

**First launch on a Mac.** Rota is signed, but not notarised by Apple yet, so macOS blocks the first launch with "Apple could not verify Rota". Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You only need to do this once. Or, in Terminal: `xattr -dr com.apple.quarantine /Applications/Rota.app`

**First launch on Windows.** SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.

**First launch on Linux.** For the `.AppImage`, run `chmod +x Rota_*.AppImage` before launching. For Claude Code, Grok Build and Codex, Rota stores saved logins in your desktop's Secret Service keyring (GNOME Keyring or KWallet).

