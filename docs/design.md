# tenant-evidence — design

Date: 2026-12-23
Status: approved
Working title: **tenant-evidence** (final name checked before release, see M5)

## Intent

Renters lose deposit disputes when they cannot show what a flat looked like at move-in,
when they reported a broken appliance, or that the landlord ignored it. Photos sit in a
camera roll, repair requests in chat threads, notices on paper.

tenant-evidence is a local-first privacy app for renters on desktop (Linux, Windows) and
Android. It records apartment condition, repair requests and landlord communications in
a tamper-evident, hash-chained timeline, and exports a reproducible evidence pack for
disputes.

Product language: **"tamper-evident evidence record"**, never "court-admissible". The
app gives no legal advice and says so in the UI and in every export.

## Why now

Existing tools are landlord-facing property management software or tiny offline vaults;
no maintained open-source cross-platform tool for renters was found (see
`../tenant-evidence-kit/notes/RESEARCH.md`).

## Goals

- Record rooms, entries (condition notes, repair requests, communications, notes) with
  photos and timestamps on phone and desktop, entirely offline.
- Detect edits, deletions, reordering or media substitution inside a vault with a
  SHA-256 hash chain.
- Export a self-contained evidence pack whose chain and media can be re-verified by a
  recipient without the app's database.
- Keep the vault portable between devices and keep all project state in the repository
  so any AI agent or human can resume work mid-stream.
- No account, no telemetry, no network required.

## Non-goals (MVP)

- Legal advice or any claim of court admissibility.
- OCR of letters (phase 2).
- Concurrent multi-device sync or automatic merge of divergent vault copies.
- Cloud storage, accounts, sharing servers.
- External timestamp anchoring (third-party timestamps, blockchain, printed checkpoints).
- Database encryption at rest (rely on OS disk encryption; document the limit).
- iOS/macOS (requires Mac/Xcode).

## Anti-goals

- Silent data loss or silent verification failure.
- Presenting a timestamp as more trustworthy than "this device recorded it at this time".
- Hindering verification by re-encoding photos in the export.
- Locking the project to one AI provider, agent harness or editor.

## Constraints and guardrails

- Offline by default; no outbound network in the app; no telemetry.
- User owns the data; a vault is a single portable file plus what the user exports.
- Evidence exports must be reproducible (same vault state + export date => identical
  bytes) and verifiable with a standalone CLI.
- Shared core is pure Rust with no Tauri dependency, usable from CLI and tests.
- Never edit global agent config (`~/.config/opencode`, `~/.claude`, etc.).
- Ask before `git push`, remote creation, releases and destructive commands.
- GitHub access uses the `gh` CLI (already authenticated); the GitHub MCP server is not
  used because its OAuth does not authorize on this machine.

## Threat model: what "tamper-evident" means (level 2)

Protects against:

1. **Edits, deletions or reordering of entries** in a vault, detected by the hash chain
   and reported by in-app verification and `verify-vault`.
2. **Photo substitution** — media bytes are content-addressed by SHA-256 in each entry
   payload; verification re-hashes stored media.
3. **Post-export alteration** — an evidence pack carries a manifest with every entry
   payload and the chain, plus the original media bytes; the PDF carries the manifest's
   SHA-256 and verification instructions. A recipient can run the verifier (or recompute
   hashes with standard tools).

Does not protect against:

- Someone with write access rewriting the entire chain from genesis (no external
  anchor in MVP). The export states this limit.
- False timestamps: `recorded_at` is the device clock and `occurred_at` may be
  user-supplied or an EXIF hint. Both are displayed as claims, not facts.
- A recipient who trusts a PDF without verifying the pack.

The chain and manifest format are versioned so external anchoring can be added later
without migrating existing vaults.

## Product shape

- A **vault** is one SQLite file. It holds rooms, entries, media blobs, reminders and a
  rebuildable FTS5 search index. Photos are stored byte-for-byte as original blobs.
- **Single writer at a time.** Capture on the phone, transfer the vault file (USB, cloud
  drive, local share), open on desktop. No concurrent editing; no merge. If two copies
  diverge, the app does not reconcile them and keeps no divergence-detection state in
  MVP; the UI shows vault id, entry count and chain head so the user can tell copies
  apart.
- **Storage handling.** SQLite runs in rollback-journal mode (`journal_mode = DELETE`,
  `synchronous = FULL`) so the vault is a single file once closed, with no persistent
  `-wal`/`-shm` sidecars to forget when copying. Desktop opens a vault at a
  user-chosen path. Android keeps the live vault in app-private storage and transfers it
  through explicit import/export copies using the system file picker/share sheet (never
  opening a live SQLite file from shared storage).
- Entries are immutable once appended. Corrections and updates are new entries that
  reference the earlier one. Rooms and reminders are mutable convenience metadata and are
  not evidence.
- **Media types (MVP):** photos only — JPEG, PNG or WebP, identified by magic bytes from
  the file content (not filename). Bytes are stored untouched; HEIC and PDF/document
  attachments are post-MVP.
- **Verification failure policy:** when verification fails the app shows a prominent
  banner with the first failing `seq` and reason, allows read-only viewing and search,
  and blocks appending entries and evidence-pack export. It never silently repairs the
  chain.

### Entry kinds

`condition`, `repair_request`, `communication`, `note`.

### Timestamps

All timestamps are integer Unix milliseconds UTC.

- `recorded_at`: when the entry was appended, from the device clock.
- `occurred_at`: optional, when the event happened (entered by the user, or prefilled
  from EXIF `DateTimeOriginal` as a hint the user can edit).

EXIF is read for capture time only; GPS and other tags are ignored. Original photo bytes
are never rewritten.

## Data model (SQLite)

- `meta(key TEXT PRIMARY KEY, value TEXT NOT NULL)` — `schema_version`, `vault_id`,
  `created_at`, `chain_head` (lowercase hex of the latest `entry_hash`, or 64 zeros for
  an empty vault). `chain_head` is updated in the same append transaction and lets
  verification notice tail truncation unless the attacker also edits `meta`.
- `rooms(id TEXT PRIMARY KEY, name TEXT NOT NULL, sort_order INTEGER NOT NULL)`.
- `entries`:
  - `seq INTEGER PRIMARY KEY AUTOINCREMENT` — contiguous chain position, starting at 1.
  - `id TEXT NOT NULL UNIQUE` (UUID v4).
  - `kind TEXT NOT NULL`, `room_id TEXT NULL REFERENCES rooms(id)`.
  - `title TEXT NOT NULL`, `body TEXT NOT NULL`.
  - `occurred_at INTEGER NULL`, `recorded_at INTEGER NOT NULL`.
  - `payload_json TEXT NOT NULL` — canonical JSON bytes that were hashed; the
    **authoritative** record. The scalar columns above are a query/cache projection.
  - `prev_hash BLOB NOT NULL` (32 bytes), `entry_hash BLOB NOT NULL UNIQUE` (32 bytes).
  - `supersedes_id TEXT NULL` — optional id of the entry this corrects.

  Verification rejects any entry whose scalar columns disagree with the values in its
  payload (`id`, `kind`, `title`, `body`, `occurred_at`, `recorded_at`,
  `supersedes_id`), and all read/display/export paths derive entry content from
  `payload_json` (columns are only used for filtering/joins after verification
  succeeds). `room_id` is mutable grouping metadata, not hashed; the payload keeps the
  room name snapshot.
- `entry_media(entry_id TEXT NOT NULL REFERENCES entries(id), sha256 BLOB NOT NULL,
  mime TEXT NOT NULL, byte_len INTEGER NOT NULL, filename TEXT NULL,
  exif_captured_at INTEGER NULL, PRIMARY KEY(entry_id, sha256))`.
- `media_blobs(sha256 BLOB PRIMARY KEY, bytes BLOB NOT NULL)` — original bytes, shared
  between entries if identical.
- `reminders(id TEXT PRIMARY KEY, title TEXT NOT NULL, due_at INTEGER NOT NULL,
  completed_at INTEGER NULL, entry_id TEXT NULL)` — mutable, not hashed.
- `entries_fts` — FTS5 virtual table over title, body, room name; rebuildable, never
  authoritative.

Entry payload (canonical JSON object, the bytes hashed):

```json
{
  "body": "…",
  "entry_id": "uuid-v4",
  "kind": "repair_request",
  "media": [{"byte_len": 12345, "mime": "image/jpeg", "sha256": "hex…"}],
  "occurred_at": 1798038000000,
  "recorded_at": 1798038043000,
  "room": "Kitchen",
  "schema": "tenant-evidence/entry/v1",
  "supersedes_id": null,
  "title": "…"
}
```

`room` is the room's name at recording time (the mutable room row may be renamed later;
the payload keeps what was recorded). Rooms referenced by id in the DB for grouping.

### Canonical serialization and hash chain

- Canonical JSON: UTF-8, object keys sorted lexicographically by Unicode code point, no
  insignificant whitespace, no floats (integers only; all timestamps and lengths fit
  JSON's exact integer range), minimal RFC 8259 string escaping, non-ASCII left as UTF-8.
- Hash: `entry_hash = SHA-256(b"tenant-evidence/entry/v1\n" || prev_hash || payload_bytes)`.
- Genesis: `prev_hash` is 32 zero bytes.
- `seq` is contiguous from 1; each entry's `prev_hash` equals the previous entry's
  `entry_hash`.
- Appends happen in one transaction that assigns `seq`, computes the hash and inserts the
  entry; appends are serialized so chain order equals commit order.
- Verification (`verify_vault`) checks: schema version; contiguous `seq`; `prev_hash`
  linkage; recomputed hash equals stored hash; canonical `payload_json` re-serializes
  identically; scalar columns match payload values; last hash equals `meta.chain_head`;
  every referenced media hash exists in `media_blobs` and matches its bytes. It returns
  the first failing `seq` and a reason, plus counts checked. `room_id` is not compared
  because rooms can be renamed; payload room name is authoritative.

## Evidence pack

Export always covers the full vault chain (no filtered/subset export in MVP; the UI
labels it "Export full evidence pack"). Export is refused if `verify_vault` fails.

Export writes a directory `evidence-pack-<export-date>/` containing:

- `evidence-pack.pdf` — human-readable pack: cover with vault id and export date,
  disclaimer, timeline of entries with text, photos and per-entry hash, chain head, the
  manifest SHA-256, and verification instructions.
- `manifest.json` — machine-verifiable record:
  - `format`: `"tenant-evidence-pack/v1"`
  - `export_date`: `YYYY-MM-DD`
  - `vault_id`, `chain_head`, `entry_count`
  - `entries`: ordered by `seq`, each with `seq`, `id`, `entry_hash`, `prev_hash`,
    canonical `payload` object, and `media` entries (`sha256`, `file`, `mime`,
    `byte_len`).
- `media/<sha256>` — original media bytes, untouched.

The manifest is generated first with canonical JSON; the PDF embeds the manifest's
SHA-256 and each entry hash. `verify-pack <pack-dir>` recomputes every entry hash from
the payloads, verifies chain linkage and head, verifies every media file's hash and
length, and confirms the PDF exists. It does not need the vault.

Reproducibility: given the same vault state and `export_date`, the manifest bytes are
identical across platforms (canonical JSON), and the PDF bytes are identical across
repeated runs of the same build and platform — fixed PDF metadata (`CreationDate` derived
from `export_date` at 00:00:00Z, fixed producer, no random IDs, UTC-only rendering),
deterministic ordering and encoding. Cross-platform byte-identical PDFs are not promised
in MVP. Covered by a test.

## Architecture

Rust workspace:

```
crates/core        domain model, canonical JSON, hash chain, verify, SQLite store,
                   media, search, reminders. No Tauri dependency.
crates/evidence    manifest generation, PDF rendering, pack directory writer,
                   pack verification.
crates/cli         `tenant-evidence` binary: verify-vault, verify-pack (headless,
                   used in tests and by recipients).
apps/app           Tauri 2 app crate (desktop + Android): src-tauri/ Rust commands,
                   src/ Svelte 5 + Vite + TypeScript UI.
```

- `crates/core` modules: `model`, `canonical`, `chain`, `store`, `verify`, `search`,
  `reminder`.
- Tauri commands in `apps/app/src-tauri` are thin wrappers over `core` and `evidence`.
- UI (Svelte 5, TypeScript): vault open/create; timeline with room/kind/text filters;
  add entry with photo picker/camera; entry detail; rooms; reminders; verification status
  banner; evidence pack export. No SvelteKit, no SSR.
- CLI uses `clap`; errors via `thiserror`/`anyhow` as appropriate.
- Rust tooling: `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` (or nextest);
  `justfile` wraps `just check` (fmt check, clippy, tests, config/doc sanity).
- Platform targets: Linux and Android first, Windows builds in CI/release.

## AI-agnostic continuity

All state needed to resume lives in the repository; no build, test or workflow step
depends on a specific agent harness or MCP server.

- `AGENTS.md` is the canonical entrypoint. `CLAUDE.md` and `GEMINI.md` are short pointers
  to it for other tools. Skills stay plain Markdown in `.opencode/skills/` and can be
  read by any agent.
- `docs/status.md` is the live ledger, updated before and after every task: current
  milestone, current task, last commit, last verification result, blockers, next action.
- Plans live in `docs/plans/` (one file per milestone) as small self-contained task cards
  with goal, files, interfaces, TDD steps, verification command, acceptance and commit
  message. `docs/plan.md` indexes them. Tasks are sized for one session and end in a
  passing `just check` + commit.
- `docs/adr/` records decisions.
- Resume protocol: read `AGENTS.md`, then `docs/status.md`, then the current task card;
  run `just check` before and after; if a task is marked in progress, inspect
  `git status`/`git diff` and either finish or discard the small uncommitted remainder.
- CI runs the same `just check` regardless of which model wrote the code.

## Dependencies (candidate set, confirmed in plans)

Rust: `rusqlite` (bundled SQLite + FTS5), `serde`/`serde_json`, `sha2`, `uuid`,
`thiserror`, `clap`, `printpdf` (or equivalent pure-Rust PDF), `exif` (or equivalent),
`image` (for PDF thumbnails only), `zip` only if packing is added later.
Frontend/runtime: Tauri 2, Svelte 5, Vite, TypeScript, Tauri plugins for dialog/
notification as needed. Each addition is recorded; prefer small maintained crates.

## Risks

- Tauri Android build toolchain (NDK, SDK) may need setup; validate early in M4, keep
  core/CLI fully usable without Android.
- PDF reproducibility with image embedding needs careful control (no timestamps/random
  IDs); covered by a test in M3.
- SQLite file size with original photos; acceptable for MVP, measure with a realistic
  vault before M4.
- Name availability unknown; checked before M5 and before publishing.

## Milestones

See `docs/milestones.md` for acceptance criteria.

- **M0** Bootstrap: workspace, `justfile`, CI, docs/continuity files, config cleanup
  (GitHub MCP removed, `gh` CLI documented).
- **M1** Core: model, canonical JSON, chain, SQLite store, media, verification, CLI.
- **M2** Desktop app (Linux): Tauri 2 + Svelte UI for rooms, entries, photos, timeline,
  search, reminders, verification banner.
- **M3** Evidence pack: manifest, deterministic PDF, pack writer, `verify-pack`,
  reproducibility tests.
- **M4** Android: Android build with capture (camera/photo) and vault transfer flow,
  notifications for reminders.
- **M5** Release: final name check, packaging (GitHub Releases, AUR/Flatpak, Android
  APK/Play), release docs.

## Approaches considered

1. **Hash chain + manifest export, single-file vault, Rust core/Tauri/Svelte** — chosen:
   simple, offline, verifiable, shared core across CLI/desktop/Android.
2. **Signed entries / per-device keys + CRDT merge for concurrent multi-device sync** —
   stronger multi-device story, but key management, merge semantics and async sync
   multiply MVP scope; unnecessary for single-writer use.
3. **External anchoring (OpenTimestamps/printed checkpoints) from day one** — stronger
   against full-rewrite; adds network/ops and conflicts with offline-by-default. Deferred
   behind versioned format.
4. **Flutter or Kotlin/Compose frontend** — good mobile story, but no shared Rust core
   without FFI duplication; Tauri reuses the core crate.
