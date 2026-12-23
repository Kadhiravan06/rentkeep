# ADR 0003 — Rust core, Tauri 2, Svelte 5 + Vite + TypeScript

Date: 2026-12-23
Status: accepted

## Context

Targets are Linux/Windows desktop and Android, sharing one Rust core (storage, chain,
export). Tauri 2 supports desktop and Android and keeps a small footprint.

## Decision

- Rust workspace: `crates/core` (no Tauri), `crates/evidence`, `crates/cli`.
- One Tauri 2 app crate for desktop and Android.
- Svelte 5 + Vite + TypeScript, no SvelteKit (local app, no SSR/routing).
- SQLite via `rusqlite` bundled with FTS5; pure-Rust PDF generation.

## Consequences

- One core tested headlessly and reused by CLI and UI.
- Android toolchain setup is a milestone risk, isolated in M4.
- Flutter/Kotlin alternatives rejected because they would duplicate core logic via FFI.
