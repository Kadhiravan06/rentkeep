# tenant-evidence — milestones

Date: 2026-12-23
Status: approved

Each milestone ends with `just check` passing, `docs/status.md` updated, and a commit (or
commits) in the repo. Detailed task cards live in `docs/plans/`.

## M0 — Bootstrap

Create the repo skeleton that makes every later session resumable by any AI.

- Rust workspace (`crates/core`, `crates/evidence`, `crates/cli`) with placeholder libs
  and `apps/app` placeholder.
- `justfile` with `just check` (fmt check, clippy `-D warnings`, tests, doc sanity) and
  `just fmt`.
- CI workflow running `just check` on Linux.
- `docs/`: design, PRD, architecture, milestones, ADRs, status ledger, plan index.
- Agent continuity: `AGENTS.md` resume protocol; `CLAUDE.md`/`GEMINI.md` pointers;
  GitHub access via `gh` CLI documented and GitHub MCP removed from project config.

Acceptance: `just check` passes on the empty workspace; a fresh agent can follow
`AGENTS.md` → `docs/status.md` → plan and know the next task without conversation
history.

## M1 — Core library and CLI

- `model`, `canonical` (canonical JSON + fixed vectors), `chain` (entry payload, hash
  with domain prefix, genesis), `store` (SQLite schema/migrations, rooms, append in a
  transaction, media dedupe, list entries), `verify` (chain + media), `search` (FTS5),
  `reminder`.
- Tamper tests: edit payload/body, scalar column disagreeing with payload, delete
  entry, truncate tail vs `meta.chain_head`, reorder seq, break prev_hash, replace media
  bytes, unsupported media magic → `verify` reports the first failing seq/reason.
- `crates/cli`: `verify-vault <path>` and `verify-pack <dir>` (pack parsing can land in
  M3 with a stub returning "not implemented" until then, or be finalised in M3).
- TDD tests for append ordering, timestamp fields, supersede, immutable entries, and
  media metadata (`filename`, `exif_captured_at` hint stored and returned; actual EXIF
  extraction lands with photo import in M2).

Acceptance: core tests and `verify-vault` work against generated vaults; all `just check`
passes.

## M2 — Desktop app (Linux)

- Tauri 2 app with Svelte 5 + Vite + TypeScript.
- Vault create/open, verification banner; rooms management; timeline with room/kind/
  text filter; add entry with photo picker/media, kind, room, occurred/recorded
  timestamps, supersedes; entry detail with hashes/photos; search; reminders list/CRUD
  with local notifications.
- No network calls; offline build runs on Linux desktop.

Acceptance: manual script — create vault, add rooms and photo entries, restart app and
see persisted data, tamper the SQLite file externally and see verification failure with
append/export blocked while viewing/search still work, search and reminders work;
`just check` passes.

## M3 — Evidence pack export and verification

- `crates/evidence`: manifest v1 build/parse, deterministic PDF rendering, pack directory
  writer, `verify_pack`.
- CLI `verify-pack` complete; in-app export action with date picker; export folder shows
  PDF + manifest + media.
- Tests: manifest and PDF bytes identical across two exports (same build/platform);
  verify passes on clean pack; fails when a payload, manifest, media byte, or chain link
  is altered; export refused on failed vault verification; PDF contains required wording
  (tamper-evident, disclaimer, no external anchoring limitation, verification
  instructions).

Acceptance: export a real vault from M2 and run `verify-pack` on the result; all tests
and `just check` pass.

## M4 — Android

- Tauri 2 Android project generated under `apps/app/src-tauri/gen/android`; build APK.
- Capture flow: camera/photo picker, entries/rooms on phone, reminders with Android local
  notifications.
- Vault transfer: live vault in app-private storage; explicit import/export copies via
  the system picker/share sheet; one-writer guidance shown in-app.
- Core remains free of Tauri dependencies; `just check` unchanged.

Acceptance: APK installs on an Android device/emulator; create vault, add entry with
camera photo, export pack and verify with CLI on desktop; vault transfer phone→desktop
works; no network permission used by app logic.

## M5 — Release

- Final app name availability check (crates.io, GitHub, Play, AUR); rename if needed.
- Packaging: Linux binaries/AppImage/deb via Tauri bundler, GitHub Release via `gh`/CI,
  AUR PKGBUILD (and Flatpak if time), Windows CI build, Android APK (Play listing
  deferred until ready).
- Versioning, license files, privacy statement, README, release notes, checksums.
- Ask before pushing tags/remotes or publishing.

Acceptance: tagged release artifacts reproducible from CI, checksums published, install
and verify instructions documented.
