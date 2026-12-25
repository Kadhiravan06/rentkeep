# tenant-evidence (working title)

A local-first privacy app for renters on desktop and Android. Log apartment condition,
repair requests and landlord communications in a tamper-evident, hash-chained timeline,
and export a reproducible evidence pack for disputes. Offline by default, no accounts,
no telemetry.

> "Tamper-evident evidence record" — never "court-admissible". No legal advice.

Status: M0–M3 complete (core library, CLI verification, Linux desktop app with vault,
rooms, timeline, entries/photos, search, reminders and read-only verification gate, plus
full-vault evidence-pack export with canonical manifest, deterministic PDF and standalone
`verify-pack` verification). M4 is next; see `docs/status.md`.

## For agents and contributors

Read `AGENTS.md` first, then `docs/status.md`, then the current task card in
`docs/plans/` (indexed by `docs/plan.md`). All state needed to resume is in the repo.

## Quickstart

Prerequisites: Rust stable (with rustfmt/clippy), Node.js 20+ and npm; on Linux also
the Tauri 2 system libraries (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libsoup-3.0-dev`,
`libayatana-appindicator3-dev`, `librsvg2-dev`). Optional: `just` and `gh`.

```bash
# Install frontend dependencies (network needed only for this step)
npm ci --prefix apps/app

# Run the desktop app in development mode
npm --prefix apps/app run tauri dev

# Build offline (Vite bundle embedded into the Rust binary)
npm --prefix apps/app run build
cargo build -p tenant-evidence-app

# Automated checks
just check

# Same gates without just installed
cargo fmt --all -- --check
./scripts/check-offline.sh
npm --prefix apps/app run check
npm --prefix apps/app run test
npm --prefix apps/app run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/check-docs.sh
```

Manual walkthroughs: `docs/manual-test-m2.md` (desktop vault/timeline/tamper) and
`docs/manual-test-m3.md` (evidence-pack export, PDF, `verify-pack`, reproducibility and
read-only export gate). The export button and date input are disabled whenever
verification fails.

Verify a pack offline:

```bash
cargo build -p tenant-evidence-cli
./target/debug/tenant-evidence verify-pack path/to/evidence-pack-YYYY-MM-DD
```
