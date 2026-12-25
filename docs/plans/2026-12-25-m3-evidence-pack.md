# M3 Evidence Pack Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement full-vault evidence-pack export and standalone verification: canonical manifest v1, deterministic PDF, pack directory writer, `verify-pack` CLI command, in-app export with a date picker and directory picker, reproducibility and tamper tests, and refusal when vault verification fails.

**Architecture:** `crates/evidence` gains `error.rs` (shared `EvidenceError`), `manifest.rs` (manifest v1 structs/build/parse/canonical bytes/date validation), `pdf.rs` (custom deterministic PDF writer using standard Type1 Courier fonts and derived image previews), and `pack.rs` (`write_pack` directory writer with verification gate + `verify_pack` standalone verifier). `crates/cli` adds the `verify-pack <pack-dir>` subcommand. `apps/app/src-tauri` adds an `export_evidence_pack(exportDate, parentDir)` command that calls `Session::ensure_export_allowed()` before `write_pack`; the Svelte UI adds an export-date input, a directory picker and an export notice/error flow. Manifest bytes are canonical JSON (cross-platform identical); PDF bytes are deterministic for the same build/platform because all metadata, ordering, image encodings and text streams are fixed and no wall clock/randomness/HashMap iteration is used.

**Tech Stack:** Rust (`tenant-evidence-core`, `tenant-evidence-evidence`, `tenant-evidence-cli`, `tenant-evidence-app`), `serde`/`serde_json`, `sha2`, `thiserror`, `image` 0.25.5 (jpeg/png/webp decode for PDF previews only), `flate2` (deterministic RGB stream compression for PDF images), `tempfile`/`rusqlite` for tests, Tauri 2 + Svelte 5/Vite/TypeScript frontend.

**Spec:** `docs/design.md` (Evidence pack), `docs/architecture.md` (Evidence pack format / CLI / App and UI), `docs/prd.md` (FR9/FR10), `docs/milestones.md` (M3).

## Global Constraints

- Offline by default; no network calls, telemetry, remote fonts/assets/URLs in app or evidence code. Evidence pack media files are original bytes untouched; PDF images are derived previews only and never replace `media/<sha256>`.
- Product language: "tamper-evident evidence record"; never "court-admissible"; PDF cover and app state the app gives no legal advice. Exports state the no-external-anchoring limitation and verification instructions.
- `crates/core` stays free of Tauri/evidence dependencies. `crates/evidence` depends on `core`; `crates/cli` depends on `core` and `evidence`; app backend adds `tenant-evidence-evidence = { path = "../../../crates/evidence" }`.
- `just` is not installed locally: run recipe commands directly (`cargo fmt --all -- --check`, `./scripts/check-offline.sh`, `npm --prefix apps/app run check`, `npm --prefix apps/app run test`, `npm --prefix apps/app run build`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `./scripts/check-docs.sh`, `cargo build -p tenant-evidence-app`). `just check` must keep running the same set.
- New dependencies are limited to `docs/adr/0007-m3-evidence-dependencies.md` (approved stack in ADR 0003): evidence adds `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `sha2 = "0.10"`, `thiserror = "2"`, `tenant-evidence-core = { path = "../core" }`, `image = { version = "=0.25.5", default-features = false, features = ["jpeg", "png", "webp"] }`, `flate2 = "1"`; dev `tempfile = "3"`, `rusqlite = { version = "0.32", features = ["bundled"] }`. CLI adds `tenant-evidence-evidence = { path = "../evidence" }`. App backend adds path dependency on evidence (no new crates). No frontend dependencies. Exact-pin `image = "=0.25.5"` because later 0.25.x requires Rust 1.85 while the workspace declares `rust-version = "1.80"`. Ask before adding anything else.
- Manifest v1 format is exact: canonical JSON UTF-8 of `{format, export_date, vault_id, chain_head, entry_count, entries}` with `format: "tenant-evidence-pack/v1"` and entries ascending by `seq`, each `{seq, id, entry_hash, prev_hash, payload, media}`; `media[]` items `{sha256, file: "media/<sha256>", mime, byte_len}`. All hashes are lowercase 64-char hex. Full vault only; no subset export.
- PDF determinism: custom writer in `crates/evidence/src/pdf.rs` (no `printpdf`); standard Type1 `Courier`/`Courier-Bold` fonts; WinAnsi/Latin-1 mapping with unsupported Unicode glyphs rendered as `?` in PDF only (manifest/payload keeps full UTF-8); text streams uncompressed ASCII so required wording is grep-able; images decoded with `image`, downscaled to max 640px per side, converted to RGB8 and Flate-compressed at fixed level; undecodable media renders a placeholder line and never fails export; fixed `/Producer (tenant-evidence)`, `/Creator (tenant-evidence)`, `/CreationDate` and `/ModDate` as `D:<YYYYMMDD>000000Z` from `export_date`, `/ID [<manifest_sha><manifest_sha>]`; deterministic ordering (BTreeMap, entry seq order), no wall clock, randomness, or HashMap iteration. PDF must be byte-identical across repeated renders of the same build/platform; manifest bytes identical across platforms. Cross-platform byte-identical PDFs are not promised.
- Export gate: evidence `write_pack` verifies the vault itself and refuses on any verification failure; the app backend additionally calls `Session::ensure_export_allowed()` first so failures surface as `AppError::ReadOnly` and no export folder is created. Never repair the vault. Refuse an existing export target without overwriting; clean up a partially created target on write failure.
- App export UI: date input (`type="date"`, default local `YYYY-MM-DD`) and directory picker choosing the parent folder; pack is written to `<parent>/evidence-pack-<exportDate>/`; export control disabled while busy or read-only; cancel is a no-op; success shows a notice with pack path and manifest SHA-256; failure shows the error and refreshes verification (so tamper during export flips the UI to read-only); re-verify/navigation clears stale export notices; remove the M2 placeholder notice and its test expectation.
- Update `docs/status.md` before and after every task; commit at the end of every task on branch `m3-evidence-pack`; do not push. Merge to `main` only after all tasks, whole-branch review and full local gate.

## Review Focus

- **Reproducibility:** exporting the same vault state with the same `export_date` twice yields byte-identical `manifest.json` and `evidence-pack.pdf`; changing `export_date` changes both deterministically; no map-iteration or filesystem-order dependence; fixed PDF metadata dates/ID/producer. (Pinned in Task 2 PDF, Task 3 pack, Task 5 acceptance tests.)
- **Post-export tampering:** `verify-pack` fails with a clear first location+reason for altered payload, altered/rehashed-entry mismatch, broken prev-hash/chain-head, seq gap/reorder, entry count mismatch, noncanonical/reordered manifest JSON, wrong format/date/uppercase hash, altered media list or path traversal in `file`, changed/truncated/deleted media, missing/empty PDF, missing manifest. Exit 0 clean / 1 verification failure / 2 usage/argument error. (Pinned in Task 3 `pack.rs` and Task 4 CLI tests.)
- **Export refusal and safety:** tampered vault (tamper while open or already open) blocks export via `Session::ensure_export_allowed` with `ReadOnly` and creates no export folder; `write_pack` also refuses failed verification directly; existing target refused without overwriting; missing/not-directory parent yields clear error; partial writes cleaned up; empty vault exports and verifies; export does not mutate the vault. (Pinned in Task 3 pack, Task 5 session/acceptance tests.)
- **Required wording and semantics:** PDF contains "tamper-evident", "not legal advice", the no-external-anchoring limitation, `verify-pack` instructions including `manifest.json`, `media/<sha256>` and `evidence-pack.pdf`, manifest SHA-256, chain head and every entry hash, UTC timestamps; never "court-admissible"; original media bytes are untouched in `media/` and equal vault bytes. (Pinned in Task 2/3 tests.)
- **Unicode/media edge cases:** manifest preserves emoji/CJK/control characters and canonical escaping; PDF renders unsupported glyphs as `?` without failing and remains deterministic; valid PNG/JPEG/WebP decodes embed image XObjects; invalid-but-hash-valid media bytes (existing 7-byte JPEG magic fixture) render a placeholder and still export/verify; duplicate media across entries is written once and verified once. (Pinned in Task 1/2/3 tests.)

---

### Task 1: Evidence crate manifest v1 and shared error type

**Files:**
- Create: `crates/evidence/src/error.rs`, `crates/evidence/src/manifest.rs`, `docs/adr/0007-m3-evidence-dependencies.md`
- Modify: `crates/evidence/Cargo.toml`, `crates/evidence/src/lib.rs`, `scripts/check-docs.sh`

**Interfaces:**
- Consumes: core `Vault`, `VaultError`, `Entry`, `canonical_json`, `CanonicalError`, `to_hex`, `from_hex_32`, `GENESIS_PREV_HASH`.
- Produces:
  - `EvidenceError` (`thiserror::Error`) in `error.rs` re-exported from `lib.rs`:
    ```rust
    pub enum EvidenceError {
        #[error("io error: {0}")] Io(#[from] std::io::Error),
        #[error(transparent)] Vault(#[from] VaultError),
        #[error("canonical json error: {0}")] Canonical(#[from] CanonicalError),
        #[error("invalid export date: {0}")] InvalidExportDate(String),
        #[error("verification failed at entry {seq}: {reason}")]
        VerificationFailed { seq: i64, reason: String },
        #[error("export directory already exists: {0}")] ExportExists(String),
        #[error("invalid manifest: {0}")] InvalidManifest(String),
        #[error("not a directory: {0}")] NotADirectory(String),
        #[error("pdf error: {0}")] Pdf(String),
        #[error("json error: {0}")] Json(#[from] serde_json::Error),
    }
    ```
  - `crates/evidence/src/lib.rs`: `pub mod error; pub mod manifest; pub mod pdf; pub mod pack;` (add `pdf`/`pack` modules in later tasks; for this task declare `error` and `manifest` only) and re-exports `pub use error::EvidenceError; pub use manifest::{build_manifest, manifest_bytes, parse_manifest, validate_export_date, PackEntry, PackManifest, PackMedia, MANIFEST_FILE, MEDIA_DIR, PACK_FORMAT, PDF_FILE};`
  - Constants: `PACK_FORMAT = "tenant-evidence-pack/v1"`, `MANIFEST_FILE = "manifest.json"`, `PDF_FILE = "evidence-pack.pdf"`, `MEDIA_DIR = "media"`.
  - `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]` structs with exact snake_case field names:
    ```rust
    pub struct PackManifest { pub format: String, pub export_date: String, pub vault_id: String,
        pub chain_head: String, pub entry_count: u64, pub entries: Vec<PackEntry> }
    pub struct PackEntry { pub seq: i64, pub id: String, pub entry_hash: String, pub prev_hash: String,
        pub payload: serde_json::Value, pub media: Vec<PackMedia> }
    pub struct PackMedia { pub sha256: String, pub file: String, pub mime: String, pub byte_len: u64 }
    ```
  - `pub fn validate_export_date(date: &str) -> Result<(), EvidenceError>` — exact `YYYY-MM-DD`, year `0001..=9999`, month 1..=12, day valid for month with leap-year rule (divisible by 4, not 100 unless 400); reject everything else with `InvalidExportDate`.
  - `pub fn is_lower_hex_32(s: &str) -> bool` — exactly 64 chars, all `0-9`/`a-f`, `from_hex_32(s).is_some()`.
  - `pub fn sha256_hex(bytes: &[u8]) -> String` — lowercase SHA-256 hex.
  - `pub fn build_manifest(vault: &Vault, export_date: &str) -> Result<PackManifest, EvidenceError>` — validates export date; reads `vault.entries()`; maps each entry to `PackEntry` with `seq`, `id` (entry.id), `entry_hash = to_hex(entry.entry_hash)`, `prev_hash = to_hex(entry.prev_hash)`, `payload = entry.payload`, and `media` derived from `payload["media"]` array items (`sha256`, `mime`, `byte_len`) with `file = format!("media/{sha256}")`; malformed payload media yields `InvalidManifest`; `vault_id = vault.vault_id()?`; `entry_count = entries.len() as u64`; `chain_head = to_hex(last entry_hash)` or 64 zeros when empty; `format = PACK_FORMAT`.
  - `pub fn manifest_bytes(manifest: &PackManifest) -> Result<Vec<u8>, EvidenceError>` — `canonical_json(&serde_json::to_value(manifest)?)`.
  - `pub fn parse_manifest(bytes: &[u8]) -> Result<PackManifest, EvidenceError>` — parse JSON (`InvalidManifest` on parse error), canonicalize parsed `Value` and require bytes equal (`InvalidManifest("manifest.json is not canonical JSON")` if different), deserialize with deny_unknown_fields (`InvalidManifest`), then validate fields: format equals `PACK_FORMAT`; export date valid (report as `InvalidManifest` here); `vault_id` non-empty; `chain_head` lower hex32; `entry_count == entries.len() as u64`; each entry `seq >= 1`, `id` non-empty, `entry_hash`/`prev_hash` lower hex32, `payload` is a JSON object, media items have lower hex32 `sha256`, `file == format!("media/{sha256}")`, non-empty `mime`, valid non-negative integer `byte_len`. Chain/linkage/payload-file checks belong to `verify_pack` (Task 3).
- Create `docs/adr/0007-m3-evidence-dependencies.md` (Status: accepted, within ADR 0003 approved stack) recording the exact dependency list above and why: serde/serde_json derive+canonical manifest structs, sha2 hashing, thiserror errors, image decode/resize for PDF previews only (WebP/PNG/JPEG -> RGB8), flate2 deterministic RGB stream compression, exact image pin for MSRV 1.80; custom minimal PDF writer chosen instead of `printpdf` to guarantee deterministic metadata/streams and avoid font/metadata nondeterminism; no new app/frontend crates. Add `docs/adr/0007-m3-evidence-dependencies.md` to `scripts/check-docs.sh` required list.

- [ ] **Step 1: Add dependencies, ADR and docs check**
  Update `crates/evidence/Cargo.toml` with the dependencies/dev-dependencies from Global Constraints. Add ADR 0007 and required-doc entry. Run `cargo fmt --all`.

- [ ] **Step 2: Write failing manifest tests** in `crates/evidence/src/manifest.rs` under `#[cfg(test)]`:
  - `validates_strict_export_dates`: accepts `2026-12-25`, `2024-02-29`, `2000-02-29`; rejects `2026-02-29`, `1900-02-29`, `2026-13-01`, `2026-00-10`, `2026-12-00`, `2026-12-32`, `2026-1-01`, `26-01-01`, `2026-12-25\n`, `""`, `garbage`.
  - `builds_and_parses_canonical_manifest_for_entries_with_media`: create temp vault (`tempfile`), add room `Kitchen`, append two entries (first with JPEG magic bytes `[0xFF,0xD8,0xFF,0xE0,1,2,3]` and room), build manifest with `2026-12-25`; assert `format == PACK_FORMAT`, `export_date`, `vault_id == vault.vault_id()`, `entry_count == 2`, `chain_head == vault.chain_head_hex()` (lowercase), entries seq `[1,2]`, entry hashes/prev hashes lowercase hex equal entries' hashes, payload equals vault entry payload, media item has `sha256 == "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184"`, `file == "media/<sha>"`, `mime == "image/jpeg"`, `byte_len == 7`; `manifest_bytes(&manifest)` equals `canonical_json(&serde_json::to_value(&manifest).unwrap())`, contains no whitespace, starts with `{"chain_head":` (first sorted key); `parse_manifest(&bytes) == Ok(manifest)`; empty vault yields `entry_count == 0`, `entries == []`, `chain_head == "0".repeat(64)` and round-trips.
  - `preserves_unicode_and_control_characters_in_payload`: append entry with title/body/room `Quote " and \n \u{1} 😀 café 管理`; build/parse round-trips payload values exactly; `manifest_bytes` contains UTF-8 emoji and `\u0001` escape.
  - `parse_rejects_noncanonical_invalid_and_missing_fields`: take valid manifest bytes and assert `InvalidManifest` for each: pretty-printed/reordered JSON (`serde_json::to_vec_pretty`), invalid UTF-8/JSON, changed `format`, invalid `export_date`, uppercase hash in `chain_head` or `entry_hash`, wrong `entry_count`, missing required field (`format` removed), extra unknown field (add `"extra":1` then canonicalize), media `file: "media/../evil"`, media sha uppercase/short, negative/float `byte_len` (canonical_json rejects floats), entry `seq: 0`, empty `vault_id`, non-object payload (`"payload": "x"`), non-object manifest (`[]`); assert `InvalidExportDate` from `validate_export_date` and `build_manifest(&vault, "2026-02-29")`.
  - `sha256_hex_known_vector`: empty bytes -> `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`; `b"abc"` -> `ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad`.

- [ ] **Step 3: Run tests, confirm failure**
  `cargo test -p tenant-evidence-evidence` — FAIL (missing modules/functions).

- [ ] **Step 4: Implement**
  Add `error.rs`, `manifest.rs`, update `lib.rs`. Keep code free of `unsafe`, `unwrap` in library paths, and wall-clock/randomness. Use `to_hex`/`from_hex_32`/`canonical_json` from core.

- [ ] **Step 5: Run tests and commit**
  `cargo test -p tenant-evidence-evidence` — PASS; `cargo clippy -p tenant-evidence-evidence --all-targets -- -D warnings` — PASS; `./scripts/check-docs.sh` — `docs ok`. Update `docs/status.md`, then commit:
  ```bash
  git add crates/evidence docs/adr/0007-m3-evidence-dependencies.md scripts/check-docs.sh docs/status.md Cargo.lock
  git commit -m "add evidence pack manifest v1 and dependencies"
  ```

---

### Task 2: Deterministic PDF renderer

**Files:**
- Create: `crates/evidence/src/pdf.rs`
- Modify: `crates/evidence/src/lib.rs`

**Interfaces:**
- Consumes: `PackManifest`, `PackEntry`, `PackMedia`, `PACK_FORMAT`, `MANIFEST_FILE`, `PDF_FILE`, `MEDIA_DIR`, `validate_export_date`, `EvidenceError`; `image` and `flate2`.
- Produces:
  - `pub fn format_utc_ms(ms: i64) -> String` — UTC `YYYY-MM-DD HH:MM:SS UTC` using integer civil-date arithmetic (supports pre-1970 via Euclidean division; e.g. `0` -> `1970-01-01 00:00:00 UTC`, `1_798_038_043_000` -> `2026-12-23 15:00:43 UTC`, `1_798_103_130_000` -> `2026-12-24 09:05:30 UTC`).
  - `pub fn render_pack_pdf(manifest: &PackManifest, manifest_sha256: &str, media: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, EvidenceError>` — validates export date and manifest sha hex (invalid -> error), renders all pages deterministically and returns PDF bytes. `media` maps lowercase sha256 hex -> original bytes; missing/undecodable entries still render metadata line and a placeholder, never error.
  - Internal constants: page A4 `595 x 842` pt, margins 48pt; fonts `/F1` Courier and `/F2` Courier-Bold; body 9pt line height 12pt; titles/headings 15/12pt; max ~88 chars per 9pt line; max image preview 640px per side at decode, display capped 240x200pt; text uses WinAnsi/Latin-1 mapping (ASCII + Latin-1 0xA0-0xFF + common Windows punctuation `€ ‚ ƒ „ … † ‡ ˆ ‰ Š ‹ Œ Ž ‘ ’ “ ” • – — ˜ ™ š › œ ž Ÿ`; all other chars -> `?`); PDF literal strings escape `\`, `(`, `)`; no compression on text streams; image XObjects `FlateDecode` RGB8 at `Compression::new(6)`.
- PDF document structure/order:
  1. Header `%PDF-1.4\n%\xE2\xE3\xCF\xD3\n`.
  2. Cover page: "tenant-evidence"; "Tamper-evident evidence pack"; `Vault id: <id>`; `Export date: <YYYY-MM-DD>`; `Entries: <entry_count>`; `Chain head: <hex>`; `Manifest SHA-256: <manifest_sha256>`; disclaimer lines containing exact phrases: `This is a tamper-evident evidence record and not legal advice.`, `Verification can show integrity since recording; it does not prove that timestamps or content are true.`, `No external anchoring: someone with write access to the original vault could rewrite the entire chain from genesis. Without an external checkpoint this cannot be detected.`; verification instructions: `Run: tenant-evidence verify-pack <pack-dir>`, `The verifier checks manifest.json, recomputes every entry hash and the chain head, verifies each file under media/<sha256> by SHA-256 and byte length, and confirms evidence-pack.pdf exists.`, `Compare the SHA-256 of manifest.json with the Manifest SHA-256 printed above.`; never include the word `court-admissible`.
  3. Timeline ordered by `entries` order (already seq ascending): per entry `Entry #<seq> - <kind>` (bold), `Title:`, `Room:` (or `not set`), `Recorded at: <format_utc_ms(recorded_at)> (<raw ms>)`, `Occurred at: <format_utc_ms(occurred_at)> (<raw ms>)` or `Occurred at: not set`, `Supersedes: <id>` if present, body wrapped preserving newlines/tabs-to-spaces, each media line `Photo: media/<sha> (<mime>, <byte_len> bytes)` plus thumbnail image or placeholder line `Photo preview unavailable for this file.`, and `Entry id: <id>`, `Previous hash: <prev_hash>`, `Entry hash: <entry_hash>`; page breaks as needed.
  4. Every page ends with footer `tenant-evidence - page <N> of <M>`.
  5. Fixed objects/references order: catalog, pages, page content streams, fonts (`/F1` Courier, `/F2` Courier-Bold), image XObjects registered in first-appearance order across entries, shared resources dict, info dict (`/Title (tenant-evidence evidence pack)`, `/Author (tenant-evidence)`, `/Creator (tenant-evidence)`, `/Producer (tenant-evidence)`, `/CreationDate (D:<YYYYMMDD>000000Z)`, `/ModDate` same), trailer with `/ID [<manifest_sha256><manifest_sha256>]` and correct `startxref`/`%%EOF`.

- [ ] **Step 1: Write failing PDF tests** in `crates/evidence/src/pdf.rs`:
  - Helper builds a `PackManifest` (valid hashes, export date `2026-12-25`, two entries: one with recorded/occurred timestamps, title/body/room/media, one plain) and a media map with a valid 2x2 PNG generated via `image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([255, 0, 0])))` encoded into a `Cursor<Vec<u8>>` (`ImageFormat::Png`), plus the 7-byte invalid JPEG fixture under its sha.
  - `pdf_contains_required_wording_metadata_hashes_and_timestamps`: render; assert starts with `%PDF-1.4`, ends with `%%EOF\n`, contains `xref`, `startxref`; lossy string contains `Tamper-evident evidence pack`, `tamper-evident evidence record and not legal advice`, `No external anchoring`, `tenant-evidence verify-pack`, `manifest.json`, `media/<sha256>`, `evidence-pack.pdf`, `Manifest SHA-256`, chain head, `Previous hash:`, `Entry hash:`, entry title/body/room/kind, `2026-12-23 15:00:43 UTC`, `2026-12-24 09:05:30 UTC`, `/CreationDate (D:20261225000000Z)`, `/ModDate (D:20261225000000Z)`, `/Producer (tenant-evidence)`, `/ID [<sha><sha>]`; does not contain `court-admissible` (case-insensitive). Assert xref offset points at `xref` and object count matches `/Size`.
  - `pdf_is_deterministic_and_date_dependent`: render twice -> equal bytes; change `export_date` to `2026-12-26` -> bytes differ and contain `D:20261226000000Z`; `format_utc_ms` cases as in Interfaces.
  - `pdf_embeds_decodable_images_and_placeholders_invalid_ones`: with valid PNG in map, output contains `/Subtype /Image`, `/ColorSpace /DeviceRGB`, `/Filter /FlateDecode`, `/Width 2`, `/Height 2`; with invalid JPEG bytes, render still Ok and contains `Photo preview unavailable for this file.` and media metadata line; missing sha from map also placeholder and Ok.
  - `pdf_wraps_long_text_multiple_pages_and_unicode`: entry body > 3000 chars with newlines, quotes, parentheses, backslash, emoji, CJK, control char; render Ok, contains `page 1 of`, at least two `/Type /Page` occurrences (not `/Type /Pages`), contains `?` replacement, does not contain raw emoji UTF-8; deterministic across two renders.

- [ ] **Step 2: Run tests, confirm failure** `cargo test -p tenant-evidence-evidence pdf` — FAIL.

- [ ] **Step 3: Implement `pdf.rs`**
  Build small internal PDF writer (objects, xref, text layout, WinAnsi escaping, UTC civil date from Unix ms using Howard Hinnant `civil_from_days` algorithm with Euclidean day split, image decode with `image::load_from_memory`, `thumbnail(640, 640)` when larger, `to_rgb8`, Flate zlib encode). Keep all object ids/order deterministic; no HashMap; use `BTreeMap`/`Vec`. Use `Result<_, EvidenceError>` for invalid inputs and PDF construction issues (`EvidenceError::Pdf`). Ensure no `unwrap`/panic on malformed media or text.

- [ ] **Step 4: Run tests and commit**
  `cargo test -p tenant-evidence-evidence` — PASS; `cargo clippy -p tenant-evidence-evidence --all-targets -- -D warnings` — PASS; `cargo fmt --all -- --check`. Update `docs/status.md`, commit:
  ```bash
  git add crates/evidence/src/pdf.rs crates/evidence/src/lib.rs docs/status.md
  git commit -m "add deterministic evidence pack pdf renderer"
  ```

---

### Task 3: Pack writer and standalone verifier

**Files:**
- Create: `crates/evidence/src/pack.rs`
- Modify: `crates/evidence/src/lib.rs`

**Interfaces:**
- Consumes: `Vault`, `VaultError`, `verify` report, `canonical_json`, `entry_hash`, `GENESIS_PREV_HASH`, `from_hex_32`, `to_hex`, manifest/pdf APIs and constants.
- Produces:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct PackSummary { pub path: PathBuf, pub export_date: String, pub entry_count: u64,
      pub media_count: u64, pub chain_head: String, pub manifest_sha256: String }
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct PackFailure { pub location: String, pub reason: String }
  // Display: "{location}: {reason}"
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct PackVerifyReport { pub ok: bool, pub entries_checked: u64, pub media_checked: u64,
      pub chain_head: String, pub manifest_sha256: String, pub first_failure: Option<PackFailure> }
  pub fn pack_dir_name(export_date: &str) -> String // "evidence-pack-<date>"
  pub fn write_pack(vault: &Vault, export_date: &str, parent_dir: &Path) -> Result<PackSummary, EvidenceError>
  pub fn verify_pack(pack_dir: &Path) -> Result<PackVerifyReport, EvidenceError>
  ```
  Re-export all from `lib.rs`.
- `write_pack` behavior:
  1. `validate_export_date(export_date)?` before touching the filesystem.
  2. `let report = vault.verify()?;` if `!report.ok` return `EvidenceError::VerificationFailed { seq, reason }` from `report.first_failure` (fallback seq 0 / "verification failed").
  3. `if !parent_dir.is_dir()` return `EvidenceError::NotADirectory(parent_dir.display())`.
  4. `target = parent_dir.join(pack_dir_name(export_date))`; `fs::create_dir(&target)`: `AlreadyExists` -> `ExportExists(target.display())`; other -> `Io`. On any later error remove the created target with `fs::remove_dir_all` (ignore cleanup error) and return the error.
  5. Build manifest via `build_manifest(vault, export_date)?`; `bytes = manifest_bytes(&manifest)?`; `manifest_sha256 = sha256_hex(&bytes)`; collect unique media bytes by iterating entries' media in order into `BTreeMap<String, Vec<u8>>` using `vault.get_media(&from_hex_32(&sha).ok_or(...)?)?` (dedupe by sha); `pdf = render_pack_pdf(&manifest, &manifest_sha256, &media)?`; create `target/media`; write `manifest.json` exact canonical bytes, `evidence-pack.pdf`, and each `media/<sha>` exact original bytes (BTreeMap sorted order). Return `PackSummary { path: target, export_date, entry_count: manifest.entry_count, media_count: media.len() as u64, chain_head: manifest.chain_head, manifest_sha256 }`.
- `verify_pack` behavior:
  1. If `!pack_dir.is_dir()` -> `Err(EvidenceError::NotADirectory(...))` (CLI exit 2). Other issues below return `Ok(report)` with `ok: false` and first failure.
  2. Read `manifest.json`: missing/unreadable -> failure location `"manifest.json"`, reason `manifest.json is missing or unreadable: <err>`; empty for checksum/chain_head. Otherwise compute `manifest_sha256 = sha256_hex(&raw)`, then `parse_manifest(&raw)` error -> failure location `"manifest.json"`, reason `err.to_string()`.
  3. Chain/payload validation in entry order; report location `"entry <seq>"` and `entries_checked` = entries successfully verified before failure:
     - seq must equal index+1, else reason `sequence gap: expected entry <expected>, found <seq>`.
     - `prev_hash` must equal expected previous hash (start `GENESIS_PREV_HASH`), else `previous entry hash does not match`.
     - `payload` must be JSON object; `canonical_json(&payload)` must succeed else `payload is not canonical JSON`.
     - `payload.entry_id` (string) must equal manifest entry `id`, else `entry id does not match payload`.
     - `payload.schema` must equal `"tenant-evidence/entry/v1"`, else `unsupported entry schema`.
     - `payload.kind` valid (`condition|repair_request|communication|note`), `title`/`body` strings, `recorded_at` integer, `occurred_at` null or integer, `room`/`supersedes_id` null or string, else `payload is malformed`.
     - Manifest `entry.media` must match payload `media` array exactly in count/order and each item's `sha256`/`mime`/`byte_len` (payload media entries require string sha/mime and integer byte_len), else `media list does not match payload`.
     - Recompute `expected_hash = entry_hash(&expected_prev, &canonical_payload_bytes)`; compare `entry.entry_hash` (lowercase `to_hex`) to computed, else `entry hash does not match payload`.
     - Update `expected_prev = expected_hash`, increment `entries_checked`.
  4. Compare `manifest.chain_head` to `to_hex(&expected_prev)` (64 zeros for empty); mismatch -> failure location `"manifest.json"`, reason `chain head does not match the last entry`. (Empty manifest chain_head must be zeros; verified by this step.)
  5. Collect unique media facts into `BTreeMap<String, u64>` from all entries' media (`sha -> byte_len`; if duplicate sha with conflicting byte_len -> failure at `media/<sha>` reason `conflicting media lengths`). For each sha sorted: read `pack_dir/media/<sha>`; missing/unreadable -> failure location `"media/<sha>"` reason `media file is missing or unreadable: <err>`; length differs -> `media length mismatch: <sha>`; SHA-256 differs -> `media hash mismatch: <sha>`; increment `media_checked` per unique file.
  6. Check `pack_dir/evidence-pack.pdf` is a file with `len() > 0`: missing -> failure location `"evidence-pack.pdf"`, reason `evidence-pack.pdf is missing`; empty -> reason `evidence-pack.pdf is empty`.
  7. Success: `ok: true`, counts, `chain_head = to_hex(&expected_prev)`, `manifest_sha256`, no failure. Failure helper initializes fields consistently (`chain_head` = parsed manifest chain_head when available, else empty; `manifest_sha256` computed when raw manifest read, else empty).

- [ ] **Step 1: Write failing pack tests** in `crates/evidence/src/pack.rs` (dev deps `tempfile`, `rusqlite`):
  - Helpers: `make_vault()` creates temp vault with room and 2 entries (entry 1 has valid 2x2 PNG bytes appended via `AddMedia`, entry 2 has same PNG or no media) using `Vault`; `write_clean()` writes pack to a temp parent with date `2026-12-25` and returns `(tempdir, vault, summary)`.
  - `write_pack_creates_layout_summary_and_verifies_clean`: assert target path ends `evidence-pack-2026-12-25`; `manifest.json`, `evidence-pack.pdf`, `media/<sha>` exist; media file bytes equal original PNG exactly; PDF starts `%PDF-1.4`; summary `export_date`, `entry_count == 2`, `media_count == 1`, `chain_head == vault.chain_head_hex()`, `manifest_sha256` equals SHA-256 of manifest bytes; `verify_pack(&summary.path)` is `Ok(report)` with `ok`, entries_checked 2, media_checked 1, chain_head/manifest_sha256 equal summary; `PackFailure` Display formatting `location: reason`.
  - `write_pack_is_reproducible_and_handles_empty_vault`: export same vault/date to two parent dirs -> `manifest.json` and `evidence-pack.pdf` bytes identical; export same vault/date `2026-12-26` -> manifest bytes differ and PDF differ; empty vault export -> summary entry_count 0 media_count 0 chain_head 64 zeros, media dir exists and is empty, `verify_pack` ok entries 0 media 0; verify vault chain head unchanged after exports.
  - `write_pack_refuses_verification_failure_existing_target_and_bad_inputs`: tamper a vault entry column via `rusqlite::Connection` after append -> `write_pack` returns `Err(EvidenceError::VerificationFailed { seq: 1, .. })` and target dir does not exist; precreate target dir with marker file -> `Err(EvidenceError::ExportExists(_))` and marker still exists; nonexistent parent and parent-that-is-a-file -> `Err(EvidenceError::NotADirectory(_))`; invalid date -> `Err(EvidenceError::InvalidExportDate(_))` and no target created.
  - `verify_pack_detects_manifest_tampering`: copy clean pack to fresh temp dir per case (or rewrite manifest carefully):
    - edit payload `title` to `Edited` (canonical re-encode) -> fail at `entry 1` with `entry hash does not match payload`;
    - edit entry 1 `entry_hash` to zeros -> fail at `entry 1`/`entry hash` (or linkage at entry 2? entry 1 hash mismatch computed catches first);
    - edit entry 2 `prev_hash` to zeros -> fail at `entry 2` with `previous entry hash does not match`;
    - swap/reorder entries or set entry 2 seq to 3 -> fail at `entry 3` or `entry 1` with `sequence gap`;
    - edit chain_head to zeros/other -> fail at `manifest.json` with `chain head does not match the last entry`;
    - edit entry_count -> fail at `manifest.json` (invalid manifest);
    - reorder keys/pretty-print manifest.json -> fail at `manifest.json` canonical;
    - change format -> fail at `manifest.json`;
    - uppercase a hash -> fail at `manifest.json`;
    - edit manifest media byte_len to 8 while payload says 7 -> fail at `entry 1` media list mismatch;
    - set media `file` to `media/../evil` -> fail at `manifest.json` invalid manifest;
    - delete `manifest.json` -> fail at `manifest.json` missing/unreadable.
  - `verify_pack_detects_media_pdf_and_duplicate_media`: tamper media file byte -> fail at `media/<sha>` `hash mismatch`; truncate media -> fail `length mismatch`; delete media -> fail `missing`; delete `evidence-pack.pdf` -> fail at `evidence-pack.pdf` missing; empty PDF -> fail empty; append second entry with identical PNG bytes -> export summary `media_count == 1`, only one media file, verify ok `media_checked == 1`; missing pack dir -> `Err(EvidenceError::NotADirectory(_))`.
  - Maybe `verify_pack_detects_payload_structural_tampering` (rehash isn't needed): edit payload `schema`/`kind`/missing media field and recompute entry_hash + chain_head + downstream entry hashes? Not necessary; simpler directly construct manifest from tampered payload updated with recomputed hashes/head to prove structural checks: build via manifest struct, recompute entry hash with core `entry_hash`, set chain_head, write canonical manifest only, keep media/pdf -> verify fails `unsupported entry schema` / `payload is malformed` / `media list does not match payload`. Include one case changing schema with recomputed hash and head -> failure at entry 1 `unsupported entry schema`.

- [ ] **Step 2: Run tests, confirm failure** `cargo test -p tenant-evidence-evidence pack` — FAIL.

- [ ] **Step 3: Implement `pack.rs` and update `lib.rs` re-exports**. Use `std::fs`, `std::io::ErrorKind`, `BTreeMap`, `BTreeSet`/`BTreeMap` deterministic. Never follow manifest `file` paths directly; derive `media/<sha>` from validated sha.

- [ ] **Step 4: Run tests and commit**
  `cargo test -p tenant-evidence-evidence` — PASS; `cargo clippy -p tenant-evidence-evidence --all-targets -- -D warnings` — PASS; `cargo fmt --all -- --check`. Update `docs/status.md`, commit:
  ```bash
  git add crates/evidence/src/pack.rs crates/evidence/src/lib.rs docs/status.md
  git commit -m "add evidence pack writer and verifier"
  ```

---

### Task 4: CLI `verify-pack`

**Files:**
- Modify: `crates/cli/Cargo.toml`, `crates/cli/src/main.rs`
- Create: `crates/cli/tests/verify_pack.rs`

**Interfaces:**
- Consumes: `tenant_evidence_evidence::{verify_pack, write_pack, EvidenceError}`; core `Vault`, `NewEntry`, `EntryKind`, `AddMedia`; existing CLI conventions (`verify-vault`: exit 0 OK, 1 FAIL, 2 error on stderr `error: ...`).
- Produces:
  - `tenant-evidence verify-pack <pack-dir>` (`Command::VerifyPack { pack_dir: PathBuf }`).
  - On `Ok(report)` with `ok`: print `OK: <entries_checked> entries, <media_checked> media checked, chain head <chain_head>, manifest <manifest_sha256>` and exit 0.
  - On `Ok(report)` with failure: print `FAIL at <PackFailure Display>` (i.e. `FAIL at entry 1: entry hash does not match payload` / `FAIL at media/<sha>: ...` / `FAIL at evidence-pack.pdf: ...` / `FAIL at manifest.json: ...`) and exit 1.
  - On `Err(err)`: print `error: <err>` to stderr and exit 2.

- [ ] **Step 1: Write failing CLI tests** in `crates/cli/tests/verify_pack.rs` using `Command::new(env!("CARGO_BIN_EXE_tenant-evidence"))`:
  - Helper creates temp vault with one entry + photo (valid 2x2 PNG bytes or JPEG magic; use valid PNG encoded via image? CLI dev-deps can avoid image; use a hardcoded 1x1 PNG byte array constant or use JPEG magic 7 bytes since export handles placeholder; use JPEG magic fixture to keep simple) and exports pack via `tenant_evidence_evidence::write_pack(&vault, "2026-12-25", dir.path())`; returns `(TempDir, PathBuf vault, PackSummary)`.
  - `verify_pack_cli_ok`: run `verify-pack <pack path>` -> exit 0; stdout contains `OK: 1 entries, 1 media checked, chain head <summary.chain_head>, manifest <summary.manifest_sha256>`; stderr empty.
  - `verify_pack_cli_reports_tamper`: mutate media file (append byte or flip byte) -> exit 1; stdout contains `FAIL at media/<sha>:` and (`hash mismatch` or `length mismatch`); mutate manifest payload (edit `manifest.json` string `Leaking tap` -> `Edited tap` preserving canonical length) -> exit 1; stdout contains `FAIL at entry 1:`; delete PDF -> exit 1; stdout contains `FAIL at evidence-pack.pdf:`; stderr empty in all.
  - `verify_pack_cli_missing_directory_exits_2`: nonexistent path -> exit 2, stderr starts `error:`, stdout empty; also a regular file path -> exit 2.
- Step 2: Run tests, confirm failure (`cargo test -p tenant-evidence-cli --test verify_pack` missing subcommand). Step 3: Implement CLI. Step 4: `cargo test -p tenant-evidence-cli` PASS; `cargo clippy -p tenant-evidence-cli --all-targets -- -D warnings` PASS; `cargo fmt --all -- --check`. Update `docs/status.md`, commit:
  ```bash
  git add crates/cli docs/status.md Cargo.lock
  git commit -m "add verify-pack cli command"
  ```

---

### Task 5: App backend export command and acceptance test

**Files:**
- Modify: `apps/app/src-tauri/Cargo.toml`, `apps/app/src-tauri/src/error.rs`, `apps/app/src-tauri/src/views.rs`, `apps/app/src-tauri/src/session.rs`, `apps/app/src-tauri/src/lib.rs`, `apps/app/src-tauri/tests/acceptance.rs`

**Interfaces:**
- Consumes: `tenant_evidence_evidence::{write_pack, verify_pack, EvidenceError, PackSummary}`; existing `Session`, `AppError`, `VaultSnapshot`, `now_ms`.
- Produces:
  - `AppError` adds `#[error(transparent)] Export(#[from] tenant_evidence_evidence::EvidenceError)`. Note `ReadOnly` is still returned first by the session gate on failed verification.
  - `views.rs`: `ExportSummaryView` `#[serde(rename_all = "camelCase")]` `{ path: String, export_date: String, entry_count: u64, media_count: u64, chain_head: String, manifest_sha256: String }` with `impl From<PackSummary>` (`path` via `to_string_lossy().into_owned()`).
  - `Session::export_evidence_pack(&mut self, export_date: &str, parent_dir: &str) -> Result<ExportSummaryView, AppError>`: call `self.ensure_export_allowed()?` (re-verifies and blocks read-only with `AppError::ReadOnly`), then take `open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?`, call `write_pack(&open.vault, export_date, Path::new(parent_dir))?`, return `Ok(summary.into())`. Does not mutate snapshot/verification beyond the gate's refresh; no vault writes.
  - `lib.rs` Tauri command `export_evidence_pack(state, export_date: String, parent_dir: String) -> Result<ExportSummaryView, String>` (async, locks session, maps error to string), registered in `generate_handler!`; JS args `exportDate`, `parentDir`.
  - App crate Cargo.toml dependency `tenant-evidence-evidence = { path = "../../../crates/evidence" }`.

- [ ] **Step 1: Write failing backend tests** in `apps/app/src-tauri/src/session.rs`:
  - `export_evidence_pack_creates_pack_and_verifies`: temp vault + room + entry with photo path (write JPEG magic bytes to temp file), export `2026-12-25` into a temp parent; assert `view.path` ends with `evidence-pack-2026-12-25`, `view.export_date == "2026-12-25"`, `entry_count == 1`, `media_count == 1`, `chain_head == snapshot.info.chain_head`, `manifest_sha256.len() == 64`; files `manifest.json`, `evidence-pack.pdf`, `media/<sha>` exist; `tenant_evidence_evidence::verify_pack(Path::new(&view.path)).unwrap().ok`; snapshot unchanged/read_only false; second export same vault/date into another parent yields identical manifest and pdf bytes.
  - `export_evidence_pack_blocks_read_only_invalid_date_and_existing_target`: after tamper to entry column (or meta chain_head) while open, call export -> `Err(AppError::ReadOnly { .. })` and no `evidence-pack-...` directory created; clean session invalid date -> `Err(AppError::Export(EvidenceError::InvalidExportDate(_)))`; precreate target dir with marker -> `Err(AppError::Export(EvidenceError::ExportExists(_)))` and marker preserved; missing parent -> `Err(AppError::Export(EvidenceError::NotADirectory(_)))`; export without vault -> `Err(AppError::NoVaultOpen)` via change? (ensure_export_allowed returns NoVaultOpen before open; assert).
  - `views::tests` adds `export_summary_view_serializes_camel_case` checking JSON keys `path/exportDate/entryCount/mediaCount/chainHead/manifestSha256` and no snake_case.
- Update `apps/app/src-tauri/tests/acceptance.rs`: before the tamper step (after reminders/search assertions), export the real M2-style vault to two parent dirs for date `2026-12-25`; assert pack path/layout; `verify_pack` ok for both; manifest bytes and PDF bytes identical across the two exports; then tamper and existing checks remain, plus `session.export_evidence_pack("2026-12-25", another_parent)` returns `Err(AppError::ReadOnly { seq: 1, .. })` and the target folder does not exist. Use `tenant_evidence_evidence::verify_pack` in acceptance test (normal dependency).

- [ ] **Step 2: Run tests, confirm failure** `cargo test -p tenant-evidence-app --lib export` (and acceptance) — FAIL. Step 3: Add dependency/error/view/method/command/registration and update acceptance test. Step 4: `cargo test -p tenant-evidence-app` PASS; `cargo clippy --workspace --all-targets -- -D warnings` PASS; `cargo fmt --all -- --check`. Update `docs/status.md`, commit:
  ```bash
  git add apps/app/src-tauri docs/status.md Cargo.lock
  git commit -m "add app evidence pack export command"
  ```

---

### Task 6: Frontend export UI, directory picker and date picker

**Files:**
- Modify: `apps/app/src/lib/types.ts`, `apps/app/src/lib/api.ts`, `apps/app/src/lib/api.test.ts`, `apps/app/src/lib/dialogs.ts`, `apps/app/src/lib/time.ts`, `apps/app/src/lib/time.test.ts`, `apps/app/src/App.svelte`, `apps/app/src/App.test.ts`, `apps/app/src/app.css`
- Create: `apps/app/src/lib/dialogs.test.ts`

**Interfaces:**
- Consumes: existing `call`, `invoke`, Tauri dialog `open`, App shell `applyMutation`/error/notice/snapshot states.
- Produces:
  - `types.ts`: `export interface ExportSummary { path: string; exportDate: string; entryCount: number; mediaCount: number; chainHead: string; manifestSha256: string; }`
  - `api.ts`: `export function exportEvidencePack(exportDate: string, parentDir: string): Promise<ExportSummary>` invoking `export_evidence_pack` with `{ exportDate, parentDir }`.
  - `dialogs.ts`: `export async function pickExportDirectory(): Promise<string | null>` calling `open({ title: 'Choose export folder', directory: true, multiple: false })`, returning string or null (ignore array).
  - `time.ts`: `export function localDateString(now: Date = new Date()): string` returning local `YYYY-MM-DD` using `getFullYear/getMonth/getDate` with `pad2` (usable as date input default).
  - `App.svelte`: state `let exportDate = $state(localDateString());`; `async function handleExport(): Promise<void>`:
    - return immediately if `busy || !snapshot || snapshot.info.readOnly || exportDate.trim() === ''`;
    - `busy = true; error = null;` then try directory picker `const parentDir = await dialogs.pickExportDirectory(); if (!parentDir) return;` (cancel leaves prior notice untouched); then `notice = null; const result = await api.exportEvidencePack(exportDate, parentDir); notice = \`Exported evidence pack to ${result.path} (${result.entryCount} entries, ${result.mediaCount} media, manifest ${result.manifestSha256}).\`;`
    - catch: `error = messageOf(err);` if snapshot, try `snapshot = await api.verifyVault(); syncSelection();` catch ignored (same refresh pattern as `applyMutation`); finally `busy = false`.
    - controls in `.vault-actions`: label `Export date` wrapping `<input type="date" aria-label="Export date" bind:value={exportDate} disabled={busy || snapshot.info.readOnly} />`; `Export full evidence pack` button calls `handleExport()`, disabled `busy || snapshot.info.readOnly`; remove M2 placeholder string and `handleExport` placeholder; add hint `<p class="export-hint">Writes evidence-pack-YYYY-MM-DD/ (evidence-pack.pdf, manifest.json and original media) into a folder you choose.</p>` below actions. `applyMutation` already sets `notice = null` on successful re-verify/mutation; successful re-verify clears export notice.
  - Tests:
    - `time.test.ts`: `localDateString` formats local dates with zero padding (`new Date(2026, 11, 25, 23, 59)` -> `2026-12-25`, `new Date(2026, 0, 5)` -> `2026-01-05`).
    - `api.test.ts`: add `await api.exportEvidencePack('2026-12-25', '/tmp/exports')` assertion invoking `'export_evidence_pack'` with `{ exportDate: '2026-12-25', parentDir: '/tmp/exports' }`.
    - `dialogs.test.ts`: mock `@tauri-apps/plugin-dialog` `{ open: vi.fn(), save: vi.fn() }`; assert `pickExportDirectory()` calls `open({ title: 'Choose export folder', directory: true, multiple: false })` and returns string/null.
    - `App.test.ts`: add `exportEvidencePack: vi.fn()` to `vi.mock('./lib/api')` and `pickExportDirectory: vi.fn()` to `vi.mock('./lib/dialogs')`; update existing writable-vault test (remove M2 placeholder click assertion; keep button enabled check); add:
      - `exports evidence pack with chosen date and directory`: open writable vault; `pickExportDirectory` -> `/tmp/exports`; `exportEvidencePack` -> `{ path: '/tmp/exports/evidence-pack-2026-12-25', exportDate: '2026-12-25', entryCount: 2, mediaCount: 1, chainHead: 'cd'.repeat(32), manifestSha256: 'ef'.repeat(32) }`; set export date input to `2026-12-25`; click export; expect call `('2026-12-25', '/tmp/exports')`; status notice contains `Exported evidence pack to /tmp/exports/evidence-pack-2026-12-25` and manifest sha; no `implemented in M3` text.
      - `cancels export without calling backend`: picker null; click export; `exportEvidencePack` not called; no export notice.
      - `shows export error and refreshes verification to read-only`: `exportEvidencePack` rejects `new Error('verification failed at entry 1: ...; the vault is read-only')`; `verifyVault` resolves read-only failed snapshot; click export; error alert contains `verification failed at entry 1`; failure banner appears; export button and date input disabled.
      - `clears export notice after successful re-verify`: after export succeeds, `verifyVault` resolves same writable snapshot; click `Re-verify`; expect `queryByText(/Exported evidence pack/)` null.
      - update `shows the failure banner and blocks export for a failed snapshot` to also assert date input disabled.

- [ ] **Step 1: Write failing frontend tests** (above). Step 2: run `npm --prefix apps/app run test` — FAIL on missing export API/dialog/behavior. Step 3: Implement types/api/dialogs/time/App/css. Step 4: `npm --prefix apps/app run check` (0 errors/warnings), `npm --prefix apps/app run test` (all pass), `npm --prefix apps/app run build` succeeds; `cargo fmt --all -- --check`. Update `docs/status.md`, commit:
  ```bash
  git add apps/app/src docs/status.md
  git commit -m "add in-app evidence pack export with date picker"
  ```

---

### Task 7: Documentation, manual test and final M3 verification

**Files:**
- Create: `docs/manual-test-m3.md`
- Modify: `docs/architecture.md`, `docs/manual-test-m2.md`, `docs/status.md`, `docs/plan.md`, `README.md`, `scripts/check-docs.sh` (add `docs/manual-test-m3.md`)

**Interfaces:**
- Consumes: all previous tasks; CLI binary `tenant-evidence` (`verify-vault`, `verify-pack`); app export UI.
- Produces updated docs and final verified state. No new code interfaces.

- [ ] **Step 1: Write `docs/manual-test-m3.md`** covering:
  - Export from a real vault (create/open vault with entries/photos, click Export with chosen date and folder; verify `<parent>/evidence-pack-<date>/` contains `evidence-pack.pdf`, `manifest.json`, `media/<sha256>` with original photo bytes; PDF cover wording: tamper-evident, not legal advice, no external anchoring, verification instructions, manifest SHA-256 and chain head; timeline entries, hashes, photos; export notice shows path + manifest SHA-256).
  - Run CLI: `cargo run -p tenant-evidence-cli --bin tenant-evidence -- verify-pack <pack-dir>` -> `OK: ...` exit 0; tamper a copy's media byte / manifest payload / remove PDF -> `FAIL at ...` exit 1; missing dir -> exit 2 with `error:`.
  - Reproducibility: export same vault same date to two folders, `cmp` manifest.json and evidence-pack.pdf identical; different date differs; export different folder.
  - Read-only gate: tamper vault, reopen or focus, export button/date disabled; if backend called (`ensure_export_allowed`) it refuses and creates no folder.
  - Empty vault export/verify passes.
- [ ] **Step 2: Update `docs/architecture.md`**:
  - Repository layout: `crates/evidence/src/{error,manifest,pdf,pack}.rs` and `docs/manual-test-m3.md`.
  - Evidence pack section: exact custom PDF writer determinism rules (font/WinAnsi fallback, uncompressed ASCII text streams, max 640px RGB previews Flate compressed, placeholder for undecodable media, fixed Info/ID/metadata, UTC formatting, no wall clock/random map order), manifest parse/canonical/lowercase hex validation, `write_pack` gate/target refusal/cleanup/summary, `verify_pack` checks/order/failure locations/exit codes, empty vault/duplicate media, media path derivation preventing traversal.
  - CLI section: `verify-pack` output/exit codes.
  - App/UI section: `export_evidence_pack(exportDate, parentDir)` command/DTO `ExportSummaryView`/Session gate, UI export date default local date/directory picker/cancel/notice/error refresh/re-verify clears notice, M2 placeholder removed.
  - Dependencies/testing strategy: ADR 0007 crates, evidence/CLI/app tests incl reproducibility and tamper.
- [ ] **Step 3: Update other docs**
  - `docs/manual-test-m2.md` step 11 wording: replace "Evidence pack export is visibly marked as coming in M3, not faked." with reference to `docs/manual-test-m3.md` (M2-era placeholder replaced by real export in M3).
  - `docs/plan.md`: M3 row link/status complete.
  - `README.md`: status M0–M3 complete, mention evidence pack export + `verify-pack`, manual scripts.
  - `scripts/check-docs.sh`: add `docs/manual-test-m3.md` to required list.
  - `docs/status.md`: mark M3 complete, final verification results with exact counts, next action write/execute M4 plan; keep note no remote/push and local `just` gap.
- [ ] **Step 4: Full direct-equivalent gate** (quote outputs):
  `cargo fmt --all -- --check`; `./scripts/check-offline.sh`; `npm --prefix apps/app run check`; `npm --prefix apps/app run test`; `npm --prefix apps/app run build`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `./scripts/check-docs.sh`; `cargo build -p tenant-evidence-app`. Fix any failures before committing.
- [ ] **Step 5: Commit**
  ```bash
  git add docs README.md scripts/check-docs.sh apps/app/src-tauri docs/status.md
  git commit -m "document and verify m3 evidence pack"
  ```

---

## Final verification and review (after Task 7)

1. Run the full direct-equivalent gate above on the finished branch; record results in `docs/status.md` if anything changed.
2. Run a fresh-context whole-branch review (read-only reviewer) covering determinism, tamper verification, export gate/path safety, wording guardrails, Unicode/media edge cases and test gaps; fix High/Medium and inexpensive valid Lows test-first in one follow-up commit.
3. Delete the SDD progress workspace if finished, use `finishing-a-development-branch`, confirm clean tree, and ask the user before any push/remote. Local fast-forward merge to `main` is allowed only after all gates pass and the review is addressed; then record the merge in `docs/status.md` and delete the merged branch. Do not start M4 until M3 is merged.
