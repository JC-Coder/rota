# Rota: design notes

Status: in daily use on Mac and Windows · 2026-11-27

## 1. What we're building

Rota is a desktop app for Windows and Mac, built with Tauri (a Rust core with a web UI). It lets one person keep several Claude accounts and switch between them with one click. History, skills, plugins, settings and tool connections stay shared across all of them. Only the Claude login changes.

The switch has to apply everywhere Claude Code runs: the CLI, the VS Code extension, T3 Code and any other app built on Claude Code. Nobody should have to configure each app separately.

For each account, the app also shows:
- how much usage is left (5-hour window, weekly, per-model weekly, extra usage) and when each limit resets
- which email, plan and organization it belongs to
- how long the login has left before it needs signing in again

Out of scope: the Claude chat app, claude.ai, and tools without a shared login folder. Grok Build was added on 2026-12-05, Codex on 2026-12-11 and Antigravity on 2026-12-15 (see the last sections).

## 2. The core idea: one shared folder, swap only the login

Today each account has its own folder (`.claude-acc-work`, `.claude-acc-personal`), linked back to the main one by hand. Every app has to be told which folder to use. T3 Code knows, so it works there. VS Code didn't, so it showed a login screen.

The new model:

- Every app uses the default folder (`~/.claude` and `~/.claude.json`). No app needs special setup.
- The app keeps each account's login in its own slot in a secure vault.
- Switching swaps only the Claude login inside the default folder. Everything else stays put.

On Windows, the swap touches just two things:

| Where | What we swap | What we never touch |
|---|---|---|
| `~/.claude/.credentials.json` | the `claudeAiOauth` block (the Claude login) | the `mcpOAuth` block (Slack, GitHub, Notion and other tool logins) |
| `~/.claude.json` | the `oauthAccount` block (email, org, plan) plus a few cached per-account values such as `cachedUsageUtilization` | projects, settings, history, onboarding and everything else |

On Mac, Claude Code keeps the login in Keychain instead of `.credentials.json`. The app swaps the Keychain entry instead. Everything else works the same.

One exception to "settings": only when the person presses Fix on the setup check, Rota writes `env.CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG` to `~/.claude/settings.json`, keeping a backup ([0018](adr/0018-offer-to-turn-off-claude-account-dialog.md)).

## 3. What we learned by testing (2026-11-27)

These are tested facts, not guesses. They shape the design.

1. **On Windows, Claude Code stores the login in a plain text file.** It doesn't use Windows Credential Manager. So our app shouldn't store saved logins in plain files either.
2. **The login file also holds the tool logins** (Slack, GitHub, and so on). We swap only the Claude part, so tool connections stay shared.
3. **A login has two keys.** The short key lasts about 8 hours. The long key (the "refresh key") lasts about 30 days.
4. **Claude Code refreshes only the account in use, and only while it's running.** An idle account just waits. That's fine, because its long key brings it back to life when you switch to it.
5. **We can refresh an idle account ourselves.** I tested this on the idle `personal` account and it worked. The account still worked afterwards.
6. **Every refresh hands back a new long key and replaces the old one.** So whoever refreshes must save the new key right away, or the account gets logged out.
7. **Refreshing never extends the 30-day limit.** The long key's expiry date didn't move. So every account needs a real sign-in about once a month. A background keep-alive job wouldn't help, so we won't build one. We'll warn you early instead.
8. **Anthropic's login server blocks some generic program names.** The app sends its own name, which works.

## 4. How it works, screen by screen

### 4.1 First launch

1. The app checks that Claude Code is installed. If it isn't, it shows a friendly screen with install steps and a "Check again" button.
2. It looks for logins that already exist:
   - the default folder (`~/.claude`)
   - old per-account folders (`~/.claude-acc-*`)
3. It shows what it found: "Found 2 Claude accounts: work@…, personal@…. Import them?" Each one gets a suggested name, and you can rename them.
4. It checks for things that would stop the switch from reaching every app, and offers to fix each one:
   - a `CLAUDE_CONFIG_DIR` user environment variable
   - VS Code's `claudeCode.environmentVariables` setting pointing at an account folder (we added one for `work` earlier)
   - T3 Code providers pointing at per-account folders
5. You pick the starting active account, and you land on the home screen.

Old per-account folders are never deleted automatically. History already lives in the main folder through the links, so nothing is lost. A "Clean up old folders" option comes later and asks before doing anything.

### 4.2 Home screen

A clean list of account cards. The active account sits at the top with a soft highlight.

Each card shows:
- **Name and colour** you chose (for example "Work", teal), with a small avatar
- **Email and plan** (for example "Max 20x", with the org name if there is one)
- **Usage bars:** 5-hour and weekly, each with "resets in 2h 14m"
- **Login health:** a small dot. Green means fine, amber means it expires within 5 days, red means expired or needs a re-link.
- **Action:** "Switch" on inactive cards, "Active" on the current one

Clicking "Switch" swaps the account straight away, with no extra dialog. A toast says "Switched to Work. Running sessions will pick it up when restarted." and offers an "Undo" button for a few seconds.

A suggestion line sits at the top when useful, for example: "Work is at 92% of its 5-hour limit. Personal has 70% left. Switch?"

### 4.3 Adding an account (and keeping logins separate)

This is the most important flow. A login must land in exactly the account you clicked, and never mix with another.

1. Click **Add account**. A sheet slides in. You enter a name, pick a colour and optionally type the email.
2. Click **Sign in with Claude**.
3. Behind the scenes, the app creates a fresh, empty temporary folder that belongs to this one sign-in. It runs Claude Code's own login there: `claude auth login --claudeai --email <email>`, with `CLAUDE_CONFIG_DIR` pointing at the temporary folder. Your browser opens on Claude's sign-in page with the email already filled in.
4. The sheet shows a calm waiting state ("Finish signing in in your browser…") with a Cancel button.
5. When the sign-in finishes, the app reads the new login from the temporary folder and runs the checks below.
6. It saves the login into **this account's vault slot only**, then deletes the temporary folder.
7. The card appears with its email, plan and usage.

The checks in step 5:
- **Wrong account:** if you're re-linking an existing account and signed in as a different person, it stops with "You signed in as joe@…, but this account is sam@…. Try again." Nothing is saved.
- **Duplicate:** if that Claude account is already in the app under another name, it says so and offers to open it instead.

Why this keeps things separate:
- Each sign-in runs in its own empty folder, so it can't overwrite the live login or another account's login.
- Logins are matched by Anthropic's account ID, not by name or email text.
- The live default folder is only touched by a switch, or by re-linking the account that's currently active.

**Re-link** (when a login expires) uses the same flow from the account's card or detail page, with the email already filled in.

### 4.4 Switching (what happens under the hood)

When you click Switch from account A to account B:

1. The app takes a short lock so two switches can't overlap.
2. It reads the live login and confirms it belongs to A by checking the account ID.
3. It saves A's latest login back into A's vault slot. Claude Code may have refreshed it since we last looked, and saving it is what stops A from getting logged out later.
4. It writes B's login into the live file, keeping the tool logins untouched.
5. It updates `oauthAccount` and the per-account cached values in `~/.claude.json`.
6. It writes both files safely: write a new file, then replace the old one in a single step, so a crash can't leave half a file.
7. It reads both files back to confirm.

If any step fails, it puts A back exactly as it was and shows a clear error.

### 4.5 Running sessions after a switch

Sessions that are already open keep the old account in memory until they restart. There are two risks:

- A session still on account A refreshes A's login and writes it into the live file, which silently switches you back to A.
- A's newest long key then exists only in that file, and our vault copy is now out of date.

The fix is a watcher. The app watches the live login file all the time. When it changes, the app asks Anthropic whose login it is (one small call to the profile endpoint).
- If it's the active account (a normal Claude Code refresh), the app saves the new keys to that account's slot.
- If it's another account (an old session refreshing), the app saves those keys to that account's slot so they aren't lost, puts the active account back, and shows: "A session still running as Work tried to switch back. Restart it to use Personal."

After every switch, the app also shows how many Claude Code processes are running and suggests restarting them. In VS Code, "Developer: Reload Window" is enough.

### 4.6 Account detail

Clicking a card (not its Switch button) opens a side panel with:
- full usage: 5-hour, weekly, Opus weekly, Sonnet weekly and extra usage, each with its reset time
- account info: email, org, role, plan and account ID (copyable)
- login: "Signed in Nov 22 · needs a new sign-in by Dec 22"
- actions: Re-link, Rename, Change colour, Remove

Remove deletes the vault slot and the app's notes about the account. It never logs the account out on Anthropic's side.

### 4.7 Tray / menu bar

A tray icon on Windows and a menu bar icon on Mac. Clicking it opens a small popover:
- all accounts, each with a mini usage bar
- one click to switch
- "Open app" and "Quit"

Most days you'll use this instead of the full window. There's an optional global shortcut to open it.

### 4.8 Notifications

All of these can be turned off in Settings.
- Usage: "Work is at 80% of its 5-hour limit" (threshold adjustable)
- Limit hit: "Work hit its limit. Personal has 70% left. Switch?" with a Switch button
- Login expiring: 5 days, then 1 day before, with a Re-link button
- Login expired or rejected: a Re-link button

### 4.9 Settings

- start at login, start minimised to the tray
- how often to check usage (default 5 minutes while the window is open, 15 in the background)
- notification thresholds
- theme: system, light or dark
- Claude Code location (detected automatically, can be overridden)
- "Fix app setup" re-runs the checks from first launch (environment variable, VS Code and T3 Code)

## 5. Usage and login refresh

- **Usage** comes from the same endpoint Claude Code's `/usage` uses: `GET https://api.anthropic.com/api/oauth/usage` with the account's short key. It returns usage percentages and reset times for each window. It isn't documented. If it changes or fails, the app shows "Usage unavailable" and switching keeps working.
- **Active account:** we read its short key from the live file. We **never refresh it ourselves.** Claude Code owns it, and refreshing would replace the long key a running session depends on. If the short key has expired, we show the last known numbers and let Claude Code renew it.
- **Idle accounts:** to show their usage, we refresh them ourselves when their short key has expired. Testing proved this is safe. The new keys are saved to the vault before anything else happens.
- Checks are spread out, and we back off if Anthropic slows us down.

## 6. Where things are stored

| What | Where | Why |
|---|---|---|
| Saved logins (one slot per account) | Windows Credential Manager / Mac Keychain | encrypted by the OS and tied to your user account |
| Account notes: name, colour, email, plan, account ID, expiry dates, last usage | `%APPDATA%\Rota\accounts.json` / `~/Library/Application Support/Rota/accounts.json` | not secret, fast to read |
| Live login | Claude Code's own location (`.credentials.json` on Windows, Keychain on Mac) | that's where every app reads it |

Windows Credential Manager holds up to about 2.5 KB per entry. A Claude login block is well under that, but we'll check this in the first spike.

Logins never reach the UI. The Rust core does all reading, writing and network calls, and the UI only sees names, emails, percentages and dates. Logs hide anything that looks like a key.

## 7. Design direction

The goal is an app that feels calm, quick and polished, not a settings panel.

- **Look:** native-feeling surfaces (Mica on Windows 11, vibrancy on Mac), soft depth and plenty of space. Light and dark themes follow the system. Each account's colour shows up subtly on its avatar, usage bars and active highlight.
- **Type:** one clean sans-serif, with numbers that line up (tabular figures) so usage doesn't jump around.
- **Motion:** short, smooth transitions of 150–250 ms. The active card glides to the top on switch. Usage bars fill in smoothly. Sheets slide in and out. Everything respects the system "reduce motion" setting.
- **Speed:** switching feels instant, with the toast and undo showing in under 200 ms. Loading uses skeletons, never blank screens or spinners on the home screen.
- **Clarity:** plain words ("needs a new sign-in by Dec 22", not "refresh token expiry"). Errors say what happened and what to do next.
- **Keyboard:** number keys 1–9 switch accounts, `N` adds an account, and everything can be reached by Tab.
- **Small details:** a usage ring in the tray icon for the active account, the account colour in the window title, and a short empty state for "No accounts yet".

Before building screens, I'll make a clickable design mock of the home screen, the add-account sheet and the tray popover for review.

## 8. Tech choices

- **Shell:** Tauri 2. Small installers and native windows on both platforms.
- **Rust core:**
  - `vault`: the OS secure store (the `keyring` crate)
  - `live`: reads and writes Claude Code's files and the Mac Keychain entry, with safe writes and rollback
  - `watcher`: watches the live login file (the `notify` crate)
  - `anthropic`: refresh, usage and profile calls (`reqwest`)
  - `login`: runs `claude auth login` in a temporary folder and collects the result
  - `accounts`: account notes and matching by account ID
  - `scheduler`: usage checks and expiry reminders
- **UI:** React + TypeScript, Tailwind, Radix for accessible menus and dialogs, Motion for animation.
- **Packaging:** a signed Windows installer (MSI/NSIS) and a signed, notarised Mac build, with auto-update through Tauri's updater.

## 9. Build plan

Each step ends with a check that has to pass before moving on.

**Step 0: spikes to confirm the unknowns (first)**
- `claude auth login` with a temporary `CLAUDE_CONFIG_DIR` works when another program starts it. Check: a login lands in the temporary folder and nowhere else.
- Exactly which `~/.claude.json` values are tied to an account. Check: after a manual swap, `/status` and `/usage` in the CLI and VS Code show the new account correctly.
- What a running session does after a switch. Check: watch the live file while an old session refreshes, and confirm the watcher catches it.
- Whether Claude Code revokes the login of the account you're leaving. The claude-swap project warns that it can. Check: switch A → B → A, wait for A's short key to expire, and confirm A still refreshes.
- The Mac Keychain entry name and format. Check: on a Mac, swap the entry and `claude auth status` shows the new account.
- Usage endpoint calls for an idle account after we refresh it. Check: numbers match `/usage` in the CLI.

**Step 1: Rust core with a small test command line**
- Vault, safe switch with rollback, and the watcher.
- Check: switch back and forth 50 times between two real accounts with a Claude Code session running, with no lost logins and no mixed accounts.

**Step 2: sign-in flow**
- Add account and re-link, with the wrong-account and duplicate checks.
- Check: sign in to account B while A is live; A stays live and untouched, and B lands only in B's slot.

**Step 3: UI**
- First launch, home, add-account sheet, detail panel, tray and settings, built from the approved mock.
- Check: every flow works by keyboard and in light and dark themes.

**Step 4: usage and notifications**
- Check: the app's numbers match `/usage` for every account, and notifications fire at the set thresholds.

**Step 5: moving over from the current setup**
- Import the existing accounts and fix the VS Code and T3 Code settings.
- Check: the CLI, VS Code and T3 Code all follow a switch with no per-app setup.

**Step 6: Mac and packaging**
- Check: signed installers install, run and auto-update on a clean Windows 11 machine and a clean Mac.

## 10. Risks and how we handle them

| Risk | What we do |
|---|---|
| Anthropic changes the login file, endpoints or Keychain format | Version checks on start-up. Usage fails gracefully. Switching only touches the few fields we know. Re-test on each Claude Code update. |
| An old session switches you back by refreshing | The watcher catches it, saves the keys to the right slot and restores the active account (section 4.5) |
| A crash during a switch | Safe writes and rollback, plus a "repair" check on start-up |
| Logins expire about every 30 days | Early warnings and a one-click re-link |
| Two apps writing `~/.claude.json` at once (Claude Code writes it often) | Re-read just before writing, change only our fields, and replace the file in one step |
| Saved logins leaking | OS-encrypted vault, keys never reach the UI, and logs hide them |
| Terms of use | The app manages your own accounts on your own machine. It never shares or pools accounts between people. |

## 11. Later, not now

- running two accounts side by side, for example a per-window account in VS Code (this needs the old folder-per-account mode as an option)
- usage history charts
- a CLI companion: `rota-cli switch work`

## 12. Progress (2026-11-27)

Done:
- **Rust core** (`crates/rota-core`): vault (Credential Manager / Keychain), safe switch with rollback, the watcher logic (`sync_live`), usage, sign-in in a temporary folder, and import from the old per-account folders. 17 tests cover the risky paths: tool logins kept, renewed logins saved before a switch, unknown logins never overwritten, an old session switching back gets undone, the live account is never renewed by Rota, and wrong-account re-links are refused.
- **Real-account check on Windows**, run against a scratch folder so no app was disturbed. Both accounts imported. 50 switches back and forth with no failures, about 130 ms each. After every switch, `claude auth status` showed the right account, and usage came back for both.
- **Desktop app** (`src-tauri` + `src`): home screen, add-account sheet, rename/remove/sign-in-again, tray menu with quick switch, file watcher, a usage check every 5 minutes, close-to-tray, and a single running copy. `pnpm dev` runs the UI with sample data for design review.

Learned along the way:
- Anthropic's API failed certificate checks with Rust's built-in certificate list on this machine (an antivirus or proxy re-signs HTTPS). Rota now uses the OS certificate store.
- `claude auth login` started by another program opens the browser and also prints a paste-a-code link as a fallback. A full sign-in from Rota still needs to be tried by hand.
- Usage comes back as a `limits` list (session, weekly, per-model) with percentages and reset times, which maps straight onto the meters.

Still open from Step 0:
- What a running Claude session does after a switch, and whether Claude Code revokes the outgoing login.
- ~~Running the Mac build on a real Mac~~ (done, see "Mac" below).

Update later the same day:
- **Real sign-in works.** A second account was added through Rota with a normal browser sign-in, and no code had to be pasted. The login landed only in its own vault slot. T3 Code's folder for that account wasn't touched.
- **Real switch works.** After switching in Rota, `claude auth status` with no `CLAUDE_CONFIG_DIR` shows the new account from `~/.claude`.
- **Mac support written.** I read Claude Code's own code to find its Mac format. The login is a Keychain generic password with service `Claude Code-credentials` (plus `-<first 8 hex of sha256(dir)>` for a custom folder) and, as testing on a real Mac later showed, account `$USER` (falling back to `claude-code-user` only when the user name can't be read or has unusual characters). Large values are split into `<account>#m` (manifest) and `#0..n` (base64 pieces). Rota reads both forms and writes the single-item form. Sign-in sets `CLAUDE_SECURESTORAGE_CONFIG_DIR` so the temporary Keychain item's name is predictable, then deletes it. On Mac the watcher polls Keychain every 15 seconds. The core compiles for Mac. The desktop app needs a Mac (or a macOS CI runner) to build. Expect Keychain "allow access" prompts the first time.
- **App setup checks** (Step 5). Rota finds what stops an app following switches:
  - a saved `CLAUDE_CONFIG_DIR` user variable
  - the VS Code, Cursor or Windsurf `claudeCode.environmentVariables` setting (fixable in one click: comments and formatting are kept, and a backup is saved)
  - T3 Code per-account providers (explained, not edited)
- **Logins found on this computer now get a fresh sign-in** with the email already filled in, instead of copying tokens. This keeps the old folders (still used by T3 Code) independent, so neither copy can log the other out.
- Claude Code also has code to keep the login in Windows Credential Manager. This machine still uses the file. If that changes, the Keychain-style backend can be pointed at it.

### Mac (2026-11-27)

- **Tested on a real Mac.** The first run found that Claude Code files its Keychain item under the Mac user name, not `claude-code-user`. Rota now picks the account name the same way Claude Code does. Checked against Claude Code itself: `claude auth status` sees what Rota writes, and real sign-in, import and switch work in the app.
- **No more Keychain prompts for Claude Code's item.** Rota reads and writes it through the `security` tool, as Claude Code does. That item already trusts the tool, so Rota never adds itself to its access list. Writes go in on stdin so the login never shows in the process list. Rota's own saved logins stay in its own Keychain items, which only Rota can read.
- **Current login imports in one click.** The login Claude Code is using now is added without a browser sign-in and marked active. Rota saves every renewal of the live login, so its copy stays current. Logins in other folders still get a fresh sign-in.
- **Signed local build.** `scripts/mac-signing-cert.sh` creates a self-signed "Rota Local Signing" certificate; `tauri.macos.conf.json` signs with it. Every build keeps the same identity (`identifier "com.jccoder.rota" and certificate leaf = H"..."`), so "Always Allow" sticks. Notarisation and a Developer ID come later, only when someone else needs to install it.
- **Ready for daily use.** App ID `com.jccoder.rota`, its own icon (built from the two-arc mark in the header, sources in `branding/`), a monochrome menu bar icon on Mac, the Dock icon only while the window is open, and a "Start Rota when you log in" switch (it starts hidden in the menu bar).
- 25 core tests, including a Mac-only one that stores a login exactly as Claude Code does and checks Rota reads, updates and deletes it without a prompt.

Next:
- Windows: build the installer; signing is optional for one person (steps in the README).
- Move fully onto Rota: remove T3 Code's per-account providers and any `CLAUDE_CONFIG_DIR` pins.
- Still open from Step 0: what a running session does after a switch, and whether Claude Code revokes the outgoing login. Daily use will answer both.
- Auto-update: done (2026-12-05), see below.

### Daily-use features (2026-11-27)

- **Notifications.** For the account in use: a warning past a chosen share of a limit (80% by default) and a notice when a limit is reached, naming the idle account with the most room. For every account: 5 days and 1 day before its login runs out, and when it has. The rules live in `rota-core/src/alerts.rs`. Each alert's key names the account, the limit and that limit's window (or the login's expiry), and `notified.json` remembers sent keys, so nothing repeats after a restart. Usage older than an hour never triggers a warning. Clicking a notification opens Rota.
- **Settings screen** (`settings.json`): start at login, theme (system, light or dark, applied to the window as well as the page), how often to check usage, the three notification types with their threshold, a test notification, a recorded global shortcut, hide account details, plus the existing app setup and found-logins sections.
- **Account detail panel.** Click any account for every limit grouped by session and weekly, extra usage on or off, email, organization, plan, a copyable account ID, login dates, and Switch, Sign in again, Rename and Remove.
- **"Claude Code isn't installed" screen** with copyable install commands for the platform and Check again; with accounts already added it's a banner instead. Rota also asks the login shell where `claude` is, so npm and nvm installs are found when Rota is opened from the Dock.
- **Global shortcut** shows Rota, or hides it if it's already in front. Off until you record one.
- **Hide details** (the eye button) masks account names and emails in the window, the tray menu and notifications, for screen sharing.

### Menu bar panel and cleanup (2026-11-27)

- **Menu bar panel.** Clicking the menu bar icon (or the Windows tray icon) now opens a small panel instead of the main window. It shows the account in use with its session and weekly meters and reset times, the other accounts with mini meters and a Switch button (1–9 work too), and one line with whatever matters most right now: sessions still on the old account, a better account to switch to, a used-up session, a login that needs a new sign-in, or else which account has the most room. Its footer has the last usage check (click to check again), Settings, Quit and Open Rota. It hangs below the icon on a Mac and above it on Windows, sizes itself to its content, and closes when you click away or press Esc. Right-click still shows the plain menu.
- **Sessions still on the old account.** Rota now records each switch (the last 20, in `accounts.json`) and lists running Claude Code processes with `sysinfo` (`rota-core/src/sessions.rs`). A session uses whichever account was live when it started, so any session that started on a different account than the one in use is counted, along with the app it runs in (VS Code, T3 Code, Terminal and so on). Sessions with their own `CLAUDE_CONFIG_DIR` are left out, since they never follow switches. The switch message gives the count, and a line under the account in use names the old account and the apps until those sessions are restarted (or you hide it). Checked on this Mac: it found all six running sessions in VS Code and T3 Code in about 25 ms.
- **Clean up old folders.** Settings lists each `~/.claude-acc-*` folder (`rota-core/src/folders.rs`). One can go to the Trash (Recycle Bin on Windows) only when its account is in Rota and nothing uses it: no `CLAUDE_CONFIG_DIR`, no VS Code-style setting, no T3 Code provider (even a turned-off one) and no running session. Rota checks again just before moving it. On a Mac it uses the system's own move to Trash, so there's no prompt to control Finder, and it also deletes that folder's Keychain item. Nothing is ever deleted outright.
- **Native look.** The main window and the panel use the system's translucent background: vibrancy on a Mac (sidebar material for the window, popover for the panel) and Mica on Windows 11. The page lets it show through only when the effect actually turned on, so Windows 10 keeps the solid background. This needs Tauri's `macOSPrivateApi`, which only matters for the App Store.

### Grok Build (2026-12-05)

Grok Build is open source (github.com/xai-org/grok-build), so its login handling was read from the code rather than guessed. It fits Rota's model well: one home folder, one login file, standard OAuth renewals.

- **Where the login lives.** `~/.grok/auth.json` (or `$GROK_HOME/auth.json`) maps a scope key to an entry. The browser login sits under `https://auth.x.ai::<client id>`: access key, rotating refresh key, expiry, issuer, client id, and the user's id, email, team and organization. A user's plain API key sits in the same file under `xai::api_key`. MCP tool logins are in a separate `mcp_credentials.json`.
- **What Rota swaps.** Every entry except `xai::api_key`. The API key, `config.toml`, sessions and MCP logins are never touched. Each account's entries are saved verbatim in its vault slot, so fields Rota doesn't know survive.
- **Grok's lock.** Grok writes `auth.json` atomically and serializes writers with an exclusive lock on `auth.json.lock`. Its code is explicit that the lock file must never be deleted and a held lock never broken, or two processes can spend the same refresh key. Rota takes the same lock for its read-modify-write, waits up to 10 seconds, and otherwise gives up without changing anything.
- **Who the login belongs to.** Unlike Claude Code, Grok writes the identity and the keys together in one entry, so the entry's `user_id` can be trusted to say whose login is live. No profile call is needed.
- **Renewing.** Standard OIDC: discover the issuer's token endpoint, then a `refresh_token` grant with Grok's client id (plus the principal type and id for team logins). Each renewal returns a new refresh key, so the same rules as Claude apply: save it before anything else, and never renew the login that's live, because the `grok` CLI owns that one. An `invalid_grant` reply marks the account as needing a new sign-in.
- **Usage.** Grok Build reads its allowance from `GET https://cli-chat-proxy.grok.com/v1/billing?format=credits`: a usage percentage, the period type (weekly or monthly) and when it ends. Rota shows that as one meter. Team accounts whose usage is managed by the team may not get one.
- **Signing in.** `grok login` with `GROK_HOME` pointed at a temporary folder, the same isolation trick as `CLAUDE_CONFIG_DIR` for Claude. The new login lands only there; Rota reads it and deletes the folder.
- **Running sessions.** A running `grok` keeps its login in memory and only adopts a newer one from disk, so sessions started before a switch stay on the old account until restarted, as with Claude. Rota counts them the same way, leaving out any with their own `GROK_HOME`.
- **One account in use per tool.** Claude and Grok accounts live side by side. Each tool has its own account in use (`active_id` and `grok_active_id`), and a switch for one never touches the other's files.

### Codex (2026-12-11)

Codex is open source (github.com/openai/codex), so its login handling was read from the code (version 0.172.0, `codex-rs/login/src/auth/`) and checked against a real install. It looks like Grok Build with a second lock and an on-demand renewal.

- **Where the login lives.** `~/.codex/auth.json` (or `$CODEX_HOME/auth.json`, mode 0600) has `auth_mode`, `OPENAI_API_KEY` (often null), `tokens` and `last_refresh`. `tokens` holds the id, access and refresh tokens, the workspace `account_id`, and where the login came from. A top-level `agent_identity` record can sit next to them. The CLI, the VS Code extension and the desktop app's app-server all read this one file.
- **What Rota swaps.** `tokens`, `last_refresh` and `agent_identity`, with `auth_mode` set to `"chatgpt"`. `OPENAI_API_KEY`, `config.toml`, sessions, history and MCP logins are never touched, and top-level fields Rota doesn't know stay as they were. A saved login without an `agent_identity` removes the one in the file, since that record belongs to one account.
- **File storage only.** Codex can also keep its login in the OS keychain (`cli_auth_credentials_store` set to `keyring`, `auto` or `ephemeral`), and on a Mac `auto` means the keychain. Rota only handles the default `file` mode. When the setting says otherwise, or Codex is signed in with an API key, Rota says why and changes nothing.
- **Codex's locks.** Codex takes two. `auth.lock` is held for a whole read, change and write, and `auth.json.lock` sits next to the real `auth.json` and is held around each save. Neither file is ever deleted. Rota takes them in Codex's order, `auth.lock` first, polls each for up to 10 seconds, and otherwise gives up without changing anything. A symlinked `auth.json` is followed to its target, as Codex does.
- **Renewing on demand.** Codex doesn't renew in the background. It renews when it needs a token and the access token (good for 10 days) is within 5 minutes of expiry. Neither lock is held during the network call. Afterwards Codex compares what's in the file with what it started from and drops its write if the file changed. So Codex never overwrites a switch, but a switch in the middle of a renewal throws away the outgoing account's new refresh token after the old one is spent. Rota refuses a switch for the stretch from 5 minutes before the access token's expiry to 10 minutes after it, and only when a Codex session is running. The watcher saves the renewal, and the next switch goes through.
- **Who the login belongs to.** Codex can move to another ChatGPT workspace without a new sign-in. It swaps the access token for one scoped to the new workspace and rewrites `account_id`, but keeps the same refresh token. Matching by `account_id` alone would then make the old account look idle, and Rota would renew it with a refresh token Codex still holds. So Rota matches by refresh token first and by `account_id` second, and follows the account to its new workspace. It never renews a saved login whose refresh token equals the live one, and never saves a login into an account when the refresh token belongs to a different account.
- **Renewing idle accounts.** A form POST to `https://auth.openai.com/oauth/token` with the refresh token, only when that account's access token is about to expire and no Codex session is still on it. A rejected renewal (`invalid_grant` or `refresh_token_reused`) marks the account as needing a new sign-in. See [ADR 0016](adr/0016-openai-endpoints.md).
- **Usage.** `GET https://chatgpt.com/backend-api/wham/usage` with the access token and the workspace ID. Plus and Pro plans return a 5-hour and a weekly window, and a Go plan returns one 30-day window. Rota names each window by its length. The endpoint isn't documented. It's the call Codex makes itself.
- **Banked resets.** `wham/usage` also says how many resets the account has banked. When there are any, Rota reads `wham/rate-limit-reset-credits` for when each one expires, and shows "2 resets · next expires 20 Dec" under the meters, in the card and in the tray panel. If that list fails, the count still shows. An account's details get a Use reset button when a reset is available and a 5-hour, weekly or monthly meter is more than 20% used, since OpenAI only resets a window with less than 80% left. It asks again before sending, because a reset can't be given back, and sends one POST to `.../consume` with a fresh request ID. Rota never uses a reset on its own. See [ADR 0019](adr/0019-codex-banked-resets.md).
- **Signing in.** `codex login` with `CODEX_HOME` pointed at a temporary folder and file storage forced on. The browser sign-in listens on a fixed local port, so two sign-ins at once fail, and Rota shows Codex's own message.
- **Running sessions.** A running Codex re-reads `auth.json` before it renews. If the workspace there isn't the one it started with, it refuses to renew, so an old session never spends another account's refresh token. It keeps working on its in-memory access token for up to 10 days and then stops until it's restarted. That's why sessions don't follow a switch until they restart. Rota counts them like the other tools, leaving out any with their own `CODEX_HOME`, and lists the VS Code extension's copy of `codex` and the desktop app's `app-server` among them.
- **Account in use.** All providers share one map from tool to account in use, in place of a field each. Older `accounts.json` files are read into it. A Rota that comes before Codex support can't read an `accounts.json` once it holds a Codex account.
- **Decisions.** [ADR 0015](adr/0015-codex.md), [0016](adr/0016-openai-endpoints.md), [0017](adr/0017-codex-login-identity-and-renewal-window.md) and [0019](adr/0019-codex-banked-resets.md).

### Releases and auto-update (2026-12-05)

- **Releases.** Pushing a `v*` tag runs `.github/workflows/release.yml`: it checks the tag matches `tauri.conf.json`, creates a draft release, builds a universal Mac `.dmg` and a Windows NSIS and MSI installer, and publishes the release once both builds succeed.
- **Mac signing.** CI signs with "Rota Release Signing", a self-signed certificate kept in the repo's secrets. Every release has the same identity, so macOS keeps "Always Allow" for Rota's Keychain items across updates. It isn't notarised, so the first launch after a browser download needs **Open Anyway**; updates are fetched by Rota itself, so they aren't quarantined and open normally. A Developer ID and notarisation would remove that first step.
- **Updates.** Tauri's updater, driven from Rust. Rota checks `releases/latest/download/latest.json` shortly after it starts and every six hours, then shows **Restart to update** in the main window, Settings and the tray menu. Update files are signed with a separate minisign key (public key in `tauri.conf.json`, private key in the repo's secrets); Rota refuses an update that isn't signed with it. Windows installs in passive mode.
- **Local builds** don't need either key: updater files are only made in CI, through `src-tauri/tauri.release.conf.json`.

### Linux (2026-12-08)

- **Linux builds** for `x86_64` and `arm64`: AppImage, `.deb` and `.rpm`, all updating themselves. Saved logins go in the Secret Service (GNOME Keyring or KWallet), and Claude Code's live login is `~/.claude/.credentials.json`, as on Windows. See [ADR 0012](adr/0012-linux-support.md).
- **No tray panel on Linux.** The tray menu is the quick switcher, since AppIndicator sends no click events ([ADR 0013](adr/0013-no-tray-panel-on-linux.md)). **No built-in shortcut on Wayland**: a desktop shortcut that runs Rota does the same job ([ADR 0014](adr/0014-no-global-shortcut-on-wayland.md)).
- **`latest.json` is now written once** by the release's publish job, so parallel builds can't drop each other's platforms ([ADR 0011](adr/0011-releases-and-signed-updates.md)).
- From here on, decisions go in [adr/](adr/README.md) and the rules they add up to in [architecture.md](architecture.md).

### Antigravity (2026-12-15)

Rota uses the official agy CLI for Google sign-in and identity checks. The bundled agy-auth helper saves and restores sessions, including available desktop profiles, and queries Google for usage. Rota saves the current session before starting another login, rejects ambiguous matches and verifies the selected account after Switch and Undo. Open clients may need restarting. The card shows the two limits with the highest usage and Details lists every reported model.

See [ADR 0021](adr/0021-antigravity-helper.md) and [ADR 0022](adr/0022-bundled-antigravity-helper.md).
