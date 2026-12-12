# 0018. Offer to turn off Claude Code's "another account" check

Status: Accepted · 2026-12-11

Amends [0001](0001-one-shared-folder-swap-only-the-login.md) and rule 2 in [architecture.md](../architecture.md) ("never touches … settings"), for one key in `~/.claude/settings.json`, written only when the person asks.

## Context

Claude Code 2.1.339 (2026-12-07) ties each conversation to the account or organization it started on. When the conversation is resumed under a different login, the terminal asks the person to exit, sign in to the old account again, or continue in a copy (`/fork`). The VS Code extension refuses outright with "Nothing was sent: this session can't continue on your current sign-in." 2.1.341 (2026-12-09) does the same for `claude -p`, unless `--allow-account-switch` is passed.

That is the exact moment Rota is for. Someone hits a limit, switches accounts, and the conversation they were in stops. Every Rota switch triggers it.

Claude Code offers two ways out. The dialog's "Continue, and don't ask again for [account]" choice covers only sessions that started on that one account, so someone with three accounts in Rota would have to pick it three times. Where Claude Code saves that choice isn't documented (it isn't in `~/.claude.json` as of 2.1.341). `CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG=1` turns the check off for every account. With it off, the conversation continues in place on the new login, and its earlier messages go to Anthropic under that account. That happens with `/fork` too, so the variable only skips the copy step.

Claude Code reads environment variables from the `env` block of `~/.claude/settings.json`, which reaches the CLI and anything that runs it without each app being set up separately. Rota already edits a settings file with consent: the `editor:*` fix in `setup.rs` removes `CLAUDE_CONFIG_DIR` from an editor's `settings.json`, keeping a backup.

## Decision

- **A setup check, not an automatic change.** `setup::check()` reports an issue when Claude Code is one of the person's tools and `CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG` is not `1`, either in the `env` block of `~/.claude/settings.json` or in the user environment (`user_env_var`). The issue is `fixable`.
- **What the issue says.** That after a switch, Claude Code won't continue a conversation that started on another account, and that fixing it lets conversations carry on, with their earlier messages sent under the account now in use. The person decides with that in front of them.
- **What the fix writes.** One key, `env.CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG = "1"`, in `~/.claude/settings.json`. Create the `env` object if it's missing. Every other key and value stays exactly as it was. If the file doesn't parse as JSON, the fix fails and changes nothing.
- **How it writes.** The same way as the editor fix: keep one `settings.json.rota-backup` if none exists, re-read the file just before writing (Claude Code writes it too, for example `/model`), then `live::atomic_write`. This file holds no login, so 0003's lock and read-back are not required.
- **The person can ignore it.** The issue has an Ignore action as well as Fix. Rota remembers that in its own settings and stops reporting the issue. It doesn't try to read Claude Code's saved "don't ask again" choices.
- **Never on its own.** Rota writes this key only when the person presses Fix. It doesn't write it on first launch, on a switch, or as a default. It never removes the key.
- **Only this key.** Rule 2 still holds for everything else in `settings.json`: permissions, hooks, model, other `env` entries. Any further setting needs its own ADR.

## Rejected alternatives

- **Write the key silently on first launch or on each switch.** It changes which account a conversation's history is sent under, and that is the person's call. It would also break the promise in 0001 without anyone seeing it.
- **Set the variable in the system or user environment** (`launchctl setenv`, the Windows registry, a shell profile). That touches more than Claude Code, apps started before the change don't see it, and it's harder to undo. Rota already tells people to remove user environment variables like `CLAUDE_CONFIG_DIR` rather than add them.
- **Set it through the editor's `claudeCode.environmentVariables`.** Only the VS Code family reads that. The CLI and T3 Code would still stop.
- **Only mention it in the README.** The check hits right after every switch, and a README line doesn't help the person who is staring at the error.
- **Hide the issue when Claude Code has a saved "don't ask again" choice.** Where it's saved is undocumented and could move in any release, and each choice covers one account, so finding one wouldn't mean the person is covered for the others.
- **Fork the conversation for the person.** Rota doesn't drive Claude Code sessions, and `/fork` has to run inside the session.

## Consequences

- After the fix, a switch no longer strands the open conversation. In the VS Code extension it takes effect for chats started after a reload.
- Rota now writes to a second settings file. A bug in the fix could damage someone's Claude Code settings, which is why it edits one key, keeps a backup and refuses a file it can't parse.
- Someone who already picked "don't ask again" for every account still sees the check once and has to press Ignore. That's rare, because each choice covers only one account.
- Setup issues can now be ignored, which they couldn't before. Only this one gets an Ignore action. The others are about Rota's switch not working at all, and shouldn't be hidden.
- Revisit this ADR if Claude Code renames or removes the variable, adds a setting of its own for it, or stops reading `env` from `settings.json`. Grok Build and Codex have no check like this today. If they add one, it gets its own ADR.

## Implementation notes

- Before building, confirm that the VS Code extension honours `env` from `~/.claude/settings.json` for this variable. The changelog describes the terminal dialog, and the extension's refusal message is different.
- Edit the text in place, the way `unpin` does for editor settings, so the person's formatting and key order survive.
- The ignored flag is a Rota setting, so follow the "new setting" checklist in `architecture.md`.- Update the README's "What it never touches" column and rule 2 in `architecture.md` to name this one exception.
