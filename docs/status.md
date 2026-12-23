# Status ledger

Last updated: 2026-12-23

## Current

- Milestone: M0 — Bootstrap (done)
- Task: M1 Task 2 — model, media detection, payload and hash chain (done); next M1 Task 3 — vault store open/create/schema/rooms
- Plan file: `docs/plans/2026-12-23-m0-bootstrap.md` (M0 complete); next:
  `docs/plans/2026-12-23-m1-core.md` Task 1 — Canonical JSON (not started)
- Last commit: see `git log -1`
- Last verification: fmt check, clippy `-D warnings`, `cargo test --workspace` all
  exit 0; `./scripts/check-docs.sh` prints `docs ok`; failure mode on empty dir exits 1
  with `missing or empty: AGENTS.md`

## Next action

Execute M1 Task 1 from `docs/plans/2026-12-23-m1-core.md`. Note: `just` is not installed
locally, so run the justfile commands directly (`cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
`./scripts/check-docs.sh`); CI installs `just` and runs `just check`.

## Blockers

None.

## Completed

- 2026-12-23: M0 complete — workspace crates, `justfile`, `scripts/check-docs.sh`,
  CI workflow, README, designs/plans/ADRs/agent entrypoints committed on branch
  `m0-m1-core`.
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
