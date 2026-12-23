# tenant-evidence — product requirements

Date: 2026-12-23
Status: approved (companion to `docs/design.md`)

## Problem

Renters lack a coherent record of a flat's condition at move-in, repair requests they
made, and landlord communications. Evidence is scattered across camera rolls, chat
threads and paper, so deposit disputes become one person's word against another's.

## Users

- **Primary:** a renter preparing for or living through a tenancy and a possible deposit
  dispute. Not necessarily technical; owns an Android phone and a Linux/Windows desktop.
- **Secondary (recipient):** a landlord, agent, mediator or adviser who receives an
  exported evidence pack and may run the verifier or inspect the PDF.

## Jobs to be done

1. When I move in or out, capture each room's condition with dated photos and notes.
2. When something breaks, log a repair request with evidence and keep a chronology.
3. When I write to or hear from my landlord, record the communication in the same
   timeline.
4. When a deposit deadline or inspection approaches, be reminded in time.
5. When a dispute starts, export a dated, reproducible evidence pack that a third party
   can check was not altered after export.
6. When moving between phone and computer, carry my vault with me without an account or
   cloud service.

## Functional requirements (MVP)

- **FR1 Vault:** create/open a single-file local vault; show vault path and verification
  status; refuse to silently "repair" a failed chain.
- **FR2 Rooms:** add, rename, reorder, remove rooms that have no entries.
- **FR3 Entries:** append an entry of kind `condition`, `repair_request`,
  `communication` or `note` with title, body, optional room, optional `occurred_at`,
  automatic `recorded_at`, optional correction reference (`supersedes_id`). Entries are
  immutable after append.
- **FR4 Media:** attach JPEG, PNG or WebP photos (type sniffed from bytes); original bytes
  are stored untouched and content-addressed by SHA-256; EXIF capture time is offered as
  an editable `occurred_at` hint; GPS and other tags are ignored.
- **FR5 Timeline:** list entries chronologically with room/kind/text filters; entry
  detail shows hashes, timestamps and media.
- **FR6 Search:** full-text search over titles, bodies and room names (FTS5), rebuildable
  from entries.
- **FR7 Reminders:** create/complete reminders with a due time and optional link to an
  entry; local notifications on desktop and Android.
- **FR8 Verification:** in-app status banner and `verify-vault <path>` CLI command report
  chain and media integrity, with the first failing sequence number and reason. On
  failure the app allows read-only viewing/search and blocks append and export.
- **FR9 Evidence pack:** export the full-vault pack directory for an `export_date`
  containing `evidence-pack.pdf`, `manifest.json` and original media; manifest bytes are
  identical across platforms/runs and PDF bytes identical across repeated runs of the
  same build/platform. Export is refused if verification fails.
- **FR10 Pack verification:** `verify-pack <pack-dir>` checks manifest schema, canonical
  payloads, chain linkage/head, media hashes/lengths and PDF presence without the vault.
- **FR11 Portability:** vault file can be copied between devices by the user (OS
  share/USB/drive); one writer at a time; no merge.

## Non-functional requirements

- Offline by default: no outbound network calls in the app; no telemetry, accounts or
  crash reporting.
- Privacy: user data stays in the vault and exports; EXIF GPS ignored; no analytics.
- Tamper-evidence: level 2 per design — detects vault edits and export alteration, does
  not prevent full-chain rewrite by someone with vault write access, and says so.
- Reproducibility: evidence pack bytes deterministic for same vault state + export date
  (manifest cross-platform; PDF per build/platform).
- Platforms: Linux desktop and Android MVP; Windows built in CI/release.
- Accessibility and clarity: readable timeline, plain language, visible disclaimer.
- Localisation: English only in MVP; strings kept extractable for later.

## Wording guardrails

- Always "tamper-evident evidence record"; never "court-admissible" or legal-advice
  framing.
- Exports state: no legal advice; verification shows integrity since recording, not that
  timestamps or content are true; a full rewrite of a vault with write access is not
  detectable without an external checkpoint.

## Out of scope (MVP)

OCR, multi-device merge/sync, cloud backup, external anchoring, vault encryption at rest,
iOS/macOS, landlord portal, sharing server.

## Success criteria for MVP

- A user can record condition, repair and communication entries with photos offline on
  desktop and Android, transfer the vault file, search and see reminders.
- Altering, deleting or reordering an entry or swapping media is detected by in-app
  verification and `verify-vault`.
- Two exports from the same vault and date are byte-identical; `verify-pack` passes on
  an untouched pack and fails on a modified entry, manifest or media file.
- No network requests during normal app use.
