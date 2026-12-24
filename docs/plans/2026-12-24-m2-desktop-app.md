# M2 Desktop App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the offline Linux desktop app (Tauri 2 + Svelte 5/Vite/TypeScript) over `crates/core`: create/open a vault, verification banner and fail-closed read-only gating, rooms, filterable timeline, photo entries with an EXIF capture-time hint, entry detail with hashes/photos, FTS search, reminders CRUD, and local notifications while the app is running.

**Architecture:** `apps/app/src-tauri` is a thin Tauri command layer (`lib.rs`) over a testable `Session` state machine that wraps one open `Vault` (core) and caches its latest `VerificationReport`. `Session` is the single gate: every mutation and the export gate re-run `verify()` and fail closed; reads/search remain available. `apps/app/src` is a Svelte 5 runes UI with no network calls, talking only to local Tauri commands and the dialog/notification plugins. DTOs are serialized camelCase across IPC and mirror the core payload (authoritative) plus unhashed room grouping and media hints.

**Tech Stack:** Rust stable (`tenant-evidence-core`), Tauri 2, `tauri-plugin-dialog`, `tauri-plugin-notification`, `serde`, `base64`, `thiserror`, `kamadak-exif`; Svelte 5, Vite 8, TypeScript 5.9, Vitest + jsdom + `@testing-library/svelte`; Rust `tempfile` + bundled `rusqlite` for tamper tests.

**Spec:** `docs/design.md`, `docs/architecture.md`, `docs/prd.md`, `docs/milestones.md` (M2).

## Global Constraints

- Offline by default; no network calls, no telemetry, no remote fonts/assets/URLs. App CSP blocks external origins; media previews are `data:` URLs from local bytes.
- Product language: "tamper-evident evidence record"; never "court-admissible"; UI and docs state the app gives no legal advice.
- `crates/core` stays free of Tauri dependencies; justfile/CI still use `just check`.
- `just` is not installed locally: run the recipe commands directly (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm --prefix apps/app run check`, `npm --prefix apps/app run test`, `npm --prefix apps/app run build`, `./scripts/check-offline.sh`, `./scripts/check-docs.sh`). `just check` must run the same set, and CI must install Node + `npm ci`.
- `cargo fmt`, clippy with `-D warnings`, and tests must pass at the end of every task; workspace lints forbid `unsafe`.
- New dependencies are limited to those recorded in `docs/adr/0006-m2-desktop-dependencies.md` (approved stack in ADR 0003): core adds `kamadak-exif = "0.6"`; app adds `tauri = "2"`, `tauri-build = "2"`, `tauri-plugin-dialog = "2"`, `tauri-plugin-notification = "2"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `base64 = "0.22"`, `thiserror = "2"`, `tenant-evidence-core = { path = "../../../crates/core" }`, dev `tempfile = "3"` and `rusqlite = { version = "0.32", features = ["bundled"] }`; frontend adds `@tauri-apps/api` ^2.13.0, `@tauri-apps/plugin-dialog` ^2.9.0, `@tauri-apps/plugin-notification` ^2.8.1, `svelte` ^5.63.0 and dev `@sveltejs/vite-plugin-svelte` ^7.4.0, `@tauri-apps/cli` ^2.13.1, `typescript` ~5.9.3, `vite` ^8.4.6, `vitest` ^5.1.2, `jsdom` ^31.3.0, `svelte-check` ^4.8.2, `@testing-library/svelte` ^5.4.2. Ask before adding anything else.
- Evidence pack export (manifest/PDF/pack) is M3; M2 implements and tests the fail-closed export gate and a visible blocked export control, not the pack writer.
- EXIF: read only `DateTimeOriginal` (tag `0x9003`) for an `exif_captured_at` hint and editable `occurred_at` prefill; ignore GPS and all other tags; never rewrite media bytes. EXIF has no timezone: naive camera time is interpreted as UTC for the hint and documented as editable.
- Room/entry/reminder timestamps are integer Unix milliseconds UTC; UI displays local time and converts `datetime-local` inputs in local time.
- Verification failure blocks all mutations (append, room CRUD, reminder CRUD) and export; viewing, entry detail, and search still work; never silently repair. `meta`/schema errors on open are errors, not a read-only session.
- Update `docs/status.md` before and after every task; commit at the end of every task on branch `m2-desktop-app`; do not push.

## Review Focus

- **Tamper while the app is already open:** external SQLite edits after a successful open must be caught by the next mutation/export-gate/focus refresh, update the visible report, and block with a read-only error instead of appending to a bad chain. (Pinned in Task 3 `session.rs` tests, Task 5 export-gate test, Task 10 App/acceptance tests.)
- **Missing, unreadable, or wrong-schema vault paths:** opening a missing/corrupt/unsupported path shows an error and never creates an empty file; creating over an existing file refuses and preserves it. (Pinned in Task 3 `session.rs` tests.)
- **Photo input edge cases and EXIF scope:** empty/truncated/non-image/renamed files are rejected without appending; originals stay byte-identical; absence of EXIF, malformed EXIF, and GPS/digitized-only EXIF yield no capture-time hint; EXIF capture time prefills an editable field; duplicate bytes dedupe. (Pinned in Task 1 `exif.rs`, Task 4 `media.rs`/`session.rs`, Task 7 `AddEntryForm.test.ts`.)
- **Unicode/control characters and time input boundaries:** titles, bodies, rooms, reminders with quotes/newlines/control chars/emoji round-trip through the session/UI; `datetime-local` rejects rolled-over dates and round-trips; `occurred_at` empty is null, not 0; reminders due exactly now notify, completed/future ones do not. (Pinned in Task 1 reminder test, Task 4 view test, Task 7 `time.test.ts`, Task 9 `reminders.test.ts`.)
- **Failed-verification read-only UX with corrupt rows:** the banner shows the first failing `seq` and reason; malformed payload rows surface `entriesError` instead of breaking the whole snapshot; viewing/search/detail still work; add/rooms/reminders/export controls are disabled and the backend rejects them; no silent repair. (Pinned in Task 3 snapshot test, Task 5 search/reminder tests, Task 7–9 panel tests, Task 10 App test.)

---

### Task 1: Core app-support additions (room grouping, reminder update, EXIF hint)

**Files:**
- Create: `crates/core/src/exif.rs`, `docs/adr/0006-m2-desktop-dependencies.md`
- Modify: `crates/core/src/model.rs`, `crates/core/src/store.rs`, `crates/core/src/reminder.rs`, `crates/core/src/lib.rs`, `crates/core/Cargo.toml`, `scripts/check-docs.sh`

**Interfaces:**
- Consumes: existing `Vault`, `Entry`, `Reminder`, `VaultError`.
- Produces:
  - `Entry` gains `pub room_id: Option<String>` (unhashed grouping metadata loaded from the `entries.room_id` column; content still from payload). `Vault::entries()` and `search_entries()` populate it; `append_entry` returns the room id it stored.
  - `impl Vault { pub fn update_reminder(&mut self, id: &str, title: &str, due_at: i64, entry_id: Option<&str>) -> Result<Reminder, VaultError> }` — validates non-empty trimmed title and linked entry existence, requires existing reminder id (`EntryNotFound(id)`), updates title/due/entry link without touching `completed_at` or chain state, returns the updated reminder.
  - `pub mod exif` re-exported as `pub use exif::read_exif_captured_at;` with `pub fn read_exif_captured_at(bytes: &[u8]) -> Option<i64>`: parses EXIF with `kamadak-exif`; returns Unix ms UTC from ASCII `DateTimeOriginal` (`YYYY:MM:DD HH:MM:SS`, trailing NUL allowed), rejecting invalid calendar dates/times (including 2026-02-29, month 13, hour 24), non-ASCII/malformed values, absent tag, and non-EXIF input. Reads no other tag.

- [ ] **Step 1: Add dependency and ADR**

In `crates/core/Cargo.toml` `[dependencies]` add `kamadak-exif = "0.6"`. Create `docs/adr/0006-m2-desktop-dependencies.md` (Status: accepted) recording the exact dependencies in Global Constraints and why each is needed (EXIF capture-time hint; Tauri dialog/notification plugins; serde/base64 IPC DTOs/data URLs; thiserror errors; Vitest/testing-library/svelte-check frontend checks). Add it to the required list in `scripts/check-docs.sh`.

- [ ] **Step 2: Write failing tests**

In `crates/core/src/store.rs` tests:
- `entries_expose_room_id_grouping_metadata`: append without room (`room_id == None`), and with a room (`room_id == Some(room.id)`); after renaming room, `entries()` still reports the same `room_id` and payload still has the old room name; `search_entries("Kitchen")` result has `room_id == Some(room.id)`.

In `crates/core/src/reminder.rs` tests:
- `update_reminder_changes_title_due_and_link`: create reminder + entry; update to title `"Inspection \"A\"\n😀"`, new due, `Some(entry.id)`; returns matching reminder with `completed_at == None`; list reflects it; complete it, update again, `completed_at` stays set; chain head unchanged.
- `update_reminder_validates_inputs`: blank title, missing reminder id, and missing linked entry id return errors and leave stored reminder unchanged.

In `crates/core/src/exif.rs` tests (helper builds a minimal TIFF/EXIF payload containing requested IFD tags; wrap in a minimal JPEG APP1 segment if the container reader requires JPEG):
```rust
#[test]
fn reads_datetime_original_as_utc_ms() {
    assert_eq!(read_exif_captured_at(&exif_with_datetime("2026:12:24 09:05:30")), Some(1_798_103_130_000));
    assert_eq!(read_exif_captured_at(&exif_with_datetime("2024:02:29 23:59:59")), Some(1_709_251_199_000));
}

#[test]
fn ignores_non_datetime_original_and_gps_only_exif() {
    assert_eq!(read_exif_captured_at(&exif_with_date_digitized_only("2026:12:24 09:05:30")), None);
    assert_eq!(read_exif_captured_at(&exif_with_gps_only()), None);
    assert_eq!(read_exif_captured_at(b"not an image"), None);
}

#[test]
fn rejects_invalid_or_malformed_exif_dates() {
    for bad in ["2026:13:01 00:00:00", "2026:02:29 00:00:00", "2026:12:24 24:00:00", "2026-12-24 09:05:30", "garbage"] {
        assert_eq!(read_exif_captured_at(&exif_with_datetime(bad)), None, "{bad}");
    }
    assert_eq!(read_exif_captured_at(&exif_with_datetime("2026:12:24 09:05:30")[..20]), None);
}
```

- [ ] **Step 3: Run tests, confirm failure**

Run: `cargo test -p tenant-evidence-core exif reminder entries_expose_room_id`
Expected: FAIL (missing function/module; `room_id` field absent).

- [ ] **Step 4: Implement**

Add `room_id` to `Entry` and load it in both entry queries + `append_entry` return. Add `update_reminder` following the existing validation style (`entry_id` existence check, trimmed non-empty title). Implement `exif.rs`: read container with `exif::Reader::new().read_from_container`, get `Tag::DateTimeOriginal` in `In::PRIMARY`, extract ASCII bytes, parse strictly, convert civil date to days since 1970 using the standard days-from-civil algorithm (`y -= m <= 2`, `era = floor(y/400)`, `yoe`, `doy`, `doe`), then `((days * 86400) + h*3600 + m*60 + s) * 1000`. Export from `lib.rs` and update `docs/architecture.md` only if needed for the field (final doc update in Task 10).

- [ ] **Step 5: Run core tests and commit**

Run: `cargo test -p tenant-evidence-core` — PASS; `cargo clippy -p tenant-evidence-core --all-targets -- -D warnings` — PASS. Update `docs/status.md`, then:

```bash
git add crates/core docs/adr/0006-m2-desktop-dependencies.md scripts/check-docs.sh docs/status.md
git commit -m "add core room grouping, reminder updates and exif capture-time hint"
```

---

### Task 2: Desktop app scaffold, frontend toolchain, just/CI wiring

**Files:**
- Create: `apps/app/index.html`, `apps/app/package.json`, `apps/app/package-lock.json` (generated), `apps/app/vite.config.ts`, `apps/app/svelte.config.js`, `apps/app/tsconfig.json`, `apps/app/src/main.ts`, `apps/app/src/app.css`, `apps/app/src/App.svelte`, `apps/app/src/App.test.ts`, `apps/app/src-tauri/Cargo.toml`, `apps/app/src-tauri/build.rs`, `apps/app/src-tauri/tauri.conf.json`, `apps/app/src-tauri/capabilities/default.json`, `apps/app/src-tauri/src/main.rs`, `apps/app/src-tauri/src/lib.rs`
- Modify: `Cargo.toml`, `justfile`, `.github/workflows/ci.yml`, `.gitignore`

**Interfaces:**
- Consumes: nothing at runtime yet.
- Produces:
  - Workspace member `apps/app/src-tauri`, package `tenant-evidence-app`, lib name `tenant_evidence_app_lib` (`crate-type = ["staticlib", "cdylib", "rlib"]`), binary `tenant-evidence-app`.
  - npm scripts in `apps/app`: `dev` (`vite`), `build` (`vite build`), `check` (`svelte-check --tsconfig ./tsconfig.json`), `test` (`vitest run`), `tauri` (`tauri`).
  - `just check` = `fmt-check offline-check web-check lint test docs-check`; `web-check` runs `npm --prefix apps/app run check`, `test`, `build` (build before cargo so `frontendDist` exists); `offline-check` runs `./scripts/check-offline.sh` (created in Task 10; in this task add the recipe only after Task 10? create a placeholder script now that exits 0? No: add `offline-check` in Task 10; this task makes `check: fmt-check web-check lint test docs-check`).
  - CI installs Node 22 + runs `npm ci --prefix apps/app` before `just check`.

- [ ] **Step 1: Write failing shell test**

`apps/app/src/App.test.ts`:
```ts
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';

describe('App shell', () => {
  it('shows the product name and required wording', () => {
    render(App);
    expect(screen.getByRole('heading', { name: /tenant-evidence/i })).toBeTruthy();
    expect(screen.getByText(/tamper-evident evidence record/i)).toBeTruthy();
    expect(screen.getByText(/not legal advice/i)).toBeTruthy();
  });
});
```

- [ ] **Step 2: Create configs and minimal files, then run test (RED)**

`package.json` dependencies/devDependencies use the exact ranges in Global Constraints. `vite.config.ts`: `svelte()` from `@sveltejs/vite-plugin-svelte` + `svelteTesting()` from `@testing-library/svelte/vite`, `defineConfig` from `vitest/config`, server port 1420 strictPort, watch ignoring `**/src-tauri/**`, `test: { environment: 'jsdom', include: ['src/**/*.test.ts'] }`. `tsconfig.json`: strict, `moduleResolution: "bundler"`, `lib: ["ES2022","DOM","DOM.Iterable"]`, `types: ["vite/client"]`, include `src/**/*.ts`, `src/**/*.svelte`, `vite.config.ts`. `apps/app/src-tauri/tauri.conf.json`:
```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "tenant-evidence",
  "version": "0.1.0",
  "identifier": "dev.tenantevidence.app",
  "build": {
    "beforeDevCommand": "npm run dev",
    "devUrl": "http://localhost:1420",
    "beforeBuildCommand": "npm run build",
    "frontendDist": "../dist"
  },
  "app": {
    "windows": [
      { "label": "main", "title": "tenant-evidence", "width": 1200, "height": 800, "minWidth": 900, "minHeight": 600 }
    ],
    "security": {
      "csp": "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost",
      "devCsp": "default-src 'self' 'unsafe-inline' data:; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost ws://localhost:1420 http://localhost:1420"
    }
  },
  "bundle": { "active": false }
}
```
`capabilities/default.json`: `identifier: "default"`, `windows: ["main"]`, permissions `["core:default", "dialog:default", "notification:default"]` (adjust names per generated plugin schemas if needed). `lib.rs` minimal:
```rust
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .run(tauri::generate_context!())
        .expect("error while running tenant-evidence");
}
```
`main.rs` calls `tenant_evidence_app_lib::run();`. Minimal `App.svelte` renders only the heading so the wording assertions fail. Install frontend deps (`npm --prefix apps/app install`) and commit the generated lockfile. Run `npm --prefix apps/app test` — FAIL on missing wording.
Potential Tauri build details: if `generate_context!`/`tauri-build` requires an icon or a different capability permission name, fix it in config (record a ledger ruling if it changes the plan) rather than generating binary assets or enabling bundling.

- [ ] **Step 3: Implement minimal shell and wire gates**

`App.svelte` with `<main><h1>tenant-evidence</h1><p>A local-first tamper-evident evidence record for renters. This app gives no legal advice.</p></main>`. Add `apps/app/dist/` to `.gitignore`. Add `web-check` recipe and order to `justfile`; add Node setup + `npm ci --prefix apps/app` to CI. `vite.config.ts` test config, `package.json` scripts. `apps/app/src-tauri/Cargo.toml` workspace lints; if Tauri macros cannot compile under `[lints] workspace` (`unsafe_code = "forbid"`), omit `[lints]` for the app crate and record a ruling (still forbid unsafe in our own code). Add `apps/app/src-tauri` to workspace members. `cargo fmt` them.

- [ ] **Step 4: Run gates and commit**

Run: `npm --prefix apps/app run test` — PASS; `npm --prefix apps/app run check` — PASS; `npm --prefix apps/app run build` — PASS; `cargo test -p tenant-evidence-app` — PASS; `cargo clippy --workspace --all-targets -- -D warnings` — PASS; `cargo fmt --all -- --check` — PASS (run `cargo fmt --all` if needed). Update status, then:

```bash
git add Cargo.toml Cargo.lock justfile .github/workflows/ci.yml .gitignore apps/app docs/status.md
git commit -m "scaffold tauri 2 + svelte 5 desktop app and web checks"
```

---

### Task 3: Session state machine: open/create/verify, read-only gate, rooms, snapshot

**Files:**
- Create: `apps/app/src-tauri/src/error.rs`, `views.rs`, `session.rs`
- Modify: `apps/app/src-tauri/src/lib.rs`, `apps/app/src-tauri/Cargo.toml`

**Interfaces:**
- Consumes: core `Vault`, `VaultError`, `VerificationReport`, `Room`, `Reminder`, `Entry`, `to_hex`, `from_hex_32`; existing Tauri plugins.
- Produces:
  - `AppError` (`thiserror::Error`): `Vault(#[from] VaultError)`, `NoVaultOpen`, `ReadOnly { seq: i64, reason: String }`, `InvalidMedia(String)`, `Io(#[from] std::io::Error)`. `Display` for `ReadOnly`: `"verification failed at entry {seq}: {reason}; the vault is read-only"`.
  - DTOs in `views.rs`, all `#[serde(rename_all = "camelCase")]`:
    - `VerificationView { ok: bool, entries_checked: u64, media_checked: u64, chain_head: String, failure_seq: Option<i64>, failure_reason: Option<String> }` with `from_report(&VerificationReport) -> Self` (`chain_head = to_hex(&report.chain_head)`; seq/reason from `first_failure`).
    - `RoomView { id, name, sort_order }`, `ReminderView { id, title, due_at, completed_at, entry_id }`, `MediaView { sha256, mime, byte_len, filename, exif_captured_at }`, `EntryView { seq, id, kind, title, body, occurred_at, recorded_at, room, room_id, supersedes_id, prev_hash, entry_hash, media }` with `from_entry(Entry) -> Self` deriving kind/title/body/occurred_at/recorded_at/room/supersedes_id from `entry.payload` (not columns), `room_id` from `entry.room_id`, hashes lowercase hex, and media from `entry.media` (`sha256` hex).
    - `VaultInfo { path, vault_id, created_at, entry_count, chain_head, verification, read_only }` (`chain_head` from stored `meta.chain_head`; `read_only = !verification.ok`; `entry_count = entries.len() as u64`).
    - `VaultSnapshot { info, rooms, entries, entries_error: Option<String>, reminders }`.
  - `Session` in `session.rs` (public for tests): `Session::new() -> Self`, `create_vault(&mut self, path: &str, now_ms: i64) -> Result<VaultSnapshot, AppError>`, `open_vault(&mut self, path: &str) -> Result<VaultSnapshot, AppError>`, `close_vault(&mut self)`, `verify_vault(&mut self) -> Result<VaultSnapshot, AppError>`, `snapshot(&self) -> Result<VaultSnapshot, AppError>`, `add_room(&mut self, name: &str) -> Result<VaultSnapshot, AppError>`, `rename_room(&mut self, room_id: &str, new_name: &str) -> Result<VaultSnapshot, AppError>`, `delete_room(&mut self, room_id: &str) -> Result<VaultSnapshot, AppError>`, `ensure_export_allowed(&mut self) -> Result<(), AppError>`.
  - `pub fn now_ms() -> i64` (Unix epoch milliseconds).
  - Behavior: `open_vault` = `Vault::open` + `verify`; if verify fails the session still opens read-only (viewing/search allowed). `create_vault` = `Vault::create` + `verify`. On open/create error, existing session state is unchanged. `snapshot` builds info (stored chain head via `chain_head_hex`), rooms, reminders, and entries; if `vault.entries()` errors (e.g. malformed payload), `entries = []` and `entries_error = Some(err.to_string())` rather than failing the snapshot. `verify_vault` re-runs `verify()`, updates the cached report, returns snapshot. Private `require_writable(&mut self)` re-runs `verify()`, updates the cached report, and returns `AppError::ReadOnly { seq, reason }` if `!ok`; `add_room/rename_room/delete_room` call it first. `ensure_export_allowed` calls `require_writable` and returns `Ok(())` when verified (Task 5 covers its test). `append_entry` (Task 4) also calls it.
  - Tauri commands in `lib.rs`, all `#[tauri::command(async)]` wrappers taking `State<'_, Mutex<Session>>`, returning `Result<T, String>` with `e.to_string()`: `create_vault(path)`, `open_vault(path)`, `close_vault() -> ()`, `verify_vault()`, `add_room(name)`, `rename_room(room_id, new_name)`, `delete_room(room_id)`. Managed state `Mutex::new(Session::new())`; register all handlers with `generate_handler!`. JS args are camelCase (`roomId`, `newName`).

- [ ] **Step 1: Write failing tests in `session.rs`**

```rust
fn temp_path() -> (tempfile::TempDir, String) { /* vault.sqlite3 under tempdir */ }

#[test]
fn create_and_open_round_trip_metadata_and_rooms() {
    // Session::new -> create_vault(&path, 1_000) gives info: path, created_at 1000,
    // entry_count 0, chain_head 64 zeros, read_only false, verification.ok true,
    // uuid-parseable vault_id; snapshot rooms empty.
    // Add "Kitchen" and "Bathroom" -> snapshot rooms order 0,1.
    // rename_room + delete_room work; duplicate/blank/missing return errors.
    // Drop Session, new Session::open_vault(&path) -> rooms persisted, vault_id same.
}

#[test]
fn open_missing_path_errors_without_creating_a_file() {
    // open_vault(missing) -> Err(AppError::Vault(VaultError::Io(e)) with NotFound)
    // assert !Path::new(&path).exists(); snapshot() -> Err(NoVaultOpen).
}

#[test]
fn create_refuses_existing_vault_without_overwriting() {
    // create path, append room "Kitchen"; second Session create_vault(path) -> Err Vault(AlreadyExists);
    // original vault still opens with Kitchen.
}

#[test]
fn open_rejects_unsupported_schema() {
    // create via core, raw sqlite UPDATE meta schema_version='99'; open_vault -> Err Vault(UnsupportedSchema("99")).
}

#[test]
fn external_tamper_is_caught_on_next_mutation_and_blocks_writes() {
    // create, add_room("Kitchen"), append... (in Task 3 use core Vault via path? simpler: create via Session,
    // add room; tamper via raw sqlite UPDATE meta SET value='ff..' WHERE key='chain_head' (or rooms? no chain)
    // Actually tamper meta chain_head to 64 f's while session open (empty vault head had been zeros).
    // session.add_room("Bathroom") -> Err(AppError::ReadOnly { seq: 0, .. });
    // snapshot.info.read_only == true, verification.failure_seq == Some(0), failure_reason contains "chain head";
    // rooms still ["Kitchen"]; snapshot.entries is still Ok (empty).
    // verify_vault() -> snapshot still read_only with same failure; no repair.
}

#[test]
fn malformed_payload_does_not_break_snapshot_and_reports_read_only() {
    // create vault + add entry via core Vault (drop vault), raw SQLite:
    // UPDATE entries SET payload_json='not json' WHERE seq=1;
    // Session::open_vault -> Ok(snapshot), read_only true, failure_seq Some(1),
    // failure_reason contains "canonical"; snapshot.entries_error is Some(_); entries empty.
}

#[test]
fn close_clears_session() {
    // create -> close_vault -> snapshot Err(NoVaultOpen); open_vault works again.
}
```

Also test `json serialization uses camelCase` in `views.rs` (serialize a `VerificationView` / `RoomView` to `serde_json::Value`, assert keys `entriesChecked`, `sortOrder`).

- [ ] **Step 2: Run tests, confirm failure**

Run: `cargo test -p tenant-evidence-app`
Expected: FAIL (modules/items missing).

- [ ] **Step 3: Implement error/views/session and command wrappers**

Follow Interfaces. Borrow-checker pattern for updating cached report before returning `ReadOnly`: compute `{ let report = vault.verify()?; let failure = report.first_failure.as_ref().map(|f| (f.seq, f.reason.to_string())); self.open.as_mut().unwrap().verification = report; ... }`. `snapshot()` builds `VaultInfo` from `vault.vault_id()?`, `vault.created_at()?`, `vault.chain_head_hex()?`, cached verification; rooms/reminders via `?`; entries with graceful error capture. Add `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `thiserror = "2"` to app deps now.

- [ ] **Step 4: Run tests/gates and commit**

Run: `cargo test -p tenant-evidence-app` — PASS; `npm --prefix apps/app run build`; `cargo clippy --workspace --all-targets -- -D warnings` — PASS. Update status, then:

```bash
git add apps/app/src-tauri docs/status.md
git commit -m "add vault session, verification gate and room commands"
```

---

### Task 4: Session entries, media import/EXIF, photo fetch and payload-derived views

**Files:**
- Create: `apps/app/src-tauri/src/media.rs`
- Modify: `apps/app/src-tauri/src/views.rs`, `session.rs`, `lib.rs`, `Cargo.toml`, `docs/status.md`

**Interfaces:**
- Consumes: core `NewEntry`, `EntryKind`, `AddMedia`, `detect_image_mime`, `from_hex_32`, `read_exif_captured_at`, `Vault::append_entry`, `Vault::get_media`; Task 3 `AppError`/DTOs/`Session`.
- Produces:
  - `NewEntryInput` (`Deserialize`, camelCase): `kind: String`, `room_id: Option<String>`, `title: String`, `body: String`, `occurred_at: Option<i64>`, `supersedes_id: Option<String>`, `media_paths: Vec<String>` (`#[serde(default)]` on `media_paths` for safety).
  - `MediaDraft` (`Serialize`, camelCase): `path: String`, `filename: Option<String>`, `mime: String`, `byte_len: u64`, `exif_captured_at: Option<i64>`, `preview_data_url: String`.
  - `MediaData` (`Serialize`, camelCase): `sha256: String`, `mime: String`, `byte_len: u64`, `data_url: String`.
  - `media.rs`:
    - `pub fn read_media_file(path: &str) -> Result<AddMedia, AppError>` — read file bytes; reject if `detect_image_mime` is `None` with `AppError::InvalidMedia(format!("{path}: unsupported media type (only JPEG, PNG and WebP photos are accepted)"))`; filename = last path component lossy UTF-8 string (or `None`); `exif_captured_at = read_exif_captured_at(&bytes)`; bytes untouched.
    - `pub fn inspect_media_file(path: &str) -> Result<MediaDraft, AppError>` — same read/validation/EXIF; `preview_data_url = data_url(mime, &bytes)`.
    - `pub fn data_url(mime: &str, bytes: &[u8]) -> String` — `format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))`.
  - `Session` additions:
    - `append_entry(&mut self, input: NewEntryInput, now_ms: i64) -> Result<VaultSnapshot, AppError>` — `require_writable`; parse kind via `EntryKind::parse` else `VaultError::Validation("unknown entry kind: ...")`; read every media path via `read_media_file` (all before append; any error leaves vault untouched); build `NewEntry { recorded_at: now_ms, ... }`; `vault.append_entry`; re-run `vault.verify()` and store report; return snapshot.
    - `get_media(&self, sha256_hex: &str) -> Result<MediaData, AppError>` — requires open vault; parse hex (`InvalidHex`), `vault.get_media`, detect mime from bytes (fallback `"application/octet-stream"`), return data URL; allowed in read-only mode.
    - `inspect_media(&self, paths: &[String]) -> Result<Vec<MediaDraft>, AppError>` — map `inspect_media_file`; works without a vault open (pure local file inspection).
  - Tauri commands: `append_entry(input: NewEntryInput)`, `get_media(sha256: String)`, `inspect_media(paths: Vec<String>)`. JS args camelCase (`input`, `sha256`, `paths`).

- [ ] **Step 1: Write failing tests**

`media.rs` tests:
- `inspect_returns_preview_and_metadata_for_jpeg`: write valid JPEG-sig bytes `[0xFF,0xD8,0xFF,0xE0,1,2,3]` to `Photo \"A\".JPG`; draft mime `image/jpeg`, `byte_len == 7`, filename exact, `exif_captured_at == None`, `preview_data_url` starts `data:image/jpeg;base64,` and base64-decoded bytes equal original bytes.
- `inspect_reads_exif_datetime_original_hint_without_changing_bytes`: write EXIF JPEG fixture (built in test) with DateTimeOriginal `2026:12:24 09:05:30`; draft `exif_captured_at == Some(1_798_103_130_000)`; `read_media_file` returns original bytes exactly and same hint; file on disk unchanged (compare bytes).
- `inspect_rejects_non_image_empty_and_truncated_files`: `.jpg` containing `hello` -> `Err(AppError::InvalidMedia(_))`; empty file -> InvalidMedia; `[0xFF,0xD8]` -> InvalidMedia; missing path -> Err; error message for unsupported includes path.

`session.rs` tests:
- `append_entry_stores_media_and_payload_derived_view`: create + room "Kitchen"; write JPEG file; `append_entry` with kind `condition`, room id, title `"Move-in \"A\"\n😀"`, body `"Wall café"`, occurred `Some(1_700_000_000_000)`, media path, now `1_700_000_010_000`; snapshot entries length 1; view kind/title/body/occurredAt/recordedAt==now/room `"Kitchen"`/roomId==room.id/supersedesId null; `prevHash` 64 zeros; `entryHash` 64 hex; media[0] filename/mime/byteLen/sha256/exifCapturedAt; snapshot info entryCount 1; chain_head matches entryHash; verification ok.
- `append_entry_dedupes_identical_media_and_rejects_bad_input_atomically`: append same photo path twice -> both entries reference same sha256; blank title, unknown kind, missing roomId, missing supersedesId, unsupported media file all return Err and leave entry_count, chain_head, verification unchanged; `get_media` for bad hex -> Err, unknown sha -> Err(MediaNotFound), valid sha -> MediaData with correct mime/byteLen/dataUrl decoding to original bytes.
- `get_media_and_entries_remain_readable_after_verification_failure`: after entry, tamper column `body` externally; `verify_vault` -> read_only true; `snapshot.entries[0].body` is the payload body (not tampered column); `get_media` still returns bytes; `append_entry` -> Err(ReadOnly); `entries_error` None.
- `views.rs` test: `EntryView::from_entry` derives fields from payload even when columns differ (construct via tamper or direct Entry with payload values; assert no reliance on columns) and serializes camelCase keys (`roomId`, `occurredAt`, `entryHash`, `supersedesId`, `byteLen`).

- [ ] **Step 2: Run tests, confirm failure**

Run: `cargo test -p tenant-evidence-app media`
Expected: FAIL (missing module/items).

- [ ] **Step 3: Implement and add deps**

Add `base64 = "0.22"` to app `Cargo.toml`. Implement `media.rs`, DTO conversions, session methods, command wrappers + handler registration.

- [ ] **Step 4: Run tests/gates and commit**

Run: `cargo test -p tenant-evidence-app` — PASS; `cargo clippy --workspace --all-targets -- -D warnings`; `npm --prefix apps/app run build` — PASS (dist needed for app crate). Update status, then:

```bash
git add apps/app/src-tauri docs/status.md
git commit -m "add entry append, media import, exif hint and photo fetch"
```

---

### Task 5: Session search, reminder CRUD, export gate and acceptance integration test

**Files:**
- Modify: `apps/app/src-tauri/src/session.rs`, `apps/app/src-tauri/src/lib.rs`, `docs/status.md`
- Create: `apps/app/src-tauri/tests/acceptance.rs`

**Interfaces:**
- Consumes: Task 3/4 `Session`/DTOs/`AppError`; core `search_entries`, `create_reminder`, `update_reminder`, `complete_reminder`, `delete_reminder`.
- Produces:
  - `Session::search_entries(&self, query: &str) -> Result<Vec<EntryView>, AppError>` — open vault required; returns FTS matches as `EntryView`s ascending seq; blank query returns empty; allowed in read-only mode.
  - `Session::create_reminder(&mut self, title: &str, due_at: i64, entry_id: Option<&str>) -> Result<VaultSnapshot, AppError>`
  - `Session::update_reminder(&mut self, id: &str, title: &str, due_at: i64, entry_id: Option<&str>) -> Result<VaultSnapshot, AppError>`
  - `Session::complete_reminder(&mut self, id: &str, completed_at: i64) -> Result<VaultSnapshot, AppError>`
  - `Session::delete_reminder(&mut self, id: &str) -> Result<VaultSnapshot, AppError>` — all four call `require_writable`, delegate to core, re-verify (no change expected), return snapshot.
  - Tauri commands `search_entries(query)`, `create_reminder(title, due_at, entry_id)`, `update_reminder(id, title, due_at, entry_id)`, `complete_reminder(id, completed_at)`, `delete_reminder(id)` (JS args camelCase `dueAt`, `entryId`, `completedAt`). `ensure_export_allowed` stays a Session method (M3 command will call it).

- [ ] **Step 1: Write failing tests**

`session.rs` tests:
- `search_finds_entries_by_title_body_room_and_handles_blank` (also blank returns `[]`, punctuation query `"tap ("` is Ok, results are EntryViews ascending seq); `search_works_when_read_only` (tamper, verify -> read_only, `search_entries("Kitchen")` still finds entry).
- `reminders_crud_through_session`: create two (due 2000, 1000) snapshot ordered 1000 first; update title/due/link; complete with `now`; delete; errors for blank title/missing id/missing entry id; chain_head unchanged; unicode title `"Inspect \"A\"\n😀"` stored verbatim.
- `reminders_blocked_when_read_only`: tamper chain_head on empty/one-entry vault -> create/update/complete/delete return `AppError::ReadOnly` and snapshot reminders unchanged.
- `ensure_export_allowed_reflects_verification`: clean vault -> `Ok(())`; external tamper -> `Err(AppError::ReadOnly { .. })` and snapshot read_only true.
- `every_command_without_vault_returns_no_vault_open`: append/search/reminders/rooms/export_gate -> `Err(AppError::NoVaultOpen)` (except inspect_media).

`tests/acceptance.rs` (uses only public `tenant_evidence_app_lib::session::Session`, views/error; temp files; raw `rusqlite` for tamper) — write this together with the session tests and watch it fail to compile before implementing:
- `desktop_backend_acceptance_flow`: create vault; add rooms Kitchen/Bathroom; append photo condition entry (room Kitchen, JPEG file) and repair_request entry superseding it; drop session; reopen via `open_vault` -> entry_count 2, rooms 2, media present, photo fetch returns same bytes, verification ok; create reminder + search finds Kitchen entries; tamper `UPDATE entries SET body='changed' WHERE seq=1` with raw SQLite; `verify_vault` -> read_only true, failure at entry 1 with body mismatch; `append_entry` -> ReadOnly and entry_count stays 2; `create_reminder`/`add_room` -> ReadOnly; `ensure_export_allowed` -> ReadOnly; `search_entries("Kitchen")` still returns entries; snapshot entries still viewable; `get_media` still returns photo bytes; no silent repair (repeated `verify_vault` still fails and check `meta.chain_head` unchanged from before tamper).

- [ ] **Step 2: Run tests, confirm failure**

Run: `cargo test -p tenant-evidence-app`
Expected: FAIL (missing methods/commands).

- [ ] **Step 3: Implement session methods and commands**

- [ ] **Step 4: Run tests/gates and commit**

Run: `cargo test -p tenant-evidence-app` — PASS; clippy + frontend build PASS. Update status, then:

```bash
git add apps/app/src-tauri docs/status.md
git commit -m "add session search, reminder crud, export gate and acceptance test"
```

---

### Task 6: Frontend foundation: API client, vault gate, verification banner, vault header, last-vault restore

**Files:**
- Create: `apps/app/src/lib/types.ts`, `api.ts`, `dialogs.ts`, `components/VaultGate.svelte`, `components/VerificationBanner.svelte`, `apps/app/src/lib/api.test.ts`, `components/VerificationBanner.test.ts`
- Modify: `apps/app/src/App.svelte`, `app.css`, `App.test.ts`, `docs/status.md`

**Interfaces:**
- Consumes: Rust command names/DTO shapes from Tasks 3–5.
- Produces:
  - `types.ts` interfaces matching camelCase DTOs: `VerificationView`, `RoomView`, `MediaView`, `EntryView`, `ReminderView`, `VaultInfo`, `VaultSnapshot`, `MediaData`, `MediaDraft`, `NewEntryInput`, `ReminderLink = string | null`.
  - `api.ts` thin `invoke` wrappers (import `{ invoke } from '@tauri-apps/api/core'`), exact command names: `createVault(path)`, `openVault(path)`, `closeVault()`, `verifyVault()`, `addRoom(name)`, `renameRoom(roomId, newName)`, `deleteRoom(roomId)`, `appendEntry(input: NewEntryInput)`, `getMedia(sha256)`, `inspectMedia(paths)`, `searchEntries(query)`, `createReminder(title, dueAt, entryId)`, `updateReminder(id, title, dueAt, entryId)`, `completeReminder(id, completedAt)`, `deleteReminder(id)`. Args passed as camelCase objects (`{ roomId, newName }`, `{ input }`, `{ sha256 }`, `{ paths }`, `{ dueAt, entryId }`, `{ completedAt }`). Errors converted to `Error(String(err))` in one `call` helper so components display clean messages.
  - `dialogs.ts`: `pickVaultToOpen()`, `pickVaultToCreate()`, `pickMediaPaths()` wrapping `open`/`save` from `@tauri-apps/plugin-dialog`: open vault filter `{ name: 'tenant-evidence vault', extensions: ['sqlite3', 'db'] }`, save default filters + title `'Create vault'`, media multiple true filter photos `['jpg','jpeg','png','webp']`; return `string | null` / `string[]` (cancel -> null/[]).
  - `VerificationBanner.svelte` props `{ verification: VerificationView; onrecheck: () => void }`: when `ok`, renders status `Verification passed: {entriesChecked} entries, {mediaChecked} media checked`; when failed renders `role="alert"` prominent banner `Verification failed at entry {failureSeq}: {failureReason}. The vault is now read-only: adding entries, changing rooms or reminders, and export are blocked. Viewing and search still work.` plus `Re-verify` button calling `onrecheck`; no dismiss.
  - `VaultGate.svelte` props `{ busy: boolean; error: string | null; onopen: () => void; oncreate: () => void }`: welcome screen, heading `tenant-evidence`, wording `tamper-evident evidence record`, `not legal advice`, `Open vault`, `Create vault` buttons (disabled while busy), error alert if error.
  - `App.svelte` state/actions:
    - `LAST_VAULT_KEY = 'tenant-evidence:last-vault-path'` exported from `api.ts` or `dialogs.ts` (use `export const LAST_VAULT_KEY = 'tenant-evidence:last-vault-path'` in `api.ts`).
    - State `snapshot: VaultSnapshot | null`, `error`, `notice`, `busy`, `activeTab: 'timeline'|'rooms'|'search'|'reminders'`, `selectedEntry`, `addingEntry`.
    - Gate buttons call dialogs then `createVault`/`openVault`; on success set snapshot + `localStorage.setItem(LAST_VAULT_KEY, path)`. On mount, if storage has path, attempt `openVault(path)`; on error show gate with error and remove the key (do not create a missing vault).
    - Header when vault open: path, vault id, entry count, stored chain head (full hex with monospace), `Re-verify` (calls `verifyVault`), `Close vault` (calls `closeVault`, clears snapshot/localStorage/selection), an `Export full evidence pack` button that is disabled when `snapshot.info.readOnly` and otherwise sets notice `Evidence pack export is implemented in M3.` (no fake export).
    - `<svelte:window onfocus={...} />` re-verifies when window gains focus while a vault is open.
    - `applyMutation(p)` helper: sets busy/error, awaits snapshot-returning API call, updates snapshot, clears notice; on error sets `error` and if a vault is open calls `verifyVault` to refresh read-only state (ignore refresh errors). Tab nav buttons Timeline/Rooms/Search/Reminders.
  - Tests:
    - `VerificationBanner.test.ts`: ok shows passed counts; failure renders alert with seq/reason/read-only/export wording and no dismiss button; clicking Re-verify calls callback (using `vi.fn()`).
    - `api.test.ts`: `vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))`; assert `createVault('/x')` invokes `'create_vault'` with `{ path: '/x' }`, `renameRoom('r1','Kitchen')` with `{ roomId: 'r1', newName: 'Kitchen' }`, `appendEntry({...})` with `{ input: ... }`, `updateReminder('id','t',5,'e')` with `{ id:'id', title:'t', dueAt:5, entryId:'e' }`; rejected invoke becomes `Error` with message.
    - `App.test.ts` (mocking `./lib/api` and `./lib/dialogs`, clearing `localStorage` each test): shell wording test stays; `opens a vault from the gate, stores last path and shows info`; `auto-opens the last vault from localStorage`; `shows the failure banner and blocks export for a failed snapshot` (mock snapshot with `verification.ok=false`, `readOnly=true`; alert visible; export button disabled). `openVault`/`createVault` mocks return `VaultSnapshot` fixtures.

- [ ] **Step 1: Write failing tests** (`VerificationBanner.test.ts`, `api.test.ts`, updated `App.test.ts`); add fixture helpers inline or in `src/lib/test-fixtures.ts` (test-only, not imported by app code beyond types) for snapshots/entries.
- [ ] **Step 2: Run `npm --prefix apps/app run test` — FAIL (missing modules/components).**
- [ ] **Step 3: Implement types/api/dialogs/components and wire App shell.**
- [ ] **Step 4: Run `npm --prefix apps/app run test`, `check`, `build` — PASS.** Update status, commit:

```bash
git add apps/app/src docs/status.md
git commit -m "add frontend api, vault gate and verification banner"
```

---

### Task 7: Timeline with filters, entry detail with hashes/photos, add-entry form with photo picker/EXIF prefill

**Files:**
- Create: `apps/app/src/lib/filters.ts`, `apps/app/src/lib/time.ts`, `components/Timeline.svelte`, `components/EntryDetail.svelte`, `components/AddEntryForm.svelte`, `apps/app/src/lib/filters.test.ts`, `time.test.ts`, `components/Timeline.test.ts`, `EntryDetail.test.ts`, `AddEntryForm.test.ts`
- Modify: `apps/app/src/App.svelte`, `app.css`, `App.test.ts`, `docs/status.md`

**Interfaces:**
- Consumes: Task 6 `api`/`types`/App state; Rust `getMedia`, `appendEntry`; `dialogs.pickMediaPaths`, `api.inspectMedia`.
- Produces:
  - `filters.ts`: `export interface TimelineFilter { roomId: string | null; kind: string | null; text: string }`; `export const ENTRY_KINDS = ['condition','repair_request','communication','note'] as const`; `export const KIND_LABELS: Record<string,string>` (`Condition`, `Repair request`, `Communication`, `Note`); `export function filterEntries(entries: EntryView[], filter: TimelineFilter): EntryView[]` — room filter matches `entry.roomId === filter.roomId`; kind exact; text trimmed lowercase substring of title/body/`room ?? ''`; preserves seq order; empty/null filters return all.
  - `time.ts`: `formatTimestamp(ms: number): string` -> local `YYYY-MM-DD HH:mm` (`—` if not finite); `msToDatetimeLocal(ms: number): string` -> local `YYYY-MM-DDTHH:mm`; `datetimeLocalToMs(value: string): number | null` -> parses `YYYY-MM-DDTHH:mm` (optional `:ss`), validates the constructed `Date` components round-trip (reject 2026-02-31, month 13, etc.), returns null for empty/invalid; `formatBytes(n: number): string` (`7 B`, `1.5 KB`, `2.0 MB`).
  - `Timeline.svelte` props `{ entries: EntryView[]; rooms: RoomView[]; readOnly: boolean; onselect: (entry: EntryView) => void; onadd: () => void }`: filters row (room select `All rooms`, kind select `All kinds`, text input `Filter timeline`), `Add entry` button disabled when `readOnly` (with title `Verification failed` when readOnly), list showing seq, kind label, title, room snapshot or `No room`, recorded time, photo count, short hash; empty state `No entries match.`; clicking an entry calls `onselect`.
  - `EntryDetail.svelte` props `{ entry: EntryView; onclose: () => void }`: shows kind/title/body/room/timestamps/supersedes id if any, full lowercase `Previous hash` and `Entry hash` in monospace, photos loaded via `getMedia(media.sha256)` into `<img src={dataUrl}>` with alt filename/`Entry photo`, sha256, byte length, exif hint if present; per-photo load error text; on entry change reload; close button.
  - `AddEntryForm.svelte` props `{ rooms: RoomView[]; entries: EntryView[]; readOnly: boolean; onsubmit: (input: NewEntryInput) => Promise<void> | void; oncancel: () => void }`: fields kind, room (optional), title, body, occurred_at (`datetime-local` optional), supersedes (optional entry select), photos button `Add photos` (disabled readOnly; calls `pickMediaPaths` then `inspectMedia`, stores drafts, shows preview thumbnails, filename/size, remove button per photo); if picker/inspect rejects show form error; after inspecting, if occurred_at empty and a draft has `exifCapturedAt != null`, set it via `msToDatetimeLocal(first)` and show note `Capture time prefilled from photo EXIF; edit if needed.`; submit validates trimmed non-empty title and valid occurred_at (if non-empty -> `datetimeLocalToMs` else null) showing inline error and not calling onsubmit; builds `{ kind, roomId: room || null, title, body, occurredAt, supersedesId: supersedes || null, mediaPaths: drafts.map(d => d.path) }`; awaits onsubmit, catches rejection into form error; `Save entry` disabled when readOnly/busy; `Cancel`.
  - App wiring: Timeline tab renders `Timeline`; clicking Add sets `addingEntry=true` and shows `AddEntryForm` (onsubmit calls `appendEntry(input)` via `applyMutation` and closes on success); clicking entry sets `selectedEntry`; `EntryDetail` shown when selected (with close clearing selection); refresh selected entry from new snapshot after mutation if still present. Read-only passes to Timeline/AddEntryForm.

- [ ] **Step 1: Write failing tests**

`filters.test.ts`: all/filters combinations; null/whitespace text; case-insensitive text across title/body/room; preserves order; room filter uses `roomId` not snapshot room name.

`time.test.ts`: use local `new Date(2026, 11, 24, 9, 5).getTime()`; `formatTimestamp` -> `'2026-12-24 09:05'`; `msToDatetimeLocal` same ms -> `'2026-12-24T09:05'`; `datetimeLocalToMs(msToDatetimeLocal(ms)) === ms`; `datetimeLocalToMs('2026-02-29T10:00') -> null` (2026 non-leap); `datetimeLocalToMs('2026-13-01T10:00') -> null`; `datetimeLocalToMs('') -> null`; `datetimeLocalToMs('2024-02-29T23:59')` is a finite number; `formatBytes` examples.

`Timeline.test.ts`: renders entries and kind labels; room select filters to one entry; kind select filters; text input `"tap"` filters by body/title; no matches shows `No entries match.`; Add entry disabled when `readOnly` and clicking entry calls `onselect` with entry.

`EntryDetail.test.ts` (mock `../lib/api` `getMedia`): renders hashes, body, timestamps, supersedes; photo `<img>` appears with mocked data URL; shows media error text when `getMedia` rejects (use `vi.waitFor`/`findBy...`).

`AddEntryForm.test.ts` (mock `../lib/dialogs` `pickMediaPaths`, `../lib/api` `inspectMedia`): picker returns `['/tmp/p.jpg','/tmp/q.png']`, inspect returns two drafts (second or first has `exifCapturedAt: 1798103130000`); after clicking Add photos, previews and filenames render and occurred_at value equals `msToDatetimeLocal(1798103130000)` and prefilled note appears; editing occurred_at then submitting calls onsubmit with exact `NewEntryInput` (`mediaPaths` both, kind/room/title/body/occurredAt/supersedesId); readOnly disables Add photos and Save entry; blank title blocks submit; invalid occurred_at (typed via fireEvent) blocks submit and shows error; inspect rejection shows error without crash.

`App.test.ts` additions (mock api/dialogs): verified snapshot with one entry shows entry title in Timeline; `read-only snapshot still shows entries and disables Add entry` (tampered snapshot -> alert visible, entry title visible, Add entry button disabled); clicking entry shows detail hashes (mock getMedia resolve).

- [ ] **Step 2: Run tests — FAIL.**
- [ ] **Step 3: Implement filters/time/components and App wiring.**
- [ ] **Step 4: Run `npm --prefix apps/app run test`, `check`, `build` — PASS; clippy/test/build gates.** Update status, commit:

```bash
git add apps/app/src docs/status.md
git commit -m "add timeline, entry detail and photo entry form"
```

---

### Task 8: Rooms management and search panels

**Files:**
- Create: `apps/app/src/components/RoomsPanel.svelte`, `components/SearchPanel.svelte`, `components/RoomsPanel.test.ts`, `components/SearchPanel.test.ts`
- Modify: `apps/app/src/App.svelte`, `app.css`, `App.test.ts`, `docs/status.md`

**Interfaces:**
- Consumes: Task 6 `api`, Task 7 `Timeline`/`EntryDetail`; snapshot `rooms`/`entries`.
- Produces:
  - `RoomsPanel.svelte` props `{ rooms: RoomView[]; readOnly: boolean; onadd: (name: string) => Promise<void> | void; onrename: (id: string, name: string) => Promise<void> | void; ondelete: (id: string) => Promise<void> | void }`: add form `New room name` + `Add room` (disabled readOnly, ignores blank trimmed); list each room with inline `Rename` -> input + `Save`/`Cancel`, `Delete` button; all mutation buttons disabled when readOnly with title `Verification failed`; catches callback rejection into a panel error alert and keeps form state so user can retry; empty state `No rooms yet.`.
  - `SearchPanel.svelte` props `{ onsearch: (query: string) => Promise<EntryView[]>; onselect: (entry: EntryView) => void }`: form with `Search timeline` input + `Search` button; works regardless of read-only; blank query clears results without calling `onsearch`; shows `No results.` after a completed empty search; renders result title/kind/room/seq and clicking calls `onselect`; rejected search shows error alert.
  - App wiring: Rooms tab renders `RoomsPanel` with `addRoom`/`renameRoom`/`deleteRoom` via `applyMutation`; Search tab renders `SearchPanel` with `onsearch = searchEntries` and `onselect = entry => selectedEntry = entry`.

- [ ] **Step 1: Write failing tests**

`RoomsPanel.test.ts`: renders names; add input + click calls `onadd('Kitchen')` trimmed and clears input; blank/whitespace add does not call; `readOnly` disables add/rename/delete (assert `disabled`); rename flow shows input, save calls `onrename(id, newName)`, cancel hides; delete calls `ondelete(id)`; rejected callback shows error alert.

`SearchPanel.test.ts`: typing `"tap"` + submit calls `onsearch('tap')` and renders returned results; clicking a result calls `onselect(entry)`; blank submit does not call and clears; empty result shows `No results.`; rejection shows error; works with no readOnly prop.

`App.test.ts` additions: with mocked api, Rooms tab shows rooms and adding a room calls `addRoom` and updates snapshot; when snapshot read-only, Rooms tab add disabled and Search tab still searches (mock `searchEntries` resolves entry and result title renders, clicking result opens detail).

- [ ] **Step 2: Run tests — FAIL.**
- [ ] **Step 3: Implement panels and App tab wiring.**
- [ ] **Step 4: Run web gates + clippy/build — PASS.** Update status, commit:

```bash
git add apps/app/src docs/status.md
git commit -m "add rooms management and search panels"
```

---

### Task 9: Reminders panel and local notifications while running

**Files:**
- Create: `apps/app/src/lib/reminders.ts`, `apps/app/src/lib/notifications.ts`, `components/RemindersPanel.svelte`, `apps/app/src/lib/reminders.test.ts`, `notifications.test.ts`, `components/RemindersPanel.test.ts`
- Modify: `apps/app/src/App.svelte`, `app.css`, `App.test.ts`, `docs/status.md`

**Interfaces:**
- Consumes: Task 6 `api`/`types`, Task 7 `time.ts`, Task 8 `applyMutation`; `@tauri-apps/plugin-notification` (`isPermissionGranted`, `requestPermission`, `sendNotification`).
- Produces:
  - `reminders.ts`: `export function dueReminders(reminders: ReminderView[], nowMs: number, notified: ReadonlySet<string>): ReminderView[]` — incomplete (`completedAt === null`), `dueAt <= nowMs`, id not in notified; preserves list order (backend sorted due_at asc).
  - `notifications.ts`: `export async function ensureNotificationPermission(): Promise<boolean>` — `isPermissionGranted()`, else `requestPermission() === 'granted'`; errors -> false. `export async function dispatchDueReminders(reminders: ReminderView[], nowMs: number, notified: Set<string>, getPermission: () => Promise<boolean> = ensureNotificationPermission): Promise<string[]>` — compute due; if none return `[]` without asking permission; if permission false return `[]` (do not mark); else for each due call `sendNotification({ title: 'tenant-evidence reminder', body: r.title })`, add id to `notified`, return ids sent. Export `NOTIFY_INTERVAL_MS = 30_000`.
  - `RemindersPanel.svelte` props `{ reminders: ReminderView[]; entries: EntryView[]; readOnly: boolean; oncreate: (title: string, dueAt: number, entryId: string | null) => Promise<void> | void; onupdate: (id: string, title: string, dueAt: number, entryId: string | null) => Promise<void> | void; oncomplete: (id: string) => Promise<void> | void; ondelete: (id: string) => Promise<void> | void }`: form with title input, due_at `datetime-local` (default empty), optional link-to-entry select (`None` + `#seq title`), `Add reminder`/`Save changes` + `Cancel edit`; validates non-empty title and valid due time before calling; list shows title, formatted due time, completed status/time, linked entry short id, and buttons `Complete` (only when incomplete), `Edit`, `Delete`; all mutation controls disabled when readOnly with note `Verification failed: reminders are read-only.`; callbacks rejection shown in panel error alert.
  - App wiring: Reminders tab; create/update/complete/delete call API with `Date.now()` for completion via `applyMutation`; clear `notifiedIds` entry on update/delete; after snapshot changes and on a `setInterval(…, NOTIFY_INTERVAL_MS)` while mounted, call `dispatchDueReminders(snapshot.reminders, Date.now(), notifiedIds)` (ignore rejection; clear interval on destroy). No background daemon; notifications fire while the app is running.
  - Tests:
    - `reminders.test.ts`: due when `dueAt === now`, overdue due, future skipped, completed skipped, already-notified skipped; empty list.
    - `notifications.test.ts`: `vi.mock('@tauri-apps/plugin-notification', ...)`; due reminders send one notification each with title/body and populate `notified`; second dispatch sends none; no due does not call permission; permission denied sends none and leaves notified empty.
    - `RemindersPanel.test.ts`: renders reminders; create validates title/due and calls `oncreate(title, dueMs, null)`; link entry calls with entry id; edit populates form and calls `onupdate`; complete/delete call callbacks; readOnly disables inputs/buttons and shows read-only note; callback rejection shows error.
    - `App.test.ts` addition: mocked read-only snapshot with reminder shows reminder in Reminders tab and Add reminder disabled; verified snapshot can add reminder via mocked `createReminder` returning updated snapshot.

- [ ] **Step 1: Write failing tests.**
- [ ] **Step 2: Run tests — FAIL.**
- [ ] **Step 3: Implement reminder helpers, notifications, panel, App wiring.**
- [ ] **Step 4: Run web gates + clippy/build — PASS.** Update status, commit:

```bash
git add apps/app/src docs/status.md
git commit -m "add reminders panel and local notifications"
```

---

### Task 10: Offline audit script, M2 docs/manual script, full gate

**Files:**
- Create: `scripts/check-offline.sh`, `docs/manual-test-m2.md`
- Modify: `justfile`, `docs/architecture.md`, `docs/plan.md`, `docs/status.md`, `README.md`, `scripts/check-docs.sh`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `scripts/check-offline.sh`: executable bash (`set -euo pipefail`), fails if `grep -RInE` finds network APIs/schemes in `apps/app/src` and `apps/app/src-tauri/src` (`fetch\s*\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|https?://|wss?://`); prints `offline ok`.
  - justfile `check: fmt-check offline-check web-check lint test docs-check`; add `offline-check: ./scripts/check-offline.sh`.
  - `docs/manual-test-m2.md`: exact prerequisites (`npm --prefix apps/app install`), run commands (`npm --prefix apps/app run tauri dev`; offline build check `npm --prefix apps/app run build && cargo build -p tenant-evidence-app`), and a step-by-step script covering: create vault; add rooms Kitchen/Bathroom; add photo entry (check EXIF hint prefill); add repair entry superseding; filter by room/kind/text; search; entry detail hashes/photos; create reminders (one due in ~1 min, one future), wait for local notification, complete/edit/delete; close and restart app (last vault auto-opens, data persists); close app, tamper one entry body with a documented Python sqlite3 one-liner, reopen app, see failure banner with seq/reason, Add entry/Rooms/reminder controls disabled, Export button disabled with blocked state, viewing entry detail and search still work; note no legal advice wording and that export pack lands in M3.
  - `docs/architecture.md`: update app/UI section with implemented Session command surface, snapshot/read-only semantics, EXIF policy (UTC interpretation of DateTimeOriginal only, GPS ignored, original bytes untouched), CSP/offline, last-vault path in webview localStorage, no background notifications/daemon (while running only), export gate helper ready for M3, `Entry.room_id` grouping metadata.
  - `docs/plan.md`: M2 row points to this plan with status complete; M3 "to be written before starting"; `docs/status.md`: M2 complete, last verification commands/results, next action write M3 plan; `README.md`: quickstart with `npm ci --prefix apps/app`, dev/run, test commands; `scripts/check-docs.sh`: include ADR 0006 and `docs/manual-test-m2.md`.

- [ ] **Step 1: Add offline script and docs**

Write the files above. Run `chmod +x scripts/check-offline.sh`, `./scripts/check-offline.sh` — expected `offline ok` (if a real network call exists, fix it; if only a comment/test mention triggers the grep, rewrite the source/test literal rather than weakening the check).

- [ ] **Step 2: Full gate**

Run each and read output:
- `cargo fmt --all -- --check` — clean
- `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo test --workspace` — all Rust tests pass (core + CLI + app unit/integration)
- `npm --prefix apps/app run check` — 0 errors
- `npm --prefix apps/app run test` — all Vitest tests pass
- `npm --prefix apps/app run build` — succeeds
- `cargo build -p tenant-evidence-app` — succeeds (offline embedded dist build)
- `./scripts/check-offline.sh` — `offline ok`
- `./scripts/check-docs.sh` — `docs ok`

- [ ] **Step 3: Commit**

```bash
git add scripts justfile docs README.md
git commit -m "document and verify m2 desktop app"
```

---

## M2 done when

- `just check` (run locally as the direct commands above + `cargo build -p tenant-evidence-app`) passes; CI runs the same with Node setup + `npm ci`.
- Session/unit/integration tests prove: create/open persistence, verification read-only gate (including tamper while open, malformed payload snapshot, blocked append/rooms/reminders/export gate), photo import/EXIF hint/bytes untouched, payload-derived views, FTS search usable read-only, reminders CRUD, unicode/control inputs, and time/datetime conversions.
- UI implements vault create/open + last-vault restore, prominent verification banner with re-verify, read-only disabling of all mutation/export controls, rooms CRUD, timeline filters, entry detail with hashes/photos, add entry with photo picker/EXIF prefill/supersedes, search, reminders CRUD with local notifications while running.
- Manual script `docs/manual-test-m2.md` is written and its offline/no-network, persistence, tamper-detection and reminder steps are covered by automated tests where headless; app builds and runs offline after dependency install, with CSP blocking external origins and no network APIs in source.
- No export pack implementation yet (M3); export is visibly blocked in read-only mode via the export gate; no dependency outside ADR 0006.
