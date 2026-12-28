# RentKeep

**RentKeep** (working title in code and docs: `tenant-evidence`) is a local-first
privacy app for renters on desktop and Android. Log apartment condition, repair requests
and landlord communications in a tamper-evident, hash-chained timeline, and export a
reproducible evidence pack for disputes. Offline by default, no accounts, no telemetry.

Repository: https://github.com/Kadhiravan06/rentkeep

> "Tamper-evident evidence record" — never "court-admissible". No legal advice.

Status: M0–M4 complete (core library, CLI verification, Linux desktop app with vault,
rooms, timeline, entries/photos, search, reminders and read-only verification gate,
full-vault evidence-pack export with canonical manifest/deterministic PDF/standalone
`verify-pack`, and the Tauri 2 Android app with an app-private live vault, camera/gallery
capture, scheduled local reminders, explicit vault-copy import/export and evidence-pack
ZIP sharing). M5 release packaging is next; see `docs/status.md`.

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

Manual walkthroughs: `docs/manual-test-m2.md` (desktop vault/timeline/tamper),
`docs/manual-test-m3.md` (evidence-pack export, PDF, `verify-pack`, reproducibility and
read-only export gate) and `docs/manual-test-m4.md` (Android build, permissions/offline
audit, camera/gallery capture, reminders, vault transfer, pack ZIP share and tamper
checks). The export button and date input are disabled whenever verification fails.

## Release builds

Build Linux desktop and CLI release binaries locally:

```bash
# Desktop release binary (runs `npm run build` first via Tauri)
npm --prefix apps/app run tauri -- build

# CLI release binary (verify-vault / verify-pack)
cargo build --release -p tenant-evidence-cli
```

Outputs:

- `target/release/tenant-evidence-app` — Linux desktop app (frontend bundle embedded;
  offline by default, no network/telemetry)
- `target/release/tenant-evidence` — standalone offline verifier CLI
- `target/release/tenant-evidence-0.1.0-android-universal-unsigned.apk` — Android
  universal release APK (built with `tauri android build --apk --ci`; unsigned, sign
  with your own release keystore before distributing)
- `target/release/SHA256SUMS` — checksums for the local release artifacts

The desktop bundle is not yet packaged as AppImage/deb; that and CI publishing are M5
work. `tenant-evidence` remains the current crate/binary/package identifier until an
M5 rename.

## Android

The Android project lives under `apps/app/src-tauri/gen/android` (package
`dev.tenantevidence.app`). It needs JDK 21, Android SDK platform 37 / build-tools 37.0.0 /
NDK 29.0.14206865 and rustup Android targets; see `docs/manual-test-m4.md` and ADR 0008
for exact toolchain versions and environment variables.

```bash
# Debug APK (debug manifest overlay adds INTERNET only for the Vite dev server)
npm --prefix apps/app run tauri -- android build --debug --apk

# Release APK (universal); release manifest requests no INTERNET/CAMERA/storage permission
npm --prefix apps/app run tauri -- android build --apk --ci

# The release APK is unsigned unless a signing config is present; for an emulator smoke
# test sign it with the debug keystore (never for distribution) and install it:
apksigner sign --ks ~/.android/debug.keystore --ks-pass pass:android \
  --key-pass pass:android --ks-key-alias androiddebugkey \
  --out /tmp/app-release-signed.apk \
  apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk
adb install -r /tmp/app-release-signed.apk
adb shell am start -n dev.tenantevidence.app/.MainActivity
```

On Android the live vault is fixed at app-private storage
(`app_data_dir()/vault.sqlite3`, i.e. `/data/user/0/dev.tenantevidence.app/vault.sqlite3`);
moving data between phone and desktop uses explicit **Export vault copy** → share sheet
and **Import vault copy** (with replacement confirmation) — never a merge. Evidence packs
are exported as `evidence-pack-<date>.zip` in the app cache and shared through the Android
share sheet; unzip on desktop and run `verify-pack` on the `evidence-pack-<date>`
directory. The share sheet opens or the file can be pulled from `cache/share` on an
emulator for testing.

## Verify a pack offline

Build the CLI (debug or release) and verify an exported pack directory:

```bash
cargo build -p tenant-evidence-cli
./target/debug/tenant-evidence verify-pack path/to/evidence-pack-YYYY-MM-DD

# Or with the release build:
./target/release/tenant-evidence verify-pack path/to/evidence-pack-YYYY-MM-DD
./target/release/tenant-evidence verify-vault path/to/vault.sqlite3
```

The verifier checks `manifest.json`, recomputes every entry hash and the chain head,
checks media bytes/lengths, and confirms the PDF exists. It prints `OK: ...` (exit 0),
`FAIL at <location>: <reason>` (exit 1), or `error: ...` (exit 2). No network is used.
