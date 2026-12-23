# ADR 0004 — AI-agnostic workflow and repository-resident state

Date: 2026-12-23
Status: accepted

## Context

The developer may switch AI agents or models mid-task when a quota runs out. Session
memory and harness-specific features cannot be trusted to carry state.

## Decision

- `AGENTS.md` is the canonical instruction file; `CLAUDE.md` and `GEMINI.md` point to it.
- Skills are plain Markdown in `.opencode/skills/` and readable by any agent.
- `docs/status.md` ledger updated before/after each task; plans are small self-contained
  task cards in `docs/plans/` with exact steps, verification commands and commit messages.
- All builds/checks use plain `cargo`/`just`; CI enforces `just check`. No essential step
  uses MCP or a harness-only feature.
- Commit at the end of every task so at most one small task is in flight when a session
  dies.

## Consequences

- Any agent can resume from `AGENTS.md` → `docs/status.md` → current task card.
- Slight overhead per task (status updates, small commits) traded for continuity.
