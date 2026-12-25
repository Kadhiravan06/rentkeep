# ADR 0007 — M3 evidence pack dependencies and PDF writer

Date: 2026-12-25
Status: accepted (within the approved stack of ADR 0003)

## Context

M3 adds evidence-pack manifest generation, a deterministic PDF, a pack directory
writer/verifier and the `verify-pack` CLI command. ADR 0003 approved a pure-Rust PDF
path, `image` for PDF thumbnails, `serde`/`serde_json` and `sha2`. PDF bytes must be
byte-identical across repeated runs of the same build/platform (`/CreationDate`,
`/ModDate`, producer, document ID and ordering must be fixed; no wall clock, randomness
or map-iteration order), and images in the PDF are derived previews only — original
media files stay byte-identical in `media/<sha256>`.

`printpdf` was considered but rejected for this purpose: its metadata/font handling and
stream output do not give direct control over every byte of the PDF, and its API churns
between releases. A small pure-Rust PDF writer in `crates/evidence/src/pdf.rs` gives
explicit deterministic object ordering, fixed Info dictionary and document ID, standard
Type1 Courier fonts, uncompressed ASCII text streams (so required wording is
inspectable) and deterministic Flate-compressed RGB image previews. The workspace
declares `rust-version = "1.80"`, so `image` is pinned exactly to `0.25.5` (later 0.25.x
releases require Rust 1.85); its MSRV is 1.70.

## Decision

`crates/evidence` adds:

- `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"` — manifest v1
  structs with strict parsing and canonical JSON bytes.
- `sha2 = "0.10"` — manifest/media SHA-256 helpers.
- `thiserror = "2"` — shared `EvidenceError`.
- `tenant-evidence-core = { path = "../core" }` — vault reads, canonical JSON, entry
  hash/domain and hex helpers.
- `image = { version = "=0.25.5", default-features = false, features = ["jpeg", "png", "webp"] }`
  — decode/resize JPEG/PNG/WebP media for PDF previews only; never modifies original
  media bytes.
- `flate2 = "1"` — deterministic zlib compression of RGB preview streams for PDF image
  XObjects.
- Dev: `tempfile = "3"`, `rusqlite = { version = "0.32", features = ["bundled"] }` —
  pack/reproducibility/tamper tests.

`crates/cli` adds `tenant-evidence-evidence = { path = "../evidence" }` for the
`verify-pack` command. `apps/app/src-tauri` adds
`tenant-evidence-evidence = { path = "../../../crates/evidence" }` for the export
command; no new crates are introduced there. The frontend adds no dependencies.

No network, analytics, telemetry or remote asset dependencies are added. Runtime
network calls remain forbidden and audited by `scripts/check-offline.sh`.

## Consequences

- Evidence crate stays pure Rust, offline and reusable by CLI, desktop and Android.
- Manifest bytes are cross-platform identical; PDF determinism holds per build/platform
  because font metrics, PDF objects, Image/Flate encoding, metadata and ordering are
  fixed.
- PDF text uses WinAnsi/Latin-1 with unsupported glyphs rendered as `?` in the PDF only;
  the manifest carries the authoritative full UTF-8 payload. Undecodable media renders a
  placeholder in the PDF while original bytes remain untouched in `media/`.
- Any additional dependency needs a new decision/ADR before use.
