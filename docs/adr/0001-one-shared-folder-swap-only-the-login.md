# 0001. One shared folder; swap only the login

Status: Accepted · 2026-11-27

Amended by [0018](0018-offer-to-turn-off-claude-account-dialog.md): with the person's consent, Rota writes one key to `~/.claude/settings.json`.

## Context

The old setup gave each Claude account its own folder (`~/.claude-acc-work` and so on), and every app had to be told which one to use through `CLAUDE_CONFIG_DIR`. T3 Code could be told, so it worked there. VS Code couldn't, so it showed a login screen. History, skills, plugins and MCP tool logins had to be linked between folders by hand.

## Decision

Every app uses the tool's default folder. Rota keeps each account's login in its own vault slot, and a switch changes only the login inside the default folder:

- **Claude Code:** the `claudeAiOauth` block of `~/.claude/.credentials.json` (the Keychain item on a Mac), plus `oauthAccount` and a few cached per-account values in `~/.claude.json`.
- **Grok Build:** every entry in `~/.grok/auth.json` except `xai::api_key`.

Everything else stays put: MCP tool logins (`mcpOAuth`, `mcp_credentials.json`), the xAI API key, history, projects, settings and `config.toml`. Fields Rota doesn't know about are kept exactly as they were.

## Consequences

- No app needs per-account setup. The CLI, VS Code, T3 Code and anything else built on the tool all follow a switch.
- Sessions that are already running keep the old account in memory until they restart. Rota has to detect them and clean up after them ([0006](0006-watch-the-live-login.md)).
- Two accounts can't run side by side, for example a different account in each VS Code window. That would need the folder-per-account mode back as an option.
- Anything that pins an app to one folder (a `CLAUDE_CONFIG_DIR` variable, an editor's `claudeCode.environmentVariables` setting, T3 Code providers) defeats the switch. That's why the app setup checks exist.
- Rota depends on file formats the vendors don't document, so it changes only the fields it knows.
