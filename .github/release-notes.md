## Download

| System | File |
|---|---|
| macOS 11+ (Apple silicon and Intel) | `Rota_<version>_universal.dmg` |
| Windows 10 and 11 | `Rota_<version>_x64-setup.exe` |

Rota updates itself after this: when a new version is out, it shows **Restart to update**.

**First launch on a Mac.** Rota is signed, but not notarised by Apple yet, so macOS blocks the first launch with "Apple could not verify Rota". Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You only need to do this once. Or, in Terminal: `xattr -dr com.apple.quarantine /Applications/Rota.app`

**First launch on Windows.** SmartScreen may say "Windows protected your PC". Click **More info → Run anyway**.

