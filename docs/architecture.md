# tenant-evidence — architecture

Date: 2026-12-23
Status: approved (companion to `docs/design.md`)

## Overview

```
┌────────────────────────── apps/app ──────────────────────────┐
│ Svelte 5 + Vite + TS UI                                      │
│        │ tauri invoke (thin commands)                        │
│        ▼                                                     │
│ src-tauri (Rust) ──────────────┐                             │
└────────────────────────────────┼─────────────────────────────┘
                                 │
        ┌────────────────────────▼───────────┐      ┌────────────────────┐
        │ crates/core (pure Rust, no Tauri)  │─────▶│ crates/evidence    │
        │ model, canonical, chain, store,    │      │ manifest, PDF,     │
        │ verify, search, reminder           │      │ pack writer/verify │
        └────────────────────────▲───────────┘      └─────────▲──────────┘
                                 │                            │
                        ┌────────┴────────────┐               │
                        │ crates/cli          │───────────────┘
                        │ verify-vault        │
                        │ verify-pack         │
                        └─────────────────────┘
```

`crates/core` has no Tauri dependency and is used by CLI, evidence and app. `crates/evidence`
depends on `core` for the vault read types. `crates/cli` depends on both.

## Repository layout

```
Cargo.toml                 workspace
justfile                   just check / fmt / test / build
crates/core/
  src/lib.rs
  src/model.rs             IDs, Entry, EntryKind, MediaRef, Room, Reminder, errors
  src/canonical.rs         canonical JSON bytes
  src/chain.rs             payload construction, hash computation, chain checks
  src/store.rs             SQLite open/create/migrate, append, queries, media, rooms
  src/verify.rs            verify_vault over a store
  src/search.rs            FTS5 index build/rebuild/query
  src/reminder.rs          reminder CRUD
  src/exif.rs              DateTimeOriginal hint reader (tag 0x9003 only)
crates/evidence/
  src/lib.rs
  src/manifest.rs          manifest v1 build/parse/canonical bytes
  src/pdf.rs               deterministic PDF rendering
  src/pack.rs              write pack directory; verify_pack
crates/cli/
  src/main.rs              clap: verify-vault, verify-pack
apps/app/
  src/                     Svelte 5 + TS UI
    lib/                   typed API wrappers, dialogs, filters, time, reminders,
                           notifications, test fixtures
    components/            VaultGate, VerificationBanner, Timeline, EntryDetail,
                           AddEntryForm, RoomsPanel, SearchPanel, RemindersPanel
  src-tauri/
    src/                   error, views (camelCase IPC DTOs), session, media, lib
    tests/acceptance.rs    backend acceptance flow
    tauri.conf.json        CSP, connect-src limited to self/data/ipc
    capabilities/          core, dialog and notification permissions only
scripts/
  check-docs.sh            required docs/ADR presence check
  check-offline.sh         source audit for network APIs/URLs
docs/                      design, PRD, architecture, milestones, ADR, plans, status,
                           manual-test-m2.md
```

## Core types (indicative signatures)

```rust
pub struct VaultId(String);
pub struct EntryId(String);          // UUID v4 string

pub enum EntryKind { Condition, RepairRequest, Communication, Note }

pub struct MediaRef {
    pub sha256: [u8; 32],
    pub mime: String,
    pub byte_len: u64,
    pub filename: Option<String>,
    pub exif_captured_at: Option<i64>,
}

pub struct NewEntry {
    pub kind: EntryKind,
    pub room_id: Option<String>,
    pub title: String,
    pub body: String,
    pub occurred_at: Option<i64>,
    pub recorded_at: i64,             // supplied by caller (clock boundary in app/CLI)
    pub supersedes_id: Option<String>,
    pub media: Vec<AddMedia>,         // bytes + metadata inputs
}

pub struct Entry { /* seq, id, payload_json, payload, prev_hash, entry_hash, media */ }

pub struct AddMedia {
    pub bytes: Vec<u8>,
    pub filename: Option<String>,
    pub exif_captured_at: Option<i64>,
}

pub struct PreparedEntry {
    pub payload: serde_json::Value,
    pub payload_bytes: Vec<u8>,
    pub media: Vec<MediaRef>,
    pub media_bytes: Vec<Vec<u8>>, // aligned with media, for blob storage
}

pub fn canonical_json(value: &serde_json::Value) -> Result<Vec<u8>, CanonicalError>;
pub fn prepare_entry(new: &NewEntry, room_name: Option<&str>, id: &str)
    -> Result<PreparedEntry, VaultError>;
pub fn entry_hash(prev_hash: &[u8; 32], payload_bytes: &[u8]) -> [u8; 32];

pub struct ChainError { pub seq: i64, pub reason: VerifyFailure }
pub struct VerificationReport { pub entries_checked: u64, pub media_checked: u64,
                                pub chain_head: [u8; 32], pub ok: bool,
                                pub first_failure: Option<ChainError> };

impl Vault { // store.rs
    pub fn open(path: &Path) -> Result<Vault>;
    pub fn create(path: &Path, now_ms: i64) -> Result<Vault>;
    pub fn append_entry(&mut self, new: NewEntry) -> Result<Entry>;
    pub fn entries(&self) -> Result<Vec<Entry>>;
    pub fn add_room(&mut self, name: &str) -> Result<Room>;
    pub fn get_media(&self, sha256: &[u8; 32]) -> Result<Vec<u8>>;
    pub fn verify(&self) -> Result<VerificationReport>;
    // search, reminders, list rooms ...
}
```

Signatures may be refined by the plan; names used across crates are fixed in task
Interfaces blocks.

## Storage and chain details

- SQLite pragmas: `foreign_keys = ON`, `journal_mode = DELETE`, `synchronous = FULL`
  (single writer, vault stays a single file with no persistent sidecars when closed),
  bundled SQLite with FTS5.
- Vault files are created owner-only (mode `0600` on Unix) with an exclusive create;
  schema and `meta` initialization run in one transaction and the new file is removed if
  initialization fails. `open` never creates a file: a missing or unreadable path is a
  clear I/O error.
- `schema_version` in `meta` is checked on open; unknown or newer versions are refused
  with a clear error. There is no migration path yet because v1 is the first schema.
- `entry_media.filename` and `entry_media.exif_captured_at` are unverified display hints
  (not part of `payload_json`); hash-chained media facts are `mime`, `byte_len` and
  `sha256` in the payload.
- Append transaction: load `meta.chain_head` (or zero genesis when empty), prepare media
  blobs (dedupe by SHA-256), serialize canonical payload, compute hash, insert entry +
  media links + FTS row, update `meta.chain_head`; all in one transaction. `recorded_at`
  is passed in by the caller so core stays deterministic in tests.
- `verify_vault` also compares the last entry hash (or zero genesis for an empty vault)
  with `meta.chain_head`, catching tail truncation unless `meta` was edited too.
- SQLite `seq` uses explicit `COALESCE(MAX(seq),0)+1` inside the transaction rather than
  relying on AUTOINCREMENT gaps; verification requires contiguous sequence from 1.
- `payload_json` stores exactly the canonical UTF-8 bytes used for hashing and is the
  authoritative entry content; scalar columns are a projection. Verification checks the
  columns (`id`, `kind`, `title`, `body`, `occurred_at`, `recorded_at`, `supersedes_id`)
  agree with the payload. `room_id` is mutable grouping metadata, not hashed; the
  payload keeps the room name snapshot, so renaming a room does not invalidate the
  chain. Entry detail displays hashes as lowercase hex.
- Entry read/display/export paths parse `payload_json`; columns are used for
  joins/filtering only after verification.
- Media validation: sniff bytes for JPEG (`FF D8 FF`), PNG (`89 50 4E 47 0D 0A 1A 0A`)
  or WebP (`RIFF....WEBP`); reject other types with a clear error. `mime` is derived from
  the detected type, not the filename.
- Canonical JSON rules per design; property-based tests (and fixed vectors) pin key
  ordering, escaping and integer handling.
- Verification never mutates the vault.

## Media and EXIF

- Photo bytes are inserted unchanged into `media_blobs`; `sha256` and `byte_len` are
  computed from the bytes, not trusted from metadata.
- EXIF capture time parsing lives in the app/import layer (or a helper in core) and only
  produces an `exif_captured_at` hint/`occurred_at` default; bytes are untouched.
- Thumbnails for the UI/PDF are derived at display/export time and never stored in the
  hash-chained data.

## Evidence pack format

`evidence-pack-<YYYY-MM-DD>/`:

- `manifest.json` — canonical JSON UTF-8:
  - `format: "tenant-evidence-pack/v1"`, `export_date`, `vault_id`, `chain_head`
    (lowercase hex), `entry_count`
  - `entries[]` ascending `seq`: `seq`, `id`, `entry_hash`, `prev_hash` (hex),
    `payload` (object with same fields as the chained payload), `media[]`
    (`sha256`, `file: "media/<sha256>"`, `mime`, `byte_len`).
- `media/<sha256>` — original bytes.
- Export covers the full vault chain only (MVP) and requires `verify_vault` to pass.
- `evidence-pack.pdf` — deterministic PDF generated from manifest + media:
  cover (title, vault id, export date, disclaimer), timeline ordered by `seq` showing
  `recorded_at`/`occurred_at`, room, kind, title, body, photos, and per-entry hash;
  chain head; manifest SHA-256; verification instructions including the CLI name and
  the "no external anchoring" limitation.
- Generation order: build manifest bytes → hash manifest → render PDF embedding that
  hash → write all files. The manifest does not reference the PDF hash (avoids a cycle).
- PDF determinism: fixed `/CreationDate` and `/ModDate` from `export_date` at 00:00:00Z,
  fixed `/Producer`, fixed document ID derived from manifest SHA-256 (or omitted), fixed
  ordering, UTC only, no wall clock or randomness. PDF must be byte-identical across
  repeated runs of the same build/platform; manifest bytes are identical across
  platforms.
- `verify_pack(dir)` checks manifest format/canonicality, recomputes each entry hash
  from canonicalized payload with the domain prefix and previous hash (genesis zeros),
  checks `seq` contiguity and `chain_head`, re-hashes every media file and compares
  length, and checks `evidence-pack.pdf` exists. Failure reports the first offending
  entry/file and reason.

## CLI

```
tenant-evidence verify-vault <vault-path>
tenant-evidence verify-pack <pack-dir>
```

Exit code 0 with a short human summary on success; non-zero with the failing position and
reason on failure. Output is plain text so scripts and non-technical recipients can read
it.

## App and UI

Implemented in M2 as a Tauri 2 app crate (`tenant-evidence-app`) with Svelte 5 runes +
Vite + TypeScript in `apps/app/src`.

### Command surface and session semantics

- Backend state is `Mutex<Session>` in `apps/app/src-tauri/src/session.rs`: at most one
  open vault plus the latest cached `VerificationReport`. It never holds more than one
  vault and exposes no merge/divergence path.
- Tauri commands (`#[tauri::command(async)]`, arguments camelCase on the JS side):
  `create_vault(path)`, `open_vault(path)`, `close_vault()`, `verify_vault()`,
  `add_room(name)`, `rename_room(roomId, newName)`, `delete_room(roomId)`,
  `append_entry(input)`, `get_media(sha256)`, `inspect_media(paths)`,
  `search_entries(query)`, `create_reminder(title, dueAt, entryId)`,
  `update_reminder(id, title, dueAt, entryId)`, `complete_reminder(id, completedAt)`,
  `delete_reminder(id)`.
- DTOs in `views.rs` serialize camelCase: `VaultSnapshot { info, rooms, entries,
  entriesError, reminders }`; `VaultInfo { path, vaultId, createdAt, entryCount,
  chainHead, verification, readOnly }`; `EntryView`/`MediaView` derived from the
  authoritative payload and media metadata (hashes lowercase hex); `ReminderView`, `RoomView`,
  `VerificationView`, `MediaData` (data URL), `MediaDraft` (preview data URL).
- `open_vault`/`create_vault` verify immediately; the report is cached in the session.
  A candidate vault is snapshotted before it replaces the current session, so a failed
  open/create/snapshot leaves any previously open vault untouched. Missing or corrupt
  `meta` rows, partial/missing schema tables and unsupported schema versions are open
  errors (not read-only sessions); required tables and `meta` text keys are validated on
  open, and malformed entry column types during verification become a failed
  `VerificationReport` (`MalformedColumn`), not a SQLite error.
- `append_entry` checks the media path count, reads and validates media before mutation,
  appends atomically, then re-verifies. Room/reminder mutations and
  `ensure_export_allowed` re-verify before writing (`require_writable`). If a write
  commits but post-write verification cannot run, the cached report is replaced with a
  failed vault-level report (`changes were saved, but verification could not be
  completed: …`) so the session immediately becomes read-only and never blindly retries
  or reports the write as unverified.
- **Read-only gate**: any verification failure (including tamper while the vault is
  open, checked on every mutation) makes all append/room/reminder mutations return
  `AppError::ReadOnly { seq, reason }` and blocks the export gate
  (`ensure_export_allowed`, ready for M3). `verify_vault`, `snapshot`, `get_media` and
  `search_entries` remain available in read-only mode; nothing is silently repaired. A
  malformed payload returns `entriesError` and an empty entry list without crashing the
  snapshot; rooms and reminders still load, and `entryCount` counts rows in the entries
  table rather than decoded entries. Vault-level failures (chain head, post-write
  verification error) use `failureSeq === 0`; entry failures use the failing `seq`.
  If the stored chain head cannot be read after a post-commit failure, the snapshot shows
  `unreadable (verification failed)` instead of hiding the failure.
- `Entry.room_id` is unhashed grouping metadata: `add_room`/`rename_room` do not alter
  the hash chain; each payload keeps the room-name snapshot at entry time. Deleting an
  in-use room is refused (`RoomInUse`).
- `inspect_media(paths)` works without an open vault so the add-entry form can show
  previews and EXIF hints before saving. It accepts only JPEG/PNG/WebP magic-byte
  content, reports `mime`, `byteLen`, filename, optional EXIF hint and a data URL;
  rejected files produce `InvalidMedia` with the path. Media inputs are limited to
  `MAX_MEDIA_BYTES` (25 MB) per file and `MAX_MEDIA_PATHS` (20) per entry/inspection
  call; oversized files are rejected with a clear `InvalidMedia` message before reading
  and left untouched on disk. `get_media` also refuses to build a preview data URL for a
  stored blob over the size limit.

### EXIF and media policy

- Media bytes are stored unchanged in `media_blobs` (content-addressed by SHA-256,
  deduplicated, immutable) and shown via `get_media` data URLs.
- EXIF parsing (`crates/core/src/exif.rs`, called by `media.rs`) reads **only** tag
  `0x9003` `DateTimeOriginal` from an EXIF IFD and validates strict calendar/calendar-time
  fields. The value is interpreted as **UTC** and converted to Unix milliseconds for the
  `exif_captured_at` display hint. It never changes bytes and ignores GPS, orientation
  and all other tags.
- The add-entry form prefills occurred-at from the first selected photo carrying an EXIF
  hint only when occurred-at is empty, shows the editable note *Capture time prefilled
  from photo EXIF (camera time has no timezone; treated as UTC and converted to your
  local time); edit if needed.*, and always submits the user-visible occurred-at value.
  Because the camera clock has no timezone, the raw EXIF value is interpreted as UTC;
  the datetime-local input shows that instant in the user's local timezone. Entry detail
  renders the capture hint explicitly in UTC (`EXIF capture hint (camera time treated as
  UTC): … UTC`); local displayed timestamps include their UTC offset. Selected photo
  paths are deduplicated in the drafts list and overlapping photo-picker clicks are
  ignored while one pick/inspect is in flight.

### UI state and offline behavior

- `App.svelte` holds `snapshot`, `error`, `notice`, `busy`, `activeTab` (timeline, rooms,
  search, reminders), `selectedEntry` and `addingEntry` as Svelte runes. Mutations flow
  through `applyMutation`, update the snapshot, refresh the selected entry and re-verify
  on failure; the window re-verifies on focus.
- The last opened/created vault path is stored in webview `localStorage` under
  `tenant-evidence:last-vault-path`. On mount the app auto-opens it; a missing/unreadable
  last vault shows the gate error and removes the key without creating a file. Closing a
  vault clears the key.
- `VerificationBanner` shows a green passed count or a non-dismissible red failure alert
  with failing seq, reason and read-only wording; vault-level failures (`failureSeq`
  null or 0) omit the entry number and read `Verification failed: …`. The header exposes
  re-verify, close vault and an export button disabled while read-only. In writable mode
  the M2 export button only shows the M3 placeholder notice (cleared on re-verify).
- Timeline filters (room id, kind, case-insensitive text over title/body/room snapshot)
  and search results are local; search uses core FTS5 with sanitized terms and works in
  read-only mode. Entry detail loads photos asynchronously per media hash with per-photo
  error states and reloads when the selected entry changes.
- Reminders: UI CRUD via commands; while the app is running, an effect on snapshot
  changes plus a `setInterval` every 30 seconds call `dispatchDueReminders` for
  incomplete due reminders not yet notified in this session. Permission is requested only
  when something is due; notifications are best-effort (`tenant-evidence reminder` /
  reminder title). Notified ids are remembered in memory, cleared on reminder update or
  delete. There is no background daemon; notifications fire only while running.
- Dialogs use `@tauri-apps/plugin-dialog` (`open`/`save` with vault and photo filters).
  Dialog rejections are caught by the shell and shown as an error alert with busy state
  cleared. The dialog and notification plugins plus core are the only capabilities in
  `capabilities/default.json`. Search submissions are guarded while a search is in
  flight.
- **Offline**: no fetch/HTTP/WebSocket APIs appear in app source
  (`scripts/check-offline.sh`); the CSP allows only self/data/inline styles and
  `connect-src ipc: http://ipc.localhost` (dev adds local Vite localhost), so external
  origins are blocked. There is no telemetry.
- Android (M4) will keep the live vault in app-private storage and import/export copies
  via the system picker/share sheet; desktop opens a vault at a user-chosen path.

## Testing strategy

- Unit tests in `crates/core` for canonical JSON vectors, hash chain vectors,
  verification detecting edit/delete/reorder/media swap, store transactions, search,
  reminders and EXIF hint parsing.
- App Rust tests (`apps/app/src-tauri/src/session.rs`, `views.rs`, `media.rs` and
  `tests/acceptance.rs`) cover the session gate, tamper-while-open, malformed payload,
  media import/EXIF/bytes-untouched, payload-derived views, read-only search/media and
  reminders as well as the end-to-end backend acceptance flow.
- Frontend Vitest + Testing Library tests cover API argument marshalling, verification
  banner (entry and vault-level failures), vault gate/dialog rejection, timeline
  filters, entry detail photo loading/errors/stale responses, add-entry EXIF
  prefill/timezone wording/duplicate-picker guards, timezone/DST timestamp helpers,
  rooms/search panels (search-race guard), reminders, deployment notifications and App
  tab wiring including read-only states.
- Integration tests for CLI commands via `assert_cmd`-style invocation or calling library
  functions; evidence pack golden/round-trip tests including reproducibility (export
  twice, compare bytes) and tamper cases (modify entry, manifest, media → verify fails).
- `just check`: `cargo fmt --check`, `scripts/check-offline.sh`, web `check`/`test`/`build`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and
  `scripts/check-docs.sh`.
- `docs/manual-test-m2.md` is the scripted desktop smoke/tamper walkthrough.
- CI runs `just check` on Linux; Android/Windows builds added in later milestones.

## Dependencies

Introduced in the plan's tasks with approval noted in ADR: `serde`, `serde_json`, `sha2`,
`uuid`, `thiserror`, `rusqlite` (bundled), `clap`, `printpdf` (or chosen equivalent),
`exif` helper, `image` for PDF thumbnails, Tauri 2, Svelte 5, Vite, TypeScript. Keep
versions current-stable and minimal.
