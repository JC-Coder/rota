## Switching fix

- Removing the account you're using no longer blocks switching to another one.
- A Claude login that was signed out or can't be renewed no longer blocks switching or replaces a saved login.

If you removed an account before this version and switching is still blocked, add that account again and switch. You can then remove it.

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

