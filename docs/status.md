# Status ledger

Last updated: 2026-12-25

## Current

- Milestone: M3 — Evidence pack (in progress)
- Task: Task 7 — Documentation, manual test and final M3 verification (next)
- Plan file: `docs/plans/2026-12-25-m3-evidence-pack.md` (7 tasks; branch
  `m3-evidence-pack`); previous M2 plan complete and merged locally at `c257a12`
- Last commit: see `git log -1`
- Last verification: Task 6 — frontend 88 tests across 14 files pass; svelte-check 0 errors/warnings; Vite build succeeds. Prior: M2 whole-branch review fix pass — `cargo fmt --all -- --check`
  clean; `./scripts/check-offline.sh` → `offline ok`; `npm --prefix apps/app run check`
  (0 errors/warnings); `npm --prefix apps/app run test` (81 tests pass across 13 files);
  `npm --prefix apps/app run build` (succeeds); `cargo clippy --workspace --all-targets
  -- -D warnings` clean; `cargo test --workspace` (28 app unit + 1 acceptance + 54 core
  unit + 3 CLI tests pass); `cargo build -p tenant-evidence-app` succeeds;
  `./scripts/check-docs.sh` → `docs ok`. Prior M2 Task 10 full gate also passed.

## Next action

Execute `docs/plans/2026-12-25-m3-evidence-pack.md` task by task on branch
`m3-evidence-pack` (M3 evidence pack manifest, deterministic PDF, pack writer/verifier,
`verify-pack` CLI, app export command/date-picker UI, docs/final gate).
Note: M2 is merged locally on `main` and the feature branch was deleted; nothing is
pushed and no remote exists, so ask before any push/remote. `just` is not installed locally, so run the justfile commands
directly (`cargo fmt --all -- --check`, `./scripts/check-offline.sh`, `cargo clippy
--workspace --all-targets -- -D warnings`, `cargo test --workspace`, frontend
`npm --prefix apps/app run check|test|build`, `./scripts/check-docs.sh`); CI installs
Node, runs `npm ci`, installs just, and runs `just check`.

## Blockers

None.

## Completed

- 2026-12-25: M3 Task 6 — frontend export UI: `ExportSummary` type, `api.exportEvidencePack`, `dialogs.pickExportDirectory`, `time.localDateString`; App export date input/directory picker/notice/error refresh/re-verify notice clearing, read-only/busy disabling, export hint, removed M2 placeholder. 88 frontend tests (14 files) pass; svelte-check 0 errors/warnings; build succeeds.
- 2026-12-25: M3 Task 5 — app backend export: `AppError::Export`, `ExportSummaryView`, `Session::export_evidence_pack` gated by `ensure_export_allowed`, Tauri `export_evidence_pack(exportDate, parentDir)` command registered, session/acceptance tests including real-vault reproducible export + CLI-verifiable pack + read-only refusal with no folder created. 31 app unit + 1 acceptance tests pass; workspace clippy clean.
- 2026-12-25: M3 Task 4 — CLI `verify-pack <pack-dir>` prints `OK: ...` (exit 0), `FAIL at <location>: <reason>` (exit 1), or `error: ...` on stderr (exit 2); CLI depends on evidence crate and has integration tests for clean/tampered/missing paths. 6 CLI tests pass; clippy clean.
- 2026-12-25: M3 Task 3 — `pack.rs`: `write_pack` (verify gate, target refusal/cleanup, manifest/PDF/media layout, summary) and standalone `verify_pack` (canonical manifest, chain/payload/structural/media chain checks, media bytes/hash/length, PDF existence, deterministic first failure). 18 evidence tests pass; clippy clean.
- 2026-12-25: M3 Task 2 — deterministic PDF renderer (`pdf.rs`): custom PDF writer with fixed objects/Info/ID, Courier fonts, WinAnsi fallback, wrapped text, page breaks/footers, Flate RGB previews (max 640px) with placeholders for undecodable/missing media, UTC ms formatter, exact required wording. 11 evidence tests pass; clippy clean.
- 2026-12-25: M3 Task 1 — `crates/evidence` dependencies + ADR 0007, `EvidenceError`, manifest v1 structs/build/parse/canonical bytes/date+hash validation and tests. 6 evidence tests pass; evidence clippy clean; `docs ok`.
- 2026-12-25: wrote M3 evidence-pack implementation plan (Tasks 1–7), indexed it in
  `docs/plan.md`, created branch `m3-evidence-pack`, and recorded ADR 0007 scope.
- 2026-12-25: merged `m2-desktop-app` into `main` locally (fast-forward to `c257a12`),
  reran the full direct-equivalent gate on `main` (all green, 81 frontend tests and
  Rust suites pass), deleted the merged feature branch, and recorded the merge in this
  ledger. Nothing pushed; no remote exists.
- 2026-12-25: M2 whole-branch review fix pass — lenient verification decoding turns
  malformed/non-UTF-8 entry columns into failed reports (`MalformedColumn`) while
  meta/schema errors remain open errors (open validates required tables and meta);
  open/create snapshot candidate before replacing session; `entryCount` counts rows;
  chain-head/post-write verification errors are vault-level (`failureSeq 0`, read-only
  wording); media limits (25 MB/file, 20 paths, `get_media` preview cap); UI labels local
  timestamps with UTC offset and EXIF hints as UTC with explicit timezone note; dedupe
  photo drafts and guard overlapping pickers; guard overlapping searches; catch dialog
  rejections; vault-level banner wording; stale photo response and timezone/DST tests.
  M3 follow-up recorded in progress ledger: enforce `ensure_export_allowed` in the real
  backend export command and clear the M2 export placeholder on re-verify.
- 2026-12-24: M2 Task 10 — `scripts/check-offline.sh` source network audit wired into
  `just check`; `docs/manual-test-m2.md` full desktop smoke/tamper script; architecture
  app/UI section updated (command surface, read-only gate, EXIF/media policy, offline
  CSP/audit, last-vault localStorage, reminders while running, entry `room_id`
  semantics, M3 export gate); plan index/README/check-docs updated. Full gate passes.
- 2026-12-24: M2 Task 9 — `reminders.ts` due computation; `notifications.ts`
  permission/dispatch with notified tracking and `NOTIFY_INTERVAL_MS`; `RemindersPanel`
  (create/edit/complete/delete, validation, entry link, read-only note/disabling, error
  alerts); App reminders wiring with in-memory notified ids, interval and snapshot-change
  dispatch; update/delete clear notified ids. 74 frontend tests pass across 13 files;
  svelte-check 0 errors/warnings; build succeeds.
- 2026-12-24: M2 Task 8 — `RoomsPanel.svelte` (add/rename/delete rooms with
  read-only-disabled controls, error handling keeping form state) and
  `SearchPanel.svelte` (blank-query clear, results with kind/room/seq, `No results.`,
  error alert); App wiring for Rooms/Search tabs and shared `EntryDetail` display
  across tabs. 56 frontend tests pass; svelte-check 0 errors/warnings; build succeeds.
- 2026-12-24: M2 Task 7 — `filters.ts`/`time.ts` helpers with tests; `Timeline.svelte`
  (room/kind/text filters, entry rows with seq/kind/title/room/time/photo count/short
  hash, read-only-gated Add entry); `EntryDetail.svelte` (payload fields, full hashes,
  timestamps, supersedes, async photo loading with per-photo errors and reload on entry
  change); `AddEntryForm.svelte` (kind/room/title/body/occurred_at/supersedes, photo
  picker/inspect previews, EXIF capture-time prefill note, validation and error
  handling); App timeline/detail/add-form wiring with selection refresh. 43 frontend
  tests pass; svelte-check 0 errors/warnings; build succeeds.
- 2026-12-24: M2 Task 6 — frontend foundation: TypeScript DTOs mirroring camelCase
  backend views, thin `invoke` API wrappers with Error normalization, dialog wrappers,
  `VaultGate` and `VerificationBanner` (Svelte 5 runes), App shell with vault
  create/open/close, last-vault restore on mount, focus re-verification, vault header
  with full hashes, read-only-gated export placeholder, tab nav. 11 frontend tests
  pass; svelte-check 0 errors/warnings; build succeeds.
- 2026-12-24: M2 Task 5 — `Session::search_entries` (read-only safe), reminder CRUD
  commands with fail-closed verification gate, already-tested `ensure_export_allowed`
  gate, Tauri commands and `tests/acceptance.rs` end-to-end backend flow (create/open,
  entries/photos, search, reminders, tamper → read-only, all mutations + export gate
  blocked, viewing/search/media still work, no silent repair). 24 app unit tests + 1
  acceptance test pass.
- 2026-12-24: M2 Task 4 — `media.rs` file inspection/validation/EXIF hint/data URLs,
  `NewEntryInput`/`MediaDraft`/`MediaData` DTOs, `Session::append_entry` (atomic media
  read + hash-chain append + re-verify), `Session::get_media` (readable read-only),
  `Session::inspect_media` (works without vault), Tauri commands; payload-authoritative
  `EntryView`. 18 app unit tests pass.
- 2026-12-24: M2 Task 3 — app `Session` state machine (open/create/verify, cached
  verification report, fail-closed `require_writable` gate, rooms CRUD, snapshot with
  `entriesError` graceful handling), camelCase IPC DTOs in `views.rs`, `AppError` and
  Tauri commands (`create_vault`, `open_vault`, `close_vault`, `verify_vault`,
  `add_room`, `rename_room`, `delete_room`). 11 app unit tests pass.
- 2026-12-24: M2 Task 2 — Tauri 2 + Svelte 5/Vite/TS app scaffold, Vitest/svelte-check/build wiring, `just check` web-check, CI Node + `npm ci` + Tauri system libs, workspace member `tenant-evidence-app`. Frontend 1 test passes, Rust workspace compiles and tests pass.
- 2026-12-24: M2 Task 1 — core `Entry.room_id` grouping metadata, `Vault::update_reminder`, and `read_exif_captured_at` (DateTimeOriginal only, UTC ms, strict date validation); ADR 0006 records M2 dependencies. Core suite 51 tests pass.
- 2026-12-24: final whole-branch review fix pass — vault `open` no longer creates a
  missing file, new vaults are created `0600` with atomic schema init, and Review Focus
  tests added (key ordering, control chars, truncated/empty media magic, seq reorder,
  rehashed noncanonical payload, all scalar column mismatches, transactional rollback).
- 2026-12-23: M1 complete — canonical JSON, domain model/media detection/payload
  construction + pinned hash vector, single-file SQLite vault (rollback journal, single
  writer) with rooms, transactional hash-chained append + content-addressed media, entry
  reads + FTS5 search with sanitizer and rebuild, mutable reminders, full vault
  verification (chain/columns/canonical payloads/media/head) with tamper tests, and
  `tenant-evidence verify-vault` CLI with exit codes 0/1/2.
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
