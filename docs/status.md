# Status ledger

Last updated: 2026-12-28

## Current

- Milestone: M4 — Android app complete and merged into `main`; M1–M4 complete; repo
  published publicly as `https://github.com/Kadhiravan06/rentkeep`
- Task: no active M5 task yet; local release binaries/APK built and README updated for
  the RentKeep repo name and release build instructions; next is to write and execute
  the M5 Release plan (`docs/plans/`), starting from `docs/milestones.md` M5 acceptance
  criteria
- Plan file: `docs/plans/2026-12-25-m4-android.md` complete; previous M3 plan complete
  and merged locally at `b279cb7`
- Last commit: see `git log -1`
- Last verification (M4 whole-branch review fix pass, 2026-12-28):
  `cargo fmt --all -- --check` clean; `./scripts/check-offline.sh` → `offline ok`;
  `./scripts/check-docs.sh` → `docs ok`; `npm --prefix apps/app run check` → 0 errors/
  0 warnings; `npm --prefix apps/app run test` → 131 passed across 14 files;
  `npm --prefix apps/app run build` succeeded; `cargo clippy --workspace --all-targets
  -- -D warnings` clean; `cargo test --workspace` → app 55 unit + 1 acceptance, CLI 3
  verify_vault + 3 verify_pack, core 55, evidence 22, all green; `cargo build -p
  tenant-evidence-app` and `cargo build -p tenant-evidence-cli` succeeded. Release APK
  rebuilt with the review fixes, signed with debug keystore for emulator smoke check.
- Earlier M4 Task 6 verification: `cargo fmt --all -- --check` clean;
  `./scripts/check-offline.sh` → `offline ok`; `./scripts/check-docs.sh` → `docs ok`;
  `npm --prefix apps/app run check` → 0 errors/0 warnings; `npm --prefix apps/app run
  test` → 116 passed across 14 files; `npm --prefix apps/app run build` succeeded;
  `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test
  --workspace` → app 48 unit + 1 acceptance, CLI 3 verify_vault + 3 verify_pack, core
  55, evidence 22, all green; `cargo build -p tenant-evidence-app` and `cargo build -p
  tenant-evidence-cli` succeeded. Android release build (`npm --prefix apps/app run
  tauri -- android build --apk --ci`) exit 0, APK permissions only
  `RECEIVE_BOOT_COMPLETED`/`WAKE_LOCK`/`POST_NOTIFICATIONS`/app dynamic-receiver
  permission (no `INTERNET`/`CAMERA`/storage); emulator acceptance details and CLI
  verification output recorded in `docs/manual-test-m4.md` §7. Release APK unsigned and
  signed with debug keystore only for emulator install.
- Earlier M3 gate on `main` at `b279cb7` —
  `cargo fmt --all -- --check` clean; `./scripts/check-offline.sh` → `offline ok`;
  `./scripts/check-docs.sh` → `docs ok`; `npm --prefix apps/app run check` 0 errors/warnings;
  `npm --prefix apps/app run test` 92 passed across 14 files; `npm --prefix apps/app run build`
  succeeded; `cargo clippy --workspace --all-targets -- -D warnings` clean;
  `cargo test --workspace` → app 31 unit + 1 acceptance, CLI 3 verify_vault + 3 verify_pack,
  core 55, evidence 22; `cargo build -p tenant-evidence-app` succeeded.

## Next action

Write the M5 Release implementation plan from `docs/milestones.md` and `docs/design.md`
(app name check, release channels, packaging/signing, remaining acceptance), then execute
it task by task. Nothing is pushed and no remote exists; ask before any push/remote/
release or destructive command.
Android toolchain installed locally under `$HOME/Android` (SDK cmdline-tools 24.0,
platform 37.0, build-tools 37.0.0, NDK 29.0.14206865, emulator, system image
`android-36;default;x86_64`, Temurin JDK 21) and `$HOME/.cargo`/`$HOME/.rustup` (rustup
1.101.0 with Android targets; no PATH edits). Build with exported
`CARGO_HOME=$HOME/.cargo RUSTUP_HOME=$HOME/.rustup JAVA_HOME=$HOME/Android/jdk-21
ANDROID_HOME=$HOME/Android/Sdk NDK_HOME=$HOME/Android/Sdk/ndk/29.0.14206865` and PATH
prefixed by `$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator`.
`just` is not installed locally, so run the justfile commands directly
(`cargo fmt --all -- --check`, `./scripts/check-offline.sh`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace`, frontend
`npm --prefix apps/app run check|test|build`, `./scripts/check-docs.sh`); CI installs
Node, runs `npm ci`, installs just, and runs `just check`.

## Blockers

- None. Emulator `tenant-m4` is available locally (KVM, headless); no physical device
  attached.

## Completed

- 2026-12-28: local release builds and repo cleanup: `npm --prefix apps/app run tauri --
  build` built `target/release/tenant-evidence-app` (22M) and `cargo build --release -p
  tenant-evidence-cli` built `target/release/tenant-evidence` (3.6M); copied the current
  Android universal unsigned release APK to
  `target/release/tenant-evidence-0.1.0-android-universal-unsigned.apk` and wrote
  `target/release/SHA256SUMS`. Removed leftover scratch directories (`.ruff_cache`,
  `.superpowers`, `/tmp/opencode` test artifacts). Updated `README.md` with the RentKeep
  repo name/URL, M0–M4 status, local release build instructions/outputs, Android build
  notes and offline verification commands. No release tag or GitHub Release published.
- 2026-12-28: merged `m4-android` into `main` locally (fast-forward `0f33f31..1f54b45`,
  includes Tasks 1–6 and review fix commit `1f54b45`), reran the full direct-equivalent
  gate on `main` (fmt, offline, docs, svelte-check 0/0, 131 frontend tests/14 files,
  Vite build, workspace clippy clean, cargo test workspace app 55 unit + 1 acceptance,
  CLI 6, core 55, evidence 22, app + CLI builds), recorded this ledger commit and deleted
  the merged feature branch. Nothing pushed; no remote exists.
- 2026-12-28: M4 whole-branch review fix pass (test-first, one follow-up commit):
  scoped FileProvider to `cache/incoming/` and `cache/share/` and rejected sharing
  outside `cache/share`; added `Vault::open_read_only` and read-only candidate
  validation/byte preservation for imports; reject WAL-mode headers and
  `-wal`/`-shm`/`-journal` sidecars without touching live/candidate files; clean up
  incoming candidates on every path including session-lock errors; injectable
  post-rename reopen failure clears the stale session while preserving the replaced
  live file; gate export copies via `ensure_export_allowed` and re-verify copies
  read-only; single-pass CRC ZIP copy with post-write structure/header/CRC verification
  and file/parent fsync; startup/sweep cleanup of stale `incoming/`+`share/` cache;
  platform guards for desktop-only path commands and Android media-path containment;
  Kotlin pending-photo cleanup; `discard_incoming_file` command and `AddEntryForm`
  20-photo cumulative cap + draft discard on remove/cancel/save/inspect
  failure/unmount/late picker with picking guards; persisted per-vault reminder
  markers (id+dueAt) with serialized, awaited, per-reminder-failure-safe dispatch,
  permission-denial handling and App reload duplicate suppression; marker clearing on
  update/complete/delete/close; App read-only vault-copy disable and stale-snapshot
  recovery after post-import `NoVaultOpen`; `check-offline.sh` rejects any release
  manifest permission declaration. Docs updated (`architecture.md`,
  `manual-test-m4.md`). Full gate green: fmt, offline, docs, svelte-check 0/0, 131
  frontend tests/14 files, Vite build, clippy clean, cargo test workspace (app 55 unit
  + 1 acceptance, CLI 6, core 55, evidence 22), app + CLI builds. Release APK rebuilt
  and reinstalled on emulator (permissions unchanged: only boot/wake/notifications/
  dynamic receiver, no `INTERNET`); post-fix smoke check: app launched on existing
  2-entry vault, startup sweep emptied stale `incoming/`+`share/`, Export vault copy
  wrote `cache/share/tenant-evidence-vault-c3eaaf68.sqlite3`, auto-verified copy was
  byte-identical to the live vault and passed desktop `verify-vault` (head
  `e51f7c69...`), share chooser opened (scoped FileProvider), and force-stop/relaunch
  swept the exported share file.
- 2026-12-28: M4 Task 6 — docs, release APK and emulator acceptance: added
  `docs/manual-test-m4.md` (toolchain/build/signing, permission + offline audit, mobile
  walkthrough, transfer/tamper/read-only/airplane steps, observed results §7), updated
  `docs/architecture.md`, `README.md`, `docs/plan.md` (M4 complete),
  `scripts/check-docs.sh` (manual-test-m4 required) and this ledger. Built universal
  release APK (`tauri android build --apk --ci`, exit 0; unsigned, signed with host debug
  keystore for emulator install), confirmed release permissions have no
  `INTERNET`/`CAMERA`/storage/location, and ran emulator acceptance on AVD `tenant-m4`
  (android-36 x86_64, headless, airplane mode on): app-private live vault at
  `/data/user/0/dev.tenantevidence.app/vault.sqlite3` (0600), camera + gallery entries
  with matching media SHA-256/verification, scheduled reminder notification fired,
  vault-copy export verified by desktop `verify-vault`, evidence-pack ZIP share
  extracted and verified by `verify-pack` (tampered media failed exit 1, PDF wording
  checked), desktop→phone import confirmation/cancel/invalid/tampered read-only flow
  (no repair, no new ZIP, export/mutations disabled), and offline entry add + pack export
  verified by CLI (`OK: 2 entries, 1 media checked, chain head e51f7c69..., manifest
  c708fa89...`; tampered media `FAIL`, vault `OK`). Acceptance found and fixed a
  post-import read-only bug: `Session::import_live_vault` now drops its validation
  connection before the atomic rename and reopens the live path (regression test failed
  with `attempt to write a readonly database` before the fix, passes after; device retest
  added an entry immediately after import offline). Also fixed `export_evidence_pack_share`
  to zip the staging parent so the ZIP keeps `evidence-pack-<date>/` for direct
  `verify-pack` extraction (unit test updated). Full gate green (fmt, offline, docs,
  svelte-check 0/0, 116 frontend tests/14 files, Vite build, workspace clippy clean,
  cargo test workspace app 48 unit + 1 acceptance, CLI 6, core 55, evidence 22, app +
  CLI builds).
- 2026-12-26: M4 Task 5 — Android scheduled reminder notifications:
  `reminderNotificationId` stable FNV-1a 31-bit ids; `syncScheduledReminders` cancels
  pending plugin notifications, requests permission only when future incomplete reminders
  exist, schedules each via `Schedule.at(new Date(dueAt))`, ignores past/complete items,
  and swallows plugin errors; App mobile effect tracks a reminder signature to reschedule
  only on reminder/vault changes and marks scheduled ids notified so local dispatch does
  not duplicate; desktop dispatch unchanged. `svelte-check` 0 errors/warnings, 116
  frontend tests across 14 files pass, Vite build succeeds.
- 2026-12-26: M4 Task 4 — mobile frontend: TS `PlatformInfo`/`VaultCopy`/
  `ShareExportSummary` types and API wrappers; `platformInfo` startup check, mobile gate
  (create/open live vault, import with replace confirmation and one-writer guidance),
  mobile header actions (export vault copy, import vault copy, evidence-pack ZIP export
  via share sheet, hints), mobile `Take photo`/`Add photos` buttons in `AddEntryForm`
  feeding the existing inspect/EXIF flow, and responsive ≤700px CSS. `svelte-check` 0
  errors/warnings, 108 frontend tests across 14 files pass, Vite build succeeds; desktop
  flows unchanged.
- 2026-12-26: M4 Task 3 — local Kotlin `TenantMobilePlugin.kt` (camera capture via
  `ACTION_IMAGE_CAPTURE` into `cacheDir/incoming/<ts>/`, multi-photo `ACTION_GET_CONTENT`
  picker ≤20/≤25 MiB each, SAF `ACTION_OPEN_DOCUMENT` vault picker ≤2 GiB, cache-only
  FileProvider share sheet with read grant); Rust `mobile.rs` (`AppPaths`, `AndroidMobile`,
  `tenant-mobile` plugin registration, cache path validation, desktop fail-closed errors,
  `PlatformInfo`/live vault/pick/share commands in `lib.rs`). Host fmt/offline/clippy/
  app tests (48 unit + 1 acceptance) pass; Android debug build compiled Kotlin plugin and
  all four ABI libs (APK built).
- 2026-12-25/26: M4 Task 1 — Tauri-generated Android project tracked under
  `apps/app/src-tauri/gen/android`; release `AndroidManifest.xml` has no INTERNET/CAMERA/
  storage permissions, debug-only overlay adds INTERNET for the Vite dev server;
  FileProvider exposes only the cache via `<cache-path name="cache" path="." />`; ADR 0008
  records the local Kotlin plugin, stored ZIP writer, release offline posture and toolchain
  versions; `scripts/check-offline.sh` audits source, release manifest and app Kotlin;
  debug APK built and Kotlin plugin compiled.
- 2026-12-25: M4 Task 2 — deterministic stored ZIP archive writer (`archive.rs`: CRC-32,
  UTF-8 names, fixed DOS timestamp, sorted entries, symlink/special/non-UTF-8 rejection,
  atomic temp+rename, cleanup); `Session` app-private live-vault create/open, validated
  atomic import (invalid leaves live file/session untouched, tampered imports read-only
  without repair), byte-identical vault copy export, and gated evidence-pack ZIP share
  export with staging cleanup; `VaultCopyView`/`ShareExportView` camelCase; app tests
  (42 unit + 1 acceptance) and clippy clean.
- 2026-12-25: merged `m3-evidence-pack` into `main` locally (fast-forward to `b279cb7`),
  reran the full direct-equivalent gate on `main` (all green: fmt, offline, docs,
  svelte-check 0/0, 92 frontend tests across 14 files, vite build, workspace clippy clean,
  cargo test workspace app 31 unit + 1 acceptance, CLI 6, core 55, evidence 22, app build),
  deleted the merged feature branch, and removed the M3 SDD scratch workspace. Nothing
  pushed; no remote exists.
- 2026-12-25: M3 whole-branch review fix pass (test-first) — shared core payload
  schema/shape validator (`validate_payload_shape`) applied by `Vault::verify`, `build_manifest`
  and `verify_pack`, with new `VerifyFailure::{UnsupportedSchema, MalformedPayload}`
  (`unsupported entry schema`, `payload is malformed`); `write_pack` self-verifies the
  staged pack (`EvidenceError::PackSelfCheck`), writes into a unique hidden sibling
  staging directory and atomically renames, refuses an existing target (including an
  empty directory/symlink), and cleans staging on any error; `verify_pack` rejects
  symlinked/non-regular manifest/media/PDF, caps `manifest.json` at 64 MiB, and streams
  media SHA-256 instead of unbounded reads; PDF verification requires a regular non-empty
  file with `%PDF-1.4` header, `%%EOF\n` trailer, matching creation/mod dates and cover
  export date, and cover/trailer markers for manifest SHA-256 (`Manifest SHA-256` and
  `/ID`), chain head, entry count and disclaimer (manifest/media remain authoritative; PDF
  is the rendered convenience copy); frontend clears export notices on tab switch,
  open/create, mutations and re-verify (including failures/errors) and warns that original
  photos keep embedded EXIF/GPS metadata; CLI test asserts missing-manifest failure. Full
  gate green: fmt, offline, docs, svelte-check 0/0, 92 frontend tests (14 files), vite
  build, clippy clean, cargo test workspace (app 31 unit + 1 acceptance, CLI 6, core 55,
  evidence 22), app build.
- 2026-12-25: M3 Task 7 — `docs/manual-test-m3.md` walkthrough (export, PDF, CLI `verify-pack`, tamper cases, reproducibility, read-only gate, cancel/error, empty vault, wording); updated `docs/architecture.md` (evidence format/manifest/PDF determinism/verify_pack/CLI/app UI/dependencies/testing), `docs/manual-test-m2.md` placeholder note, `docs/plan.md` M3 complete, `README.md` status + verify-pack usage, `scripts/check-docs.sh` required list. Full direct-equivalent gate green; real exported vault verified/tampered/missing-path via CLI binary; 18 evidence + 54 core + 6 CLI + 32 app tests + 88 frontend tests pass.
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
