# Implementation plan index

Date: 2026-12-23
Spec: `docs/design.md` (with `docs/prd.md`, `docs/architecture.md`, `docs/milestones.md`)

Execute plans in order. A fresh agent resumes via `AGENTS.md` → `docs/status.md` → the
current task card. Plan files are written per milestone; write the next milestone's plan
after the previous one passes, from the same spec.

| Milestone | Plan | Status |
|---|---|---|
| M0 Bootstrap | [`docs/plans/2026-12-23-m0-bootstrap.md`](plans/2026-12-23-m0-bootstrap.md) | complete |
| M1 Core + CLI | [`docs/plans/2026-12-23-m1-core.md`](plans/2026-12-23-m1-core.md) | complete |
| M2 Desktop app | [`docs/plans/2026-12-24-m2-desktop-app.md`](plans/2026-12-24-m2-desktop-app.md) | complete |
| M3 Evidence pack | [`docs/plans/2026-12-25-m3-evidence-pack.md`](plans/2026-12-25-m3-evidence-pack.md) | complete |
| M4 Android | [`docs/plans/2026-12-25-m4-android.md`](plans/2026-12-25-m4-android.md) | in progress |
| M5 Release | to be written before starting | pending |

Each task card is independently executable: its Files and Interfaces blocks name what
to create or consume, its steps are exact, and it ends with a passing `just check` and a
commit. Update `docs/status.md` at the start and end of every task.
