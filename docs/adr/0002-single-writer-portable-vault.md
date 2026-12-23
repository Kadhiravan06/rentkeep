# ADR 0002 — Single-file vault, single writer at a time

Date: 2026-12-23
Status: accepted

## Context

The phone captures and the desktop organises/exports. Offline-only means no sync server.
Concurrent multi-device editing would require merge semantics (signed operation logs or
CRDTs) and key management.

## Decision

A vault is one SQLite file (entries, media blobs, rooms, reminders, FTS5). Users transfer
the file themselves; only one device writes at a time. Concurrent edits are a non-goal; no
automatic merge.

## Consequences

- Simple, portable, backup-friendly, fully offline.
- Phone→desktop workflow requires the user to copy the file (OS share/USB/drive).
- Vault can grow large with photos; measured before M4.
