## Fewer Keychain prompts and local sign-out

- **Mac:** app updates no longer ask for Keychain access again for every saved login. Rota now reads them through a small signed helper that stays the same between updates.
- **Mac:** each saved login is now one Keychain item. Older versions split long logins into several, and macOS asked about each one.
- Removing the account you're using now offers **Remove and sign out**, which also signs that tool out on this computer. **Remove from Rota** still leaves it signed in.
- Switching to a Claude account renews its login first if it has expired. If the renewal fails, your current login stays in place.

**After this update on a Mac**, macOS may ask for permission several times while Rota converts your saved logins. Choose **Always Allow** each time.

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

