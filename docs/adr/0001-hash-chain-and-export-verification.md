# ADR 0001 — Hash chain and level-2 tamper-evidence

Date: 2026-12-23
Status: accepted

## Context

The app must be tamper-evident without requiring an account, network or cloud. A local
hash chain detects later edits but cannot stop someone with write access rewriting the
whole chain; external anchoring would require network or ops.

## Decision

Use a SHA-256 hash chain over canonical JSON entry payloads with a domain separation
prefix (`tenant-evidence/entry/v1\n`), media content-addressed by SHA-256, and an evidence
pack manifest that includes payloads, hashes and original media so a recipient can
re-verify without the vault. No external anchoring in MVP; manifest format is versioned.

## Consequences

- Level 2: detects vault edits, deletion/reordering, media substitution, and post-export
  alteration. A full rewrite with vault write access is not detectable; exports state
  this.
- Verification is self-contained and offline.
- External anchoring can be added as a separate check over checkpoint hashes later.
