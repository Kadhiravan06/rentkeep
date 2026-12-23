# Status ledger

Last updated: 2026-12-23

## Current

- Milestone: M0 — Bootstrap
- Task: M0 Task 1 — Workspace skeleton (not started)
- Plan file: `docs/plans/2026-12-23-m0-bootstrap.md`
- Last commit: none yet (repo has no commits)
- Last verification: not run; no code yet

## Next action

Execute M0 Task 1 from `docs/plans/2026-12-23-m0-bootstrap.md`. Read `AGENTS.md` and
`docs/design.md` first. Update this file to "in progress" before editing code, and to
"done" with the commit hash after `just check` passes.

## Blockers

None.

## Completed

- 2026-12-23: design, PRD, architecture, milestones, ADRs, agent entrypoints and plans
  written and awaiting their first commit (part of M0 initial commit).
- 2026-12-23: builder check on design held; decisions folded into docs — payload is
  authoritative with columns verified/read from payload; no divergence-detection state;
  rollback-journal single file + Android private-storage import/export; manifest
  cross-platform / PDF same-build reproducibility; full-vault export only; failed
  verification blocks append/export; media JPEG/PNG/WebP only.
- 2026-12-23: GitHub MCP removed from `.opencode/opencode.jsonc`; GitHub access via `gh`
  CLI documented (ADR 0005).

## Notes for the next agent

- Tasks are sized for one session; commit at the end of each so a quota cutoff loses at
  most one task.
- Do not edit global agent config; everything lives in this repo.
- Ask the user before `git push`, remote creation, releases, destructive commands, or
  adding dependencies outside the approved stack.
