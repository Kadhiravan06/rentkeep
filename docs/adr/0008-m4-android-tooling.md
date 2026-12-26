# ADR 0008 — M4 Android tooling, local plugin and offline release posture

Date: 2026-12-25
Status: accepted (within the approved stack of ADR 0003)

## Context

M4 ships the Android build of the Tauri 2 app. The app must stay offline by default:
the release manifest must not request `INTERNET`, `CAMERA`, storage or location
permissions. Camera capture goes through `ACTION_IMAGE_CAPTURE` and photo/vault
selection through the system document picker, so no dangerous permission is needed.
Vault files stay in app-private internal storage and are only exchanged through explicit
copies presented via the system share sheet or picker. Evidence packs are shared as a
ZIP of the existing pack directory.

Android integration needs camera blanket/picker intents, content-URI copying into the
app cache, a FileProvider share URI, and app-private path helpers. Adding a third-party
Tauri plugin or Rust `zip` crate would pull new Cargo/npm dependencies for a small,
local job. The generated Android project already provides the `tauri-android` plugin
annotation API and AndroidX `FileProvider` (through `androidx.core`).

## Decision

- **Android project committed under `apps/app/src-tauri/gen/android`.** The generated
  project is checked in (root `.gitignore` only ignores `gen/schemas/`; the generated
  project's own `.gitignore` excludes build outputs, local SDK paths and generated JNI
  libs/assets). `apps/app/src-tauri/gen/android/app/src/main/AndroidManifest.xml`
  requests no permissions. A debug-only overlay
  (`app/src/debug/AndroidManifest.xml`) adds `INTERNET` for the local Vite dev server;
  release keeps `usesCleartextTraffic=false` via the generated build type placeholder.
  The merged notification plugin manifest is the only source of additional permissions
  (`POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`, `WAKE_LOCK`) plus its receivers.
  `res/xml/file_paths.xml` exposes only a single `<cache-path name="cache" path="." />`,
  never the app files/data directory.
- **Local Kotlin plugin, no new dependencies.** `TenantMobilePlugin.kt` lives in
  `app/src/main/java/dev/tenantevidence/app/` alongside `MainActivity.kt` and uses the
  `@TauriPlugin`/`@Command`/`@ActivityCallback` annotations already provided by
  `tauri-android`. It implements camera capture, gallery picking, vault file picking
  and sharing. Every picked/captured file is copied into `cacheDir/incoming/<ts>/`
  with caps of 20 photos, 25 MiB per photo and 2 GiB for a vault copy; names are
  sanitized basenames. `shareFile` accepts only a regular file whose canonical path is
  inside `cacheDir` and grants read permission through the share intent only. On the
  Rust side, `apps/app/src-tauri/src/mobile.rs` registers the plugin with
  `api.register_android_plugin("dev.tenantevidence.app", "TenantMobilePlugin")`,
  validates cache files again, and exposes Android-only Tauri commands; desktop builds
  fail closed with "available on Android only".
- **Dependency-free stored ZIP writer.** `apps/app/src-tauri/src/archive.rs` writes
  deterministic stored (uncompressed) ZIP archives with CRC-32, UTF-8 names, fixed DOS
  timestamps, sorted relative paths and atomic temp+rename replacement. This avoids a
  new `zip` crate and keeps evidence-pack ZIP bytes reproducible; unzipping then
  `verify-pack` on desktop validates the pack.
- **Stored ZIP format trade-off.** Evidence media is already compressed (JPEG/PNG/WebP),
  PDF packs are small, and ZIP is only a transport container around the verifiable pack
  directory. Stored entries keep the writer small and auditable; compression is not
  required for correctness. ZIP64 and encryption are intentionally unsupported; the
  writer rejects sizes/offsets above `u32` and more than `u16` entries with a clear
  error.
- **Toolchain versions.**
  - JDK: Temurin 21.0.13.1 (`$HOME/Android/jdk-21`) for Gradle/AGP.
  - Rust: rustup stable 1.101.0 with Android targets
    `aarch64-linux-android`, `armv7-linux-androideabi`, `i686-linux-android`,
    `x86_64-linux-android` (system `cargo` remains usable for desktop gates).
  - Tauri CLI `@tauri-apps/cli` 2.13.1, `tauri` 2.13.1.
  - Android SDK at `$HOME/Android/Sdk`: cmdline-tools 24.0, platform
    `android-37.0`, build-tools `37.0.0`, NDK `29.0.14206865`, emulator
    `16970787`, system image `system-images;android-36;default;x86_64`.
  - Generated Gradle project: Gradle wrapper 9.9.2, Android Gradle Plugin 9.5.2,
    Kotlin Gradle plugin 2.2.10, compileSdk/targetSdk 37, minSdk 24, application id
    `dev.tenantevidence.app`.
- **Offline audit.** `scripts/check-offline.sh` scans `apps/app/src` and
  `apps/app/src-tauri/src` for network APIs/URLs, fails if the release Android manifest
  requests `INTERNET`, and scans Android app Kotlin sources under
  `app/src/main/java` for network APIs/URLs. `just check` recipes are unchanged.

## Consequences

- Builds require a local Android SDK/NDK/JDK toolchain and network access only for
  Gradle/Maven dependency resolution; runtime app logic stays offline with no telemetry.
- The Kotlin plugin runs in the app process and writes only under `cacheDir`; Rust
  re-validates every cache path and the native plugin is the only Android-specific
  layer. Shared Rust crates (`crates/core`, `crates/evidence`) stay Tauri-free and
  Android-agnostic.
- Committing the generated Android project makes manifest, FileProvider and plugin
  changes reviewable; upstream template regeneration should be a deliberate manual
  diff, not an automatic overwrite.
- Any additional Cargo/npm dependency or compressed ZIP support needs a new ADR.
