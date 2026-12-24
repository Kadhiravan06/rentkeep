# Implementation plan index

Date: 2026-12-23
Spec: `docs/design.md` (with `docs/prd.md`, `docs/architecture.md`, `docs/milestones.md`)

Execute plans in order. A fresh agent resumes via `AGENTS.md` → `docs/status.md` → the
current task card. Plan files are written per milestone; write the next milestone's plan
after the previous one passes, from the same spec.

| Milestone | Plan | Status |
|---|---|---|
| M0 Bootstrap | [`docs/plans/2026-12-23-m0-bootstrap.md`](plans/2026-12-23-m0-bootstrap.md) | ready to execute |
| M1 Core + CLI | [`docs/plans/2026-12-23-m1-core.md`](plans/2026-12-23-m1-core.md) | ready after M0 |
| M2 Desktop app | [`docs/plans/2026-12-24-m2-desktop-app.md`](plans/2026-12-24-m2-desktop-app.md) | in progress (executing) |
| M3 Evidence pack | to be written before starting | pending |
| M4 Android | to be written before starting | pending |
| M5 Release | to be written before starting | pending |

Each task card is independently executable: its Files and Interfaces blocks name what
to create or consume, its steps are exact, and it ends with a passing `just check` and a
commit. Update `docs/status.md` at the start and end of every task.
