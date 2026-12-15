# Security

Rota manages Claude Code, Grok Build, Codex and Antigravity logins, so security reports get priority.

## Reporting a problem

Please don't open a public issue. Use GitHub's private reporting instead: go to the [Security tab](https://github.com/JC-Coder/rota/security) and choose **Report a vulnerability**. Include what you found, how to reproduce it, and which OS and Rota version you used.

You'll get a reply within a few days. Once a fix is out, you'll be credited in the release notes unless you'd rather not be.

## What's in scope

- Saved logins leaking out of macOS Keychain, Windows Credential Manager or the Linux Secret Service, or being written anywhere else in plain text
- Logins reaching the web UI, logs or notifications
- A switch that leaves Claude Code, Grok Build, Codex or Antigravity with the wrong login, or loses a renewed login
- Anything that lets another app or website talk to Rota's commands

## How Rota handles logins

- Antigravity uses the bundled [agy-auth helper](docs/adr/0022-bundled-antigravity-helper.md). It manages encrypted snapshots, live credential storage (including a plaintext file mirror), desktop profiles, installation IDs and Google quota calls. Rota verifies the selected account with agy and stores metadata only. Removing an entry does not erase the helper snapshot.

For Claude Code, Grok Build and Codex:

- Saved logins live only in the OS credential store (macOS Keychain, Windows Credential Manager or the Linux Secret Service), under Rota's own items. If it can't be reached, Rota stops with an error rather than falling back to a file.
- Only the Rust core reads or writes them. The web UI gets account names, emails and usage, never tokens.
- On a Mac, logins go to the `security` tool on stdin, so they never appear in the process list.
- Inside Grok Build's `auth.json`, Rota changes only the login and never your xAI API key.
- Inside Codex's `auth.json`, Rota changes only the login (`tokens`, `last_refresh` and `agent_identity`) and never your `OPENAI_API_KEY`.
- Rota’s core talks to Anthropic's, xAI's and OpenAI's own endpoints, to renew logins and read usage, and to GitHub to check for signed updates. For Codex it also reads your banked resets, and uses one only when you press Use reset and confirm. It has no server and sends no analytics.
