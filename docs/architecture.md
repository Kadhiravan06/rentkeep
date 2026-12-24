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
crates/evidence/
  src/lib.rs
  src/manifest.rs          manifest v1 build/parse/canonical bytes
  src/pdf.rs               deterministic PDF rendering
  src/pack.rs              write pack directory; verify_pack
crates/cli/
  src/main.rs              clap: verify-vault, verify-pack
apps/app/
  src/                     Svelte 5 + TS UI
  src-tauri/               Tauri 2 config, commands, capabilities
docs/                      design, PRD, architecture, milestones, ADR, plans, status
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

- Tauri 2 app crate with Svelte 5 + Vite + TypeScript in `apps/app/src`.
- Tauri commands expose: vault open/create/current info; room CRUD; append entry with
  media; list/filter entries; media fetch; search; reminder CRUD; verify; export pack.
- Verification state gates mutation: a failed `verify_vault` blocks append/export and
  shows read-only mode with the first failing seq/reason; viewing and search still work.
- File pickers/camera and notifications use Tauri plugins as needed; all local.
- Android keeps the live vault in app-private storage and imports/exports copies via the
  system picker/share sheet; desktop opens a vault at a user-chosen path.
- Svelte stores hold current vault, timeline query state and verification report.
- Desktop dev target Linux; Android uses the same app code with Tauri mobile project in
  `apps/app/src-tauri/gen/android` (generated in M4).

## Testing strategy

- Unit tests in `crates/core` for canonical JSON vectors, hash chain vectors,
  verification detecting edit/delete/reorder/media swap, store transactions, search and
  reminders.
- Integration tests for CLI commands via `assert_cmd`-style invocation or calling library
  functions; evidence pack golden/round-trip tests including reproducibility (export
  twice, compare bytes) and tamper cases (modify entry, manifest, media → verify fails).
- `just check`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo test --workspace`, plus doc/config checks.
- CI runs `just check` on Linux; Android/Windows builds added in later milestones.

## Dependencies

Introduced in the plan's tasks with approval noted in ADR: `serde`, `serde_json`, `sha2`,
`uuid`, `thiserror`, `rusqlite` (bundled), `clap`, `printpdf` (or chosen equivalent),
`exif` helper, `image` for PDF thumbnails, Tauri 2, Svelte 5, Vite, TypeScript. Keep
versions current-stable and minimal.
