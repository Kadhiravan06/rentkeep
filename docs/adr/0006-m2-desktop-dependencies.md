# ADR 0006 — M2 desktop app dependencies

Date: 2026-12-24
Status: accepted (within the approved stack of ADR 0003)

## Context

M2 builds the offline Linux desktop app on the shared core: Tauri 2 shell with
Svelte 5/Vite/TypeScript UI, local file pickers, local notifications, EXIF capture-time
hint extraction, and frontend/Rust tests. Dependencies stay minimal and local-only.

## Decision

Core (`crates/core`):

- `kamadak-exif = "0.6"` — pure-Rust EXIF reader for the `DateTimeOriginal` capture-time
  hint only; bytes are untouched and GPS/other tags are ignored.

App crate (`apps/app/src-tauri`):

- `tauri = "2"`, `tauri-build = "2"` — desktop shell (M2) and shared Android base (M4).
- `tauri-plugin-dialog = "2"` — native open/save pickers for vault and photo paths.
- `tauri-plugin-notification = "2"` — local reminders notifications while the app runs.
- `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"` — IPC DTOs and
  test JSON assertions.
- `base64 = "0.22"` — local `data:` URLs for photo previews/fetches (no filesystem asset
  serving).
- `thiserror = "2"` — app error type (already used by core).
- Dev: `tempfile = "3"`, `rusqlite = { version = "0.32", features = ["bundled"] }` —
  session tests and raw external tamper tests.
- Workspace/local path dependency `tenant-evidence-core`; no Tauri dependency in core.

Frontend (`apps/app`):

- Runtime: `@tauri-apps/api` ^2.13.0, `@tauri-apps/plugin-dialog` ^2.9.0,
  `@tauri-apps/plugin-notification` ^2.8.1, `svelte` ^5.63.0.
- Dev: `@sveltejs/vite-plugin-svelte` ^7.4.0, `@tauri-apps/cli` ^2.13.1,
  `typescript` ~5.9.3, `vite` ^8.4.6, `vitest` ^5.1.2, `jsdom` ^31.3.0,
  `svelte-check` ^4.8.2, `@testing-library/svelte` ^5.4.2.

No network, analytics, telemetry or remote asset dependencies are added. Runtime
network calls are forbidden and audited by `scripts/check-offline.sh`.

## Consequences

- App stays offline; install/build fetches packages, runtime does not.
- Core remains pure Rust; EXIF hint logic is reusable by the CLI/tests and future
  Android import flow.
- Any additional dependency needs a new decision/ADR before use.
