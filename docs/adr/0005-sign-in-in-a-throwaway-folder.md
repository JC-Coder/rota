# 0005. Sign-in runs in a throwaway folder

Status: Accepted · 2026-11-27

Amended by [0020](0020-antigravity.md) for Antigravity CLI.

## Context

A new login must land in exactly the account the person clicked, and must never overwrite the live login or another account's login. Copying keys out of another folder would leave two copies of one login that renew separately, and one of them would end up logged out ([0004](0004-never-renew-the-live-login.md)).

## Decision

- Adding an account or signing in again runs the tool's own login: `claude auth login --claudeai --email <email>` or `grok login`. Its home folder is pointed at a fresh temp folder with `CLAUDE_CONFIG_DIR` or `GROK_HOME`. On a Mac, `CLAUDE_SECURESTORAGE_CONFIG_DIR` is set too, so the temporary Keychain item gets a name Rota can predict.
- Rota reads the result and checks it by account ID. It refuses a sign-in as the wrong person, and points out a duplicate. It then saves the login to that one account's slot and deletes the temp folder (and the temporary Keychain item).
- The only login Rota imports without a sign-in is the one the tool is using right now. Rota already saves every renewal of that login, so its copy stays current. Logins found in other folders get a fresh sign-in with the email filled in.
- Rota looks up where `claude` and `grok` are installed through the login shell, so npm and nvm installs are found when Rota is started from a launcher. If `$SHELL` isn't set, it uses zsh on a Mac and bash or sh elsewhere.

## Consequences

- A sign-in can't disturb the live login or any other account.
- Old per-account folders stay independent of Rota's copies, so neither can log the other out.
- Rota depends on each tool's login command honouring its home-folder variable. Re-check this when a tool changes how it logs in.
