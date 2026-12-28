# Manual test — M4 Android

Date: 2026-12-26
Scope: Tauri 2 Android build, app-private live vault, camera/gallery capture, rooms,
entries, scheduled reminders, vault copy transfer, evidence-pack ZIP share export, offline
manifest posture. Companion to `docs/manual-test-m2.md` (desktop flows) and
`docs/manual-test-m3.md` (evidence pack/PDF/CLI verification).

Wording guardrail: this app produces a **tamper-evident evidence record**, never a
"court-admissible" one, and gives no legal advice.

## 1. Prerequisites and toolchain

The Android project is committed under `apps/app/src-tauri/gen/android` (see
`docs/adr/0008-m4-android-tooling.md`). Local build inputs used for M4:

- JDK 21 (Temurin 21.0.13.1) for Gradle/AGP; `JAVA_HOME` must point at it (the system
  default JDK may be newer and unsupported by AGP).
- Rust stable 1.101.0 via rustup with Android targets
  `aarch64-linux-android`, `armv7-linux-androideabi`, `i686-linux-android`,
  `x86_64-linux-android`.
- Android SDK at `$HOME/Android/Sdk`: cmdline-tools 24.0, platform `android-37.0`,
  build-tools `37.0.0`, NDK `29.0.14206865`, emulator and a system image
  (`system-images;android-36;default;x86_64` used below).
- Generated Gradle project: Gradle 9.9.2, AGP 9.5.2, Kotlin 2.2.10, compileSdk/targetSdk
  37, minSdk 24, application id `dev.tenantevidence.app`.
- Node.js 20+ with `npm ci --prefix apps/app` already run.

Export the local toolchain variables, for example:

```bash
export CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup"
export JAVA_HOME="$HOME/Android/jdk-21"
export ANDROID_HOME="$HOME/Android/Sdk" ANDROID_SDK_ROOT="$HOME/Android/Sdk"
export NDK_HOME="$HOME/Android/Sdk/ndk/29.0.14206865"
export PATH="$HOME/.cargo/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"
```

Gradle/Maven downloads need network access on the first build. The app itself is
offline: the release manifest requests no `INTERNET`, `CAMERA`, storage or location
permission, and `scripts/check-offline.sh` audits source, the release manifest and app
Kotlin files.

## 2. Build the APKs

From the repository root:

```bash
# Debug APK (also used with `tauri android dev`; debug manifest overlay adds INTERNET
# only for the local Vite dev server)
npm --prefix apps/app run tauri -- android build --debug --apk

# Release APK (universal, all ABIs)
npm --prefix apps/app run tauri -- android build --apk --ci
```

Debug output:
`apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk`

Release output (unsigned when no release signing config is present):
`apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk`.
For an emulator smoke test sign it with the host debug keystore (never for
distribution) and install the signed copy:

```bash
apksigner sign --ks ~/.android/debug.keystore --ks-pass pass:android \
  --key-pass pass:android --ks-key-alias androiddebugkey \
  --out /tmp/app-release-signed.apk \
  apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk
adb install -r /tmp/app-release-signed.apk
```

The debug APK can also be used for emulator smoke tests and `run-as` inspection; validate
the release manifest/APK permissions separately as shown in section 4.

Build the desktop CLI used to verify packs and vaults:

```bash
cargo build -p tenant-evidence-cli
```

## 3. Emulator / device setup

Create and boot an emulator (KVM required for x86_64; headless works):

```bash
echo no | avdmanager create avd -n tenant-m4 \
  -k "system-images;android-36;default;x86_64" -d pixel_6 --force
emulator -avd tenant-m4 -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect &
adb wait-for-device
until [[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == "1" ]]; do sleep 2; done
adb shell input keyevent 82   # dismiss lock screen if shown
```

Install and launch (using the signed release APK from section 2, or the debug APK):

```bash
adb install -r /tmp/app-release-signed.apk
adb shell am start -n dev.tenantevidence.app/.MainActivity
```

On a physical device, enable USB debugging and install the APK with `adb install` (or
copy it to the phone).

## 4. Permission and offline audit

Check the release manifest/APK permissions (must not include `INTERNET`, `CAMERA`,
storage or location):

```bash
aapt2 dump permissions \
  apps/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
# or:
adb shell dumpsys package dev.tenantevidence.app | grep -i permission
```

Expected merged permissions are only the notification plugin's:
`android.permission.POST_NOTIFICATIONS`, `android.permission.RECEIVE_BOOT_COMPLETED`,
`android.permission.WAKE_LOCK`; no `INTERNET`. The release main manifest also keeps
`usesCleartextTraffic=false`; only `app/src/debug/AndroidManifest.xml` adds `INTERNET`.

Run the source audit on the host:

```bash
./scripts/check-offline.sh   # expects: offline ok
```

In the emulator, enable airplane mode (or simply observe that no network permission is
requested) and continue the walkthrough; all app flows must work offline.

## 5. Mobile walkthrough

1. **First launch / gate.** The app opens the mobile vault gate with **Create live vault**
   (when no live vault exists), **Import vault file**, and the one-writer guidance: edit
   the vault on one device at a time; moving it uses explicit export copy → import copy;
   separate copies are never merged.
2. **Create live vault.** Tap **Create live vault**. The vault opens at the app-private
   path `/data/user/0/dev.tenantevidence.app/vault.sqlite3` (`app_data_dir()` on Android
   is the package data root, not its `files/` subdirectory), verification passes with 0
   entries, and the header shows the vault path, vault id, entry count and chain head.
3. **Confirm app-private storage.** The release APK is not debuggable, so `run-as` fails.
   On the default emulator system image use root `adb`:

   ```bash
   adb root
   adb shell ls -l /data/user/0/dev.tenantevidence.app/vault.sqlite3
   ```

   Expect `-rw------- 1 u0_a... u0_a...` owned by the app uid under its private data
   directory (not shared storage). With a debug APK, `adb shell run-as
   dev.tenantevidence.app ls -l vault.sqlite3` works as well.
4. **Add a room.** Open the **Rooms** tab, add a room (for example `Kitchen`), confirm it
   appears.
5. **Add an entry with a camera photo.** Open **Timeline** → **Add entry**. On mobile the
   Photos section shows **Take photo** and **Add photos**. Tap **Take photo**; the system
   camera app opens without a CAMERA permission prompt. Capture a photo and confirm it
   is added as a draft preview. If the emulator camera is unavailable, take a photo with
   the emulator's virtual scene camera (or document the observation and use **Add
   photos** with an image pushed to the emulator via
   `adb push photo.jpg /sdcard/Pictures/photo.jpg`). Fill a title/body, save, and confirm
   the entry appears in the timeline with a photo count and the media details show a
   SHA-256 hash. Verification remains green (`1` entry checked).
6. **Add a gallery photo.** Create another entry using **Add photos** (system document
   picker, `image/*`, multiple selection allowed). Select one or more images; confirm
   previews/inspection, EXIF capture-time hint wording if present, and save. Only JPEG,
   PNG or WebP are accepted; unsupported formats show an error.
7. **Reminders.** Open **Reminders**, create a reminder due in the near future (for
   example 1–2 minutes ahead). Allow the `POST_NOTIFICATIONS` runtime prompt if shown.
   Confirm the reminder is scheduled with Android local notifications; wait for the due
   time (or check `adb shell dumpsys notification --noredact | grep -i tenant-evidence`
   / logcat) and confirm the notification appears. Complete or delete the reminder and
   confirm scheduled notifications are cancelled/rescheduled (no duplicates). Past-due
   reminders still notify while the app is running.
8. **Export vault copy.** Tap **Export vault copy**; the app writes
   `cache/share/tenant-evidence-vault-<id-prefix>.sqlite3` and opens the Android share
   sheet. Choose a destination reachable by the host (or confirm the share sheet opens
   and pull the copy from `cache/share` with `adb` if no file manager target is
   available — document whichever path is real). Confirm the notice and one-writer
   guidance appear. On an emulator with no file-manager share target the chooser may show
   "No apps can perform this action"; the cache copy is still written and can be pulled:

   ```bash
   adb root
   adb exec-out cat /data/user/0/dev.tenantevidence.app/cache/share/tenant-evidence-vault-<id-prefix>.sqlite3 > /tmp/vault-copy.sqlite3
   ```

   The copy is byte-identical to the live vault at export time.
9. **Import vault copy.** Tap **Import vault copy** (or **Import vault file** from the
   gate) and pick a vault file with the system document picker. If a live vault already
   exists, an in-app confirmation warns that the current live vault will be replaced;
   cancelling must make no backend call and keep the current vault. Confirming imports
   the copy into app-private storage and opens it; invalid/non-vault files show an error
   and leave the current live vault untouched. A valid-but-tampered vault imports
   read-only (verification banner, export/mutations disabled). After importing a valid
   vault, adding an entry/room immediately (without restarting the app) must succeed —
   the imported live vault is reopened on its live path after the atomic rename.
10. **Export full evidence pack.** Set the **Export date**, tap **Export full evidence
    pack**. The app writes `cache/share/evidence-pack-<date>.zip` and opens the share
    sheet (no folder picker on Android). The ZIP contains
    `evidence-pack-<date>/manifest.json`, `evidence-pack-<date>/evidence-pack.pdf` and
    `evidence-pack-<date>/media/<sha256>` original bytes.
11. **Transfer phone → desktop.** Pull or copy the exported vault copy and evidence-pack
    ZIP from the share destination (or via `adb exec-out run-as`/`adb pull` from the app
    cache for the emulator), then on the host:

    ```bash
    adb root
    adb exec-out cat /data/user/0/dev.tenantevidence.app/cache/share/evidence-pack-<date>.zip > /tmp/evidence-pack-<date>.zip
    ./target/debug/tenant-evidence verify-vault /tmp/vault-copy.sqlite3
    unzip -q /tmp/evidence-pack-<date>.zip -d /tmp/tenant-pack
    # if unzip is not installed: python3 -m zipfile -e /tmp/evidence-pack-<date>.zip /tmp/tenant-pack
    ./target/debug/tenant-evidence verify-pack /tmp/tenant-pack/evidence-pack-<date>
    ```

    Both must print `OK: ...` and exit 0. Optionally open the vault copy in the desktop
    app (copy it to a temp path first) and confirm entries/chain head match.
12. **Transfer desktop → phone.** On the desktop, export a vault copy or copy an existing
    vault file (do not edit the same vault on both devices at once). Push it to the
    emulator (`adb push vault.sqlite3 /sdcard/Download/`), then import it on the phone
    via **Import vault copy** / **Import vault file** and confirm the replacement
    confirmation and matching entries/chain head.
13. **Tamper checks.** Tamper a copy of the media or manifest in the unzipped pack on the
    desktop and run `verify-pack` again: it must print `FAIL at <location>: <reason>`
    and exit 1. Tamper a copy of a vault and open/import it: the app shows the read-only
    verification banner, blocks entries/export, and never repairs the vault.
14. **Read-only export refusal.** With a tampered vault open read-only, the export
    button is disabled; attempting export through the backend must refuse and create no
    ZIP.
15. **Offline/airplane mode.** Enable airplane mode in the emulator and confirm the app
    still opens the live vault, adds entries/rooms, exports and shares; no network
    permission exists.

## 6. Cleanup

```bash
adb uninstall dev.tenantevidence.app
adb emu kill        # stop emulator
# remove any temporary host test directories/packs you created
```

## 7. Observed acceptance results (local run, 2026-12-26/27 and 2026-12-28)

Environment: AVD `tenant-m4` (`system-images;android-36;default;x86_64`), headless,
`adb root` on the default image, JDK 21 + Rust 1.101.0 with Android targets. Release APK
built with `npm --prefix apps/app run tauri -- android build --apk --ci` (exit 0), then
signed with the host debug keystore only for emulator install
(`/tmp/opencode/app-release-signed.apk`).

- **Manifest/APK permissions:** `aapt2 dump permissions` on the unsigned release APK and
  `adb shell dumpsys package dev.tenantevidence.app | grep -i permission` both show only
  `RECEIVE_BOOT_COMPLETED`, `WAKE_LOCK`, `POST_NOTIFICATIONS` and the notification
  plugin's `dev.tenantevidence.app.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`; no
  `INTERNET`, `CAMERA`, storage or location permission. `./scripts/check-offline.sh` →
  `offline ok`.
- **App-private live vault:** created from the mobile gate. `adb shell ls -l
  /data/user/0/dev.tenantevidence.app/vault.sqlite3` → `-rw------- 1 u0_a150 u0_a150`,
  that is `app_data_dir()/vault.sqlite3` (not under `files/`); release APK is not
  debuggable so `run-as` fails as expected.
- **Rooms, camera/gallery capture:** added room `Kitchen`, entry #1 `Leaking` with
  **Take photo** through the system camera (`com.android.camera2/CaptureActivity`,
  emulator virtual scene; no CAMERA prompt). Draft `camera-<ts>.jpg` was 75715 bytes with
  an EXIF capture-time prefill hint; saved media SHA-256
  `08785fe0780ee5b53eb5f334fd10659ab0dbebf185e8dbd1d3da024e57cb0379` matched the host
  photo bytes, verification passed (1 entry, 1 media). Added entry #2 `Gallery-entry`
  with **Add photos** through the system Photo Picker (`PhotoPickerGetContentActivity`);
  incoming copy 75715 bytes, 2 entries/2 media refs, chain head
  `2cec3af63767c5a0b8b88993a5f836579dfa556e0a6046d15ea9dbd503234a8c`; verification
  passed.
- **Reminders/notifications:** created reminder `Pay-rent` due 2026-12-26 20:32 local
  (IST). The `POST_NOTIFICATIONS` prompt appeared only when the reminder was added and
  was allowed. Alarm was scheduled (`TimedNotificationPublisher` origWhen
  `1798297320000`) and fired with notification id `2074755625`, title
  `tenant-evidence reminder`, text `Pay-rent`.
- **Export vault copy (phone → desktop):** wrote
  `cache/share/tenant-evidence-vault-c3eaaf68.sqlite3` (151552 bytes, byte-identical to
  the live vault at export time). Share chooser opened with "No apps can perform this
  action" (no octet-stream target); pulled via `adb root` + `adb exec-out cat`.
  Desktop `verify-vault` → `OK: 1 entries, 1 media checked, chain head
  1e83046e7f0b072ad5e728240a6cf6e87190253c9497aedb976a13eacc16c3dd`, exit 0.
- **Export full evidence pack (share ZIP):** wrote
  `cache/share/evidence-pack-2026-12-26.zip` (90894 bytes, SHA-256
  `48bde43b000208befbea8e85ed5e7c92c02b079a58db48954fb67d2e3d6bfa14`); share sheet
  opened the Bluetooth chooser. ZIP listing had fixed `1980-01-01 00:00:00` timestamps
  and layout `evidence-pack-2026-12-26/{evidence-pack.pdf 12793, manifest.json 1786,
  media/08785... 75715}`. Extracted and verified with desktop CLI → `OK: 2 entries, 1
  media checked, chain head 2cec3af6..., manifest 054f02e5...`, exit 0; media bytes
  identical; PDF contained `tamper-evident evidence record and not legal advice` and zero
  occurrences of `court-admissible`. Tampering a media copy → `FAIL at media/08785...:
  media length mismatch: 08785...`, exit 1.
- **Import vault copy (desktop → phone):** replaced the live vault with a desktop vault
  after the in-app replacement confirmation; cancelling made no picker/backend call.
  Result: 1 entry, chain head `1e83046e7f0b072ad5e728240a6cf6e87190253c9497aedb976a13eacc16c3dd`,
  verification passed (1 entry, 1 media), notice and one-writer guidance visible;
  device vault bytes matched the imported desktop copy.
- **Tampered vault import / read-only:** a copy of the vault with the first media byte
  flipped passed SQLite open but failed chain verification (`FAIL at entry 1: media hash
  mismatch` on host). Pushed to `/sdcard/Download/tampered-vault.sqlite3` and imported
  through the picker; the app opened it read-only with the red banner (`Verification
  failed at entry 1: media hash mismatch ... The vault is now read-only: adding entries,
  changing rooms or reminders, and export are blocked. Viewing and search still work.`),
  disabled **Export full evidence pack** and **Add entry**, and never repaired the file
  (device vault byte-identical to the imported tampered file; CLI `verify-vault` failed
  with the same reason). No new ZIP was written to `cache/share`; backend export refusal
  is also covered by the read-only session tests.
- **Invalid vault import:** pushed a 27-byte text file as
  `/sdcard/Download/not-a-vault.sqlite3`; import showed the alert `sqlite error: file is
  not a database` (role=alert) and left the live vault bytes unchanged.
- **Acceptance bug found and fixed:** adding an entry immediately after importing a valid
  vault failed with `sqlite error: attempt to write a readonly database` (writes worked
  only after closing/reopening the app). Root cause: `import_live_vault` kept its SQLite
  connection open on the temporary file across the atomic rename. The regression test in
  `session.rs` failed with the same error before the fix; after the fix the validation
  connection is dropped before rename and the live path is reopened (test passes). Release
  APK rebuilt, reinstalled and retested: importing the desktop vault then immediately
  adding `Post import entry` succeeded, giving 2 entries and chain head
  `e51f7c69ff9b640f4e46b62ac36aa975a63383f7d8efd4ab6357e4f6efb49713`.
- **Offline/airplane mode:** with `airplane_mode_on=1` (`Active default network: none`)
  the app opened the live vault, added the entry above, verified it, and exported
  `evidence-pack-2026-12-28.zip` (90333 bytes) without network; pulled with `adb exec-out
  cat`, extracted with `python3 -m zipfile -e` (no `unzip` on host), desktop CLI →
  `OK: 2 entries, 1 media checked, chain head e51f7c69..., manifest c708fa89...`, exit 0;
  tampered media copy → `FAIL at media/08785...: media hash mismatch`, exit 1; device
  vault `verify-vault` → `OK: 2 entries, 1 media checked, chain head e51f7c69...`, exit
  0.
- **Emulator note:** after one cold boot the first WebView launch rendered blank until
  force-stop/relaunch; subsequent launches loaded normally. `uiautomator` does not expose
  the WebView DOM, so UI steps were driven with `adb shell input` and screenshots.
- **Whole-branch review follow-up (2026-12-28):** fixed without changing the recorded
  acceptance flows: FileProvider is scoped to `incoming/` and `share/` only, and
  `share_file`/Rust paths reject anything else; import rejects WAL headers/sidecars and
  validates candidates read-only without mutating bytes, cleans incoming candidates on
  all paths (including session-lock errors and post-rename reopen failures, which clear
  the stale session); export copies are gated/re-verified read-only; ZIP writes are
  single-pass CRC-copied and post-write verified with parent fsync; mobile cache drafts
  are discarded on cancel/remove/save/failure/unmount/late picker and capped at 20;
  startup sweeps stale incoming/share cache; reminders use persisted per-vault
  id+dueAt markers with serialized, awaited sends and restart duplicate suppression;
  `check-offline.sh` rejects any release permission declaration. Full direct-equivalent
  gate rerun green (see `docs/status.md`); release APK rebuilt and reinstalled on the
  emulator for a post-fix launch/share smoke check.

See `docs/status.md` for the concise ledger entry.
