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
  src/lib.rs               re-exports
  src/error.rs             shared EvidenceError
  src/manifest.rs          manifest v1 build/parse/canonical bytes/date+hash checks
  src/pdf.rs               custom deterministic PDF renderer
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
    src/                   error, views (camelCase IPC DTOs), session, media,
                           archive (stored ZIP writer), mobile (Android bridge), lib
    tests/acceptance.rs    backend acceptance flow
    tauri.conf.json        CSP, connect-src limited to self/data/ipc
    capabilities/          core, dialog and notification permissions only
    gen/android/           committed Tauri 2 Android Gradle project
                           (manifest, FileProvider paths, MainActivity,
                           TenantMobilePlugin.kt)
scripts/
  check-docs.sh            required docs/ADR presence check
  check-offline.sh         source, release manifest and Kotlin network audit
docs/                      design, PRD, architecture, milestones, ADR, plans, status,
                           manual-test-m2.md, manual-test-m3.md, manual-test-m4.md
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
- Payload schema/shape validation is shared in core (`tenant_evidence_core::
  validate_payload_shape`): payload must be an object with `schema ==
  "tenant-evidence/entry/v1"`, string `entry_id`/`title`/`body`, a valid `kind`, integer
  `recorded_at`, nullable integer `occurred_at`, nullable string `room`/`supersedes_id`,
  and a `media` array whose items are objects with lowercase 64-char hex `sha256`,
  non-empty string `mime` and non-negative integer `byte_len`. `Vault::verify()` applies
  it after canonical-JSON validation (failures `unsupported entry schema` /
  `payload is malformed` even when the payload was rehashed), `build_manifest` rejects
  invalid payloads with `InvalidManifest`, and `verify_pack` uses the same validator so
  vault and pack verification agree. Vault `verify` on malformed shape is also enforced
  by the app read-only gate.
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

- `manifest.json` — canonical JSON UTF-8 (sorted keys, no whitespace, minimal escaping,
  integers only) implemented in `crates/evidence/src/manifest.rs`:
  - `format: "tenant-evidence-pack/v1"`, `export_date` (strict `YYYY-MM-DD`, real calendar
    date with leap-year rule), `vault_id` (non-empty), `chain_head` (lowercase 64-char
    hex), `entry_count` (must equal `entries.len()`).
  - `entries[]` ascending `seq`: `seq` (>= 1), `id` (non-empty), `entry_hash`,
    `prev_hash` (lowercase 64-char hex), `payload` (object with the same fields as the
    chained payload), `media[]` (`sha256` lowercase hex, `file: "media/<sha256>"`,
    non-empty `mime`, non-negative integer `byte_len`). `#[serde(deny_unknown_fields)]`
    rejects extra fields.
  - `parse_manifest` requires bytes equal to the canonical serialization of the parsed
    value, validates schema/fields, and rejects uppercase/short hashes, invalid dates,
    wrong format, entry-count mismatch and media `file` values other than
    `media/<sha256>`. `build_manifest` validates each payload with the shared core shape
    validator and derives entries/media from vault rows/payloads (a malformed payload is
    an `InvalidManifest` error), and uses the all-zero head for an empty vault.
- `media/<sha256>` — original bytes untouched, one file per unique media hash (duplicate
  media across entries is written and verified once), sorted by sha256 during writes.
  Original photo bytes are copied verbatim, so any embedded EXIF/GPS metadata is kept;
  the app export hint warns about this. Verification derives `media/<sha256>` from the
  validated hash rather than trusting a manifest path, so path traversal cannot occur.
  Verification only reads regular files (symlinks and other non-regular entries are
  rejected as `not a regular file`), compares the file length from metadata before
  reading, and streams SHA-256 in 64 KiB chunks without loading whole media files into
  memory.
- Export covers the full vault chain only (MVP). `write_pack(vault, export_date,
  parent_dir)` validates the date, calls `vault.verify()` and refuses any failure with
  `EvidenceError::VerificationFailed { seq, reason }` (including shared payload shape /
  schema failures), requires `parent_dir` to be a directory, and refuses an existing
  `evidence-pack-<date>` target (including an empty directory or symlink) without
  overwriting. It writes into a hidden sibling staging directory
  `.evidence-pack-<date>.partial-<pid>-<attempt>`, self-verifies the staged pack with
  `verify_pack` before publishing (`EvidenceError::PackSelfCheck` on failure), and
  atomically renames it to `evidence-pack-<date>`; any error cleans up the staging
  directory, so no partial final pack is left behind. In the app,
  `Session::export_evidence_pack` first calls `ensure_export_allowed()` so failures
  surface as `AppError::ReadOnly` and no target folder is created; it does not mutate the
  vault.
- `evidence-pack.pdf` — deterministic PDF rendered by the custom writer in
  `crates/evidence/src/pdf.rs` from manifest + media:
  - A4 pages, standard Type1 `Courier`/`Courier-Bold` fonts, WinAnsi/Latin-1 text
    mapping (common Windows punctuation plus Latin-1); unsupported Unicode glyphs render
    as `?` in the PDF only while the manifest keeps the full UTF-8 payload. Text is
    word-wrapped and paginated with line/page breaks and footers; PDF literal strings
    escape `\`, `(`, `)` and non-ASCII bytes as octal.
  - Cover: title, vault id, export date, entry count, chain head, manifest SHA-256, the
    exact disclaimer *This is a tamper-evident evidence record and not legal advice.*,
    the integrity caveat, the no-external-anchoring limitation, and verification
    instructions naming `tenant-evidence verify-pack <pack-dir>`, `manifest.json`,
    `media/<sha256>` and `evidence-pack.pdf`. The wording "court-admissible" is never
    emitted.
  - Timeline ordered by `entries` order (`seq` ascending): entry kind/seq heading, title,
    room (or `not set`), recorded/occurred timestamps formatted in UTC plus raw ms,
    optional supersedes, body, then per media item the metadata line
    `Photo: media/<sha> (<mime>, <byte_len> bytes)` and either a preview image or
    `Photo preview unavailable for this file.`, then entry id, previous hash and entry
    hash.
  - Images are derived previews only: decode JPEG/PNG/WebP with `image`, downscale to a
    maximum of 640px per side, convert to RGB8, zlib/Flate-compress at fixed level 6 and
    embed as `/Subtype /Image /ColorSpace /DeviceRGB /Filter /FlateDecode` XObjects
    registered in first-appearance order across entries. Undecodable or missing media
    (including hash-valid but malformed bytes) renders a placeholder and never fails
    export. Original media bytes are never altered.
  - PDF determinism: fixed object numbering/order (catalog, pages, page content streams,
    page objects, fonts, image XObjects, shared resources, info), fixed `/Producer`,
    `/Author`, `/Creator`, `/Title`, `/CreationDate` and `/ModDate` as
    `D:<YYYYMMDD>000000Z` from `export_date`, document `/ID [<manifest_sha><manifest_sha>]`,
    uncompressed ASCII text streams (required wording is inspectable/grep-able), UTC-only
    timestamp formatting via integer civil-date arithmetic, `BTreeMap`/`Vec` ordering and
    no wall clock, randomness, HashMap iteration or font/environment dependence beyond the
    pinned writer. Repeated renders of the same manifest/media/build/platform are
    byte-identical; manifest bytes are identical across platforms.
  - PDF verification (`verify_pack`, failure location `evidence-pack.pdf`): requires a
    regular non-empty file (symlinks rejected), `%PDF-1.4` header, trailing `%%EOF`,
    matching `/CreationDate`/`/ModDate` and cover `Export date` for the manifest's
    `export_date`, and cover/trailer markers for the manifest SHA-256 (`Manifest SHA-256`
    and `/ID`), chain head, entry count and the exact disclaimer. It does not re-render
    the PDF (byte-identical render is guaranteed for the same build/platform, not cross
    platform), so the manifest and media remain the authoritative evidence and the PDF is
    checked as a rendered convenience copy consistent with them; obvious replacement,
    truncation, date edits or cover edits fail (`does not start with a PDF header`,
    `does not end with %%EOF`, `metadata does not match the export date`,
    `does not match the manifest`).
- Generation order: build manifest bytes → hash manifest → render PDF embedding that
  hash → write `manifest.json`, `evidence-pack.pdf` and every `media/<sha256>` into the
  staging directory → self-verify with `verify_pack` → rename staging to the final
  `evidence-pack-<date>` path. `PackSummary` returns path, export_date, entry_count,
  media_count, chain_head and manifest_sha256.
- `verify_pack(dir)` checks the pack standalone (no vault needed) and returns
  `PackVerifyReport { ok, entries_checked, media_checked, chain_head, manifest_sha256,
  first_failure: Option<PackFailure { location, reason }> }`; `PackFailure` displays as
  `<location>: <reason>`. Checks in order: manifest is a regular file of at most 64 MiB
  (symlinks/non-regular or oversized files fail as unreadable/too large), readable and
  canonical/valid (failure location `manifest.json`); per entry sequence contiguity
  (`entry <seq>`, reason `sequence gap: expected entry <expected>, found <found>`),
  previous-hash linkage (`previous entry hash does not match`), canonical payload,
  payload `entry_id` matching manifest id, shared payload schema/shape validation
  (`unsupported entry schema` / `payload is malformed`), media list matching payload
  items (sha256/mime/byte_len), recomputed entry hash with domain prefix and previous
  hash (genesis zeros) (`entry hash does not match payload`); `chain_head` matching last
  entry (`manifest.json`, `chain head does not match the last entry`); unique media
  files sorted by sha256 with conflicting duplicate lengths rejected (`media/<sha>`,
  `conflicting media lengths`), regular file existence/readability, metadata byte
  length and streamed SHA-256 (`media file is missing or unreadable: <err>`,
  `media length mismatch: <sha>`, `media hash mismatch: <sha>`); `evidence-pack.pdf`
  checks described above (`evidence-pack.pdf is missing` / `is not a regular file` /
  `is empty` / header/EOF/metadata/manifest consistency failures). A missing or
  non-directory pack path is an `EvidenceError::NotADirectory` error (CLI exit 2).
  Nothing is repaired.

## CLI

```
tenant-evidence verify-vault <vault-path>
tenant-evidence verify-pack <pack-dir>
```

- `verify-vault`: exit 0 on clean verification, printing `OK: <entries> entries, <media>
  media checked, chain head <hex>`; exit 1 on verification failure, printing `FAIL at
  entry <seq>: <reason>`; exit 2 on missing/error with `error: ...` on stderr.
- `verify-pack`: exit 0 on clean pack verification, printing `OK: <entries> entries,
  <media> media checked, chain head <hex>, manifest <manifest-sha>`; exit 1 on any pack
  verification failure, printing `FAIL at <location>: <reason>` (locations
  `manifest.json`, `entry <seq>`, `media/<sha>`, `evidence-pack.pdf`); exit 2 on a
  missing/non-directory pack path or other error with `error: ...` on stderr. stdout is
  empty on exit 2.
- Output is plain text so scripts and non-technical recipients can read it.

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
  `delete_reminder(id)`, `export_evidence_pack(exportDate, parentDir)`.
- DTOs in `views.rs` serialize camelCase: `VaultSnapshot { info, rooms, entries,
  entriesError, reminders }`; `VaultInfo { path, vaultId, createdAt, entryCount,
  chainHead, verification, readOnly }`; `EntryView`/`MediaView` derived from the
  authoritative payload and media metadata (hashes lowercase hex); `ReminderView`, `RoomView`,
  `VerificationView`, `MediaData` (data URL), `MediaDraft` (preview data URL),
  `ExportSummaryView { path, exportDate, entryCount, mediaCount, chainHead,
  manifestSha256 }` (adapted from `PackSummary`).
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
  `AppError::ReadOnly { seq, reason }` and blocks export: `Session::export_evidence_pack`
  calls `ensure_export_allowed()` first, so a failed gate returns `ReadOnly` and creates
  no export folder. `verify_vault`, `snapshot`, `get_media` and `search_entries` remain
  available in read-only mode; nothing is silently repaired. A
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
  re-verify, close vault, an **Export date** input (`type="date"`, defaulting to the
  local `YYYY-MM-DD` via `localDateString`) and an **Export full evidence pack** button;
  both export controls are disabled while busy or read-only, with a hint describing the
  written layout and noting that original photo files are copied unchanged and may
  contain embedded EXIF/GPS metadata. Export calls
  `dialogs.pickExportDirectory()` (directory picker) and
  `api.exportEvidencePack(exportDate, parentDir)`; cancelling the picker is a no-op with
  no backend call and leaves any prior notice untouched. Success shows a status notice
  with the pack path, entry/media counts and manifest SHA-256. Failure shows an error
  alert and refreshes `verifyVault()` (so tamper discovered at export switches the UI to
  read-only). Export notices are cleared when opening/creating a vault, switching tabs,
  attempting any mutation or re-verify (including failures/errors). The M2 placeholder
  text was removed in M3.
- Timeline filters (room id, kind, case-insensitive text over title/body/room snapshot)
  and search results are local; search uses core FTS5 with sanitized terms and works in
  read-only mode. Entry detail loads photos asynchronously per media hash with per-photo
  error states and reloads when the selected entry changes.
- Reminders: UI CRUD via commands; while the app is running, an effect on snapshot
  changes plus a `setInterval` every 30 seconds call `dispatchDueReminders` for
  incomplete due reminders not yet notified. Notified markers are keyed by reminder id
  and `dueAt`, persisted per vault in `localStorage`, and cleared on reminder update,
  complete, delete and vault close; this suppresses duplicate local dispatch after an
  app restart. Permission is requested only when something is due; notifications are
  best-effort (`tenant-evidence reminder` / reminder title), sends are awaited, each
  reminder failure leaves its marker unset for retry, and permission denial/rejection
  sends nothing and sets no markers. Notification plugin operations are serialized so
  overlapping dispatch/schedule calls cannot double-send. On Android,
  `syncScheduledReminders` additionally replaces pending scheduled
  notifications with the current future (`dueAt > now`) incomplete reminders using
  stable non-negative 31-bit FNV-1a notification ids (`reminderNotificationId`), cancels
  previous pending notifications, requests permission only when future reminders exist,
  and schedules each with `Schedule.at(new Date(dueAt))` via
  `@tauri-apps/plugin-notification`; plugin errors are swallowed (best-effort). The App
  tracks a reminder signature so unrelated snapshot re-verifies do not reschedule, runs
  only the latest scheduled sync, and marks scheduled ids so the local interval does not
  send duplicate notifications for future-scheduled reminders. Stale persisted markers
  are pruned against current reminders. Desktop dispatch is unchanged.
- Dialogs use `@tauri-apps/plugin-dialog` (`open`/`save` with vault and photo filters,
  plus `pickExportDirectory` using `open({ title: 'Choose export folder', directory:
  true, multiple: false })`).
  Dialog rejections are caught by the shell and shown as an error alert with busy state
  cleared. The dialog and notification plugins plus core are the only capabilities in
  `capabilities/default.json`. Search submissions are guarded while a search is in
  flight.
- **Offline**: no fetch/HTTP/WebSocket APIs appear in app source
  (`scripts/check-offline.sh`); the CSP allows only self/data/inline styles and
  `connect-src ipc: http://ipc.localhost` (dev adds local Vite localhost), so external
  origins are blocked. There is no telemetry. The release Android manifest requests no
  `INTERNET`, `CAMERA`, storage or location permission (debug-only overlay adds
  `INTERNET` for the Vite dev server) and the release manifest keeps
  `usesCleartextTraffic=false`; `check-offline.sh` fails if the release manifest declares
  any `<uses-permission>` (including `INTERNET`) or the release overlay declares any
  permission, and also scans the release manifest and app Kotlin source.

### Android (M4)

- **Project and toolchain:** Tauri 2 Android Gradle project is committed under
  `apps/app/src-tauri/gen/android` (package `dev.tenantevidence.app`, compileSdk/
  targetSdk 37, minSdk 24, Gradle 9.9.2, AGP 9.5.2, Kotlin 2.2.10, JDK 21, NDK
  29.0.14206865). ADR 0008 records the toolchain, offline posture, local Kotlin plugin
  and dependency-free ZIP writer. `scripts/check-offline.sh` fails if the release
  manifest requests `INTERNET` or Kotlin/text sources gain network APIs/URLs.
- **App-private live vault:** at startup `lib.rs` resolves `AppPaths` from
  `app_data_dir()` and `app_cache_dir()`; Android keeps one fixed live vault at
  `<app_data_dir>/vault.sqlite3`, never opening a vault directly from shared storage or
  a content URI. New mobile commands: `platform_info`, `create_live_vault`,
  `open_live_vault`, `import_live_vault`, `pick_media_source(source)`,
  `export_vault_copy`, `export_evidence_pack_share(exportDate)` and
  `share_file(path, mime, title)`. Desktop builds keep the same command surface where
  relevant but fail closed with `available on Android only`; existing desktop commands
  are unchanged. `PlatformInfo { platform, mobile, liveVaultPath, liveVaultExists }`
  reports `platform: "desktop", mobile: false, liveVaultPath: null,
  liveVaultExists: false` on desktop.
- **Local Kotlin plugin:** `TenantMobilePlugin.kt` (in the same package as
  `MainActivity`) is registered through Tauri's `register_android_plugin` as the
  `tenant-mobile` plugin. Commands:
  - `takePhoto`: `ACTION_IMAGE_CAPTURE` writing into `cacheDir/incoming/<ts>/` via a
    FileProvider URI with read/write grant flags and `clipData`; no CAMERA permission;
    resolves `{ path }` or `{}` on cancel, rejects if no camera app or empty/oversized
    (> 25 MiB) output.
  - `pickImages`: `ACTION_GET_CONTENT` (`image/*`, `EXTRA_ALLOW_MULTIPLE`) copying up to
    20 picked images (≤ 25 MiB each) into `cacheDir/incoming/<ts>/` with sanitized
    basenames; resolves `{ paths: [...] }` (empty on cancel).
  - `pickVaultFile`: `ACTION_OPEN_DOCUMENT` (`*/*`) copying the chosen file (≤ 2 GiB)
    into `cacheDir/incoming/<ts>/` as a sanitized basename or `vault.sqlite3`; resolves
    `{ path }` or `{}` on cancel.
  - `shareFile`: accepts only a canonical regular file under `cacheDir/share`, creates a
    FileProvider URI and opens a chooser wrapping `ACTION_SEND` with
    `FLAG_GRANT_READ_URI_PERMISSION`; resolves `{}`.
  Pending camera output is deleted on cancel, empty/oversized result, replaced capture
  start and plugin error; startup `sweep_stale_cache` clears leftover `incoming/` and
  `share/` contents (e.g. after process death) while preserving the live vault and
  unrelated cache files. Rust re-validates every returned incoming path is a regular
  non-symlink file inside `cacheDir/incoming` before use and deletes the incoming
  candidate after import. `res/xml/file_paths.xml` exposes only
  `<cache-path name="incoming" path="incoming/" />` and
  `<cache-path name="share" path="share/" />`, never app files/data or other cache files.
- **Vault transfer:** `Session::import_live_vault` copies the picked candidate to a
  `0600` temp file in the data dir, rejects WAL-mode headers, adjacent
  `-wal`/`-shm`/`-journal` sidecars and unsupported schemas without touching the live
  file or candidate bytes, then validates a read-only open and verifies it (a valid
  tampered vault is accepted and opened read-only, never repaired; validation cannot
  normalize or mutate candidate bytes), drops that validation connection, atomically
  renames the temp file over the live path and opens the new session on the live path
  (an SQLite connection kept open on the temporary path across the rename fails later
  writes as read-only on Android). Sidecars at the live path are cleaned up; invalid
  candidates or I/O failures leave the current live vault and session untouched and
  clean up the temp/cache candidate (including when the session lock fails or the
  post-rename reopen fails, in which case the session is cleared and the live file
  remains the imported vault for a normal reopen). `export_live_vault_copy` requires an
  open live vault and `ensure_export_allowed`, atomically writes a byte-identical copy
  to `cache/share/tenant-evidence-vault-<vault-id-prefix>.sqlite3`, re-verifies the copy
  read-only before sharing, and returns `VaultCopyView { path, filename, byteLen }`.
  The live path itself is never shared, and the UI disables vault-copy export for
  read-only vaults. `create_live_vault` refuses an existing file; `open_live_vault`
  opens the fixed path.
- **Evidence-pack ZIP share:** `archive.rs` writes a deterministic stored
  (uncompressed) ZIP with CRC-32, UTF-8 names, fixed DOS timestamp, sorted relative
  paths, regular files only (no symlinks/traversal), `u32` size/offset and `u16`
  entry-count checks, single-pass copy while computing CRCs and patching headers,
  atomic temp+rename with parent-directory fsync and cleanup on error; the written
  archive is then verified for structure, local/central headers and entry CRCs.
  `export_evidence_pack_share`
  runs the export gate first (`ensure_export_allowed`, so read-only vaults refuse and
  create nothing), stages `write_pack` under a unique work dir in the app cache, zips it
  to `cache/share/evidence-pack-<date>.zip` atomically, cleans staging, and returns
  `ShareExportView { archivePath, archiveFilename, exportDate, entryCount, mediaCount,
  chainHead, manifestSha256 }`. The ZIP layout is
  `evidence-pack-<date>/manifest.json`, `evidence-pack-<date>/evidence-pack.pdf` and
  `evidence-pack-<date>/media/<sha256>`.
- **Mobile UI:** on mount `App.svelte` calls `platformInfo`. Mobile gate offers create
  live vault (or open live vault when one exists), import vault file, one-writer
  guidance and EXIF/GPS metadata hints; mobile auto-opens an existing live vault.
  Importing over an existing live vault requires an explicit in-app confirmation that
  warns the current live vault will be replaced; cancelling makes no backend call.
  Header actions on mobile add **Export vault copy** (then `share_file` with
  `application/octet-stream`) and **Import vault copy**, and **Export full evidence pack**
  exports the ZIP then opens `share_file` with `application/zip` (no folder picker).
  `AddEntryForm` takes `mobile` and shows **Take photo** (`pick_media_source('camera')`)
  and **Add photos** (`pick_media_source('gallery')`) feeding the same inspect/dedupe/EXIF
  draft flow, caps drafts cumulatively at 20 photos, and discards incoming cache drafts
  via `discard_incoming_file` on remove, cancel, successful save, inspect failure,
  unmount and late picker resolution; picking guards block submit/cancel/remove races.
  Desktop path commands fail closed when invoked on Android, and media paths on Android
  must be regular non-symlink files under `cacheDir/incoming`. Post-import
  `NoVaultOpen` failures clear the stale snapshot in the UI. Desktop keeps the dialog
  picker. `app.css` adds a ≤700px single-column responsive layout for phone widths.
  Desktop flows remain unchanged.

## Testing strategy

- Unit tests in `crates/core` for canonical JSON vectors, hash chain vectors,
  verification detecting edit/delete/reorder/media swap, store transactions, search,
  reminders and EXIF hint parsing.
- `crates/evidence` tests cover strict export dates, manifest canonical round-trip /
  Unicode+control escaping / invalid and noncanonical manifest rejection, SHA-256
  vectors, deterministic PDF wording/metadata/ID/xref/pagination/Unicode/placeholder
  behavior, image embedding, pack layout/summary, empty vault, reproducibility (manifest
  and PDF byte-identical across exports, date-dependent changes), verification refusal
  on a tampered vault and on rehashed malformed/unsupported-schema payloads, existing
  target refusal (non-empty and empty) without overwrite, staging cleanup/no leftover
  directories, bad inputs, duplicate media, manifest/payload/media/PDF tamper cases
  (including replaced/truncated/date-edited/cover-edited PDF), symlinked manifest/media/
  PDF, oversized manifest rejection, missing paths and build_manifest validation. The
  PDF writer uses `image::RgbImage` test fixtures and `flate2` deterministic
  compression.
- App Rust tests (`apps/app/src-tauri/src/session.rs`, `views.rs`, `media.rs`,
  `archive.rs`, `mobile.rs` and `tests/acceptance.rs`) cover the session gate,
  tamper-while-open, malformed payload, media import/EXIF/bytes-untouched,
  payload-derived views, read-only search/media, reminders, `export_evidence_pack`
  success/reproducibility/read-only refusal/no-folder, existing-target/invalid-date/
  missing-parent/no-vault errors, `ExportSummaryView`/`VaultCopyView`/
  `ShareExportView` camelCase serialization, stored ZIP CRC/format/determinism/
  traversal/symlink/cleanup/post-write CRC verification, live-vault create/open/import
  atomicity/tampered read-only import/WAL+sidecar+unsupported-schema byte preservation/
  post-rename reopen failure recovery/read-only export-copy refusal/export-copy bytes,
  gated pack ZIP export verified with `verify_pack`, cache sweep/discard/incoming
  cleanup, and `PlatformInfo`/app-path/cache-file/share-only validation/desktop
  fail-closed mobile errors, as well as the end-to-end backend acceptance flow including
  two reproducible exports verified by `verify_pack`.
- Frontend Vitest + Testing Library tests cover API argument marshalling (including
  mobile commands), verification banner (entry and vault-level failures), vault gate/
  dialog rejection, timeline filters, entry detail photo loading/errors/stale responses,
  add-entry EXIF prefill/timezone wording/duplicate-picker guards, 20-photo cap,
  mobile draft cleanup/unmount/late-picker guards and mobile Take photo/Add photos
  buttons, timezone/DST timestamp helpers, rooms/search panels (search-race guard),
  reminders, deployment notifications, persisted per-vault notification markers/
  serialized dispatch/restart duplicate suppression, Android scheduled
  reminder ids/sync/cancel/permission/error handling and marker clearing, App tab
  wiring including post-import session recovery, read-only vault-copy disable and
  read-only states, export date/directory flow, cancel no-op, error refresh to
  read-only, re-verify notice clearing (success, failed snapshot and error), tab-switch
  notice clearing, EXIF/GPS metadata hint, `localDateString`, `pickExportDirectory`,
  and mobile gate/auto-open/create/import confirmation/export vault copy/evidence-pack
  ZIP share/close flows.
- CLI integration tests invoke the built binary for `verify-vault` and `verify-pack`:
  `verify-pack` clean output/exit 0, tampered media/manifest/PDF (including missing
  manifest) output and exit 1, missing/non-directory paths exit 2 with stderr;
  `verify-vault` clean/tamper/missing.
- `just check`: `cargo fmt --check`, `scripts/check-offline.sh`, web `check`/`test`/`build`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and
  `scripts/check-docs.sh`.
- `docs/manual-test-m2.md` is the scripted desktop smoke/tamper walkthrough;
  `docs/manual-test-m3.md` covers evidence-pack export, PDF inspection, CLI
  verification/tamper cases, reproducibility, read-only export refusal, cancel/error
  behavior and empty-vault export; `docs/manual-test-m4.md` covers the Android build,
  permissions/offline audit, mobile walkthrough, reminder notifications, vault/pack
  transfer and tamper checks.
- CI runs `just check` on Linux (`just check` recipes are unchanged by M4);
  Android/Windows builds are documented/done locally.

## Dependencies

Recorded in ADRs 0003, 0006 and 0007: `serde`/`serde_json`, `sha2`, `uuid`, `thiserror`,
`rusqlite` (bundled), `clap`, `image` pinned `=0.25.5` (JPEG/PNG/WebP decode for PDF
previews only; later 0.25.x requires Rust 1.85 while the workspace MSRV is 1.80),
`flate2` (deterministic RGB preview compression), Tauri 2 (`dialog`, `notification`
plugins), Svelte 5, Vite, TypeScript. The PDF writer is a small pure-Rust module in
`crates/evidence/src/pdf.rs` instead of `printpdf` so every object, metadata field and
stream byte is deterministic and inspectable; no frontend or app-backend crates were
added for M3 beyond the path dependency on `tenant-evidence-evidence`. M4 adds no new
Cargo or npm dependencies: the Android integration is a local Kotlin plugin using the
annotation API already in `tauri-android`, and evidence-pack ZIP sharing uses the
dependency-free stored ZIP writer in `apps/app/src-tauri/src/archive.rs` (ADR 0008).
Any additional dependency requires a new decision/ADR.
