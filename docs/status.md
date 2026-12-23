# Status ledger

Last updated: 2026-12-23

## Current

- Milestone: M0 — Bootstrap
- Task: M0 Task 1 — Workspace skeleton (done); next M0 Task 2 — `just check` gate, doc sanity, CI, README
- Plan file: `docs/plans/2026-12-23-m0-bootstrap.md`
- Last commit: workspace skeleton commit (see `git log -1`)
- Last verification: `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` → exit 0 (0 tests)

## Next action

Execute M0 Task 2 from `docs/plans/2026-12-23-m0-bootstrap.md`. Note: `just` is not
installed locally, so run the same commands directly; CI installs `just`.

## Blockers

None.

## Completed

- 2026-12-23: M0 Task 1 workspace skeleton (`crates/core`, `crates/evidence`,
  `crates/cli`) builds with fmt/clippy/tests clean.
- 2026-12-23: design, PRD, architecture, milestones, ADRs, agent entrypoints and plans
  written and committed on branch `m0-m1-core`.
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
