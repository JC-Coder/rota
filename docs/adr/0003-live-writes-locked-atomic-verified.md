# 0003. Live writes are locked, atomic, verified and rolled back

Status: Accepted · 2026-11-27 (Grok Build lock added 2026-12-05)

Amended by [0015](0015-codex.md): Codex's two locks.

## Context

The live login files are shared with tools that write them often and on their own schedule. A half-written file, or two writers overlapping, can leave a tool logged out or on the wrong account. Grok Build's code says its `auth.json.lock` must never be deleted and a held lock never broken, or two processes can spend the same refresh key.

## Decision

Every operation that changes a live login, or the store alongside it, follows the same steps:

1. Take the core's single async lock (`Rota.lock`), so two operations can't overlap.
2. Snapshot the current state.
3. Re-read the file just before writing, and change only Rota's fields.
4. Write to a temp file next to the target and swap it in with one rename (`live::atomic_write`). On Windows, retry briefly if another program has the file open.
5. Read it back to check.
6. If any step fails, restore the snapshot.

For Grok Build, also hold Grok's exclusive `auth.json.lock` for the whole read, change and write. Wait up to 10 seconds for it, otherwise give up without changing anything. Never delete the lock file.

## Consequences

- A crash or failure leaves the previous login in place, never a broken file.
- Switches take about 130 ms. That's fine for a one-click action.
- Any new code path that writes live files must go through these helpers. Changes here need a failure-case test in `tests.rs`.
