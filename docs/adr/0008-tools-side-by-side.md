# 0008. Tools side by side, one account in use per tool

Status: Accepted · 2026-12-05

Amended by [0015](0015-codex.md): the account in use per tool is one map, not a field per tool.

## Context

Grok Build has the same shape as Claude Code: one home folder, one login file and standard OAuth renewals. People use both. Codex is likely next.

## Decision

- Every account has a `tool`. The store keeps a separate account in use for each tool (`active_id` for Claude Code, `grok_active_id` for Grok Build).
- Each tool gets its own `live`, `signin`, `api` and `usage` modules. Claude Code's are at the top of the core and Grok Build's are under `grok/`. `Rota` sends each operation to the right tool's code.
- Switching one tool never reads or writes another tool's files.
- Anything tool-specific gets written down: what is swapped, what is never touched, locks, and how the login names its owner. That goes in the README's "What Rota swaps" table and, if it breaks the pattern, in an ADR.

## Consequences

- A new tool means copying the Grok Build layout, not reworking Claude Code's.
- Each tool can be in a different state at once (installed or not, sessions on an old account), so the UI checks each one separately.
