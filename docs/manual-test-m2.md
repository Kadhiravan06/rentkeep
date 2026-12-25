# M2 desktop app — manual test script

Date: 2026-12-24
Scope: local-first desktop app (vault create/open, rooms, timeline, entries, photos,
search, reminders and read-only verification gate). Evidence pack export was a visible
placeholder in M2 and is now implemented in M3; see `docs/manual-test-m3.md`.

Wording reminder: call the vault a **tamper-evident evidence record**. Never claim it is
"court-admissible". The app gives no legal advice.

## Prerequisites

- Linux desktop with the Tauri 2 system libraries (`libwebkit2gtk-4.1-dev`,
  `libgtk-3-dev`, `libsoup-3.0-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).
- Rust stable (`cargo`, `rustfmt`, `clippy`), Node.js 20+ and npm.
- Python 3 with the standard `sqlite3` module (only for the tamper step).
- A test photo or two (JPEG, PNG or WebP); one with an EXIF `DateTimeOriginal` tag is
  ideal for the prefill check.
- Install app dependencies (network needed only for this install step):

```bash
npm ci --prefix apps/app
# or: npm --prefix apps/app install
```

No network account, sync or telemetry is used after dependencies are installed.

## Run commands

Start the desktop app in development mode:

```bash
npm --prefix apps/app run tauri dev
```

Offline build check (Vite bundle embedded in the Rust binary):

```bash
npm --prefix apps/app run build && cargo build -p tenant-evidence-app
```

Optional automated gates:

```bash
just check
# Without just installed:
cargo fmt --all -- --check
./scripts/check-offline.sh
npm --prefix apps/app run check
npm --prefix apps/app run test
npm --prefix apps/app run build
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/check-docs.sh
```

The `offline ok` output confirms no network APIs or URLs exist in app source. Any
attempted external origin is also blocked by the Tauri CSP.

## Manual test steps

1. **Create a vault**
   - Click **Create vault**, choose a path such as
     `~/Documents/tenant-evidence-vault.sqlite3`.
   - Expected: the vault header shows the exact path, a vault id, `0` entries, a full
     64-character lowercase chain head, and the status *Verification passed: 0 entries,
     0 media checked.*
   - The file is created owner-only (mode `0600` on Linux).

2. **Add rooms**
   - Open the **Rooms** tab and add `Kitchen`, then `Bathroom`.
   - Both appear in the list. Rename `Bathroom` to `Bath` and confirm the list updates;
     rename back if you like. A room referenced by an entry cannot be deleted (the app
     shows a clear error); leave both rooms for later steps.

3. **Add a photo entry (condition)**
   - Open **Timeline** and click **Add entry**.
   - Choose kind *Condition*, room *Kitchen*, title `Leaking tap`, body
     `Kitchen sink drips`.
   - Click **Add photos**, select a JPEG/PNG/WebP photo (ideally with EXIF capture time).
   - Expected: thumbnail preview, filename and byte size appear, with a **Remove**
     button per photo.
   - If the photo has EXIF `DateTimeOriginal` and **Occurred at** was empty, that field is
     prefilled with the capture time (camera time has no timezone; treated as UTC and
     converted to your local time) and the note *Capture time prefilled from photo EXIF
     (camera time has no timezone; treated as UTC and converted to your local time); edit
     if needed.* is shown. Edit the time if desired. The original photo bytes are never
     rewritten. Files over 25 MB are rejected clearly and left untouched; more than 20
     photos per entry are rejected.
   - Click **Save entry**. Expected: the form closes and the timeline shows entry `#1`
     with kind badge *Condition*, title, `Kitchen`, recorded time, `1 photos` and a short
     hash.

4. **Add a repair request superseding entry #1**
   - Click **Add entry** again: kind *Repair request*, room *Kitchen*, title
     `Fix leaking tap`, body `Landlord notified`, **Supersedes** `#1: Leaking tap`, no
     photo, optional occurred date.
   - Save. The timeline shows `#2`; selecting it shows its `Supersedes` id, which matches
     entry #1's id.

5. **Filter the timeline**
   - Use **Room** `Kitchen`: both entries remain; choose a room with no entries or use
     another combination if you added rooms to confirm filtering by room id.
   - Choose **Kind** *Repair request*: only `#2` is listed.
   - Type `tap` in **Filter timeline**: both match; type `fix` (or a unique body word) to
     narrow to one; type `zzz` to see *No entries match.*
   - Clear the filters and confirm both entries return in ascending sequence order.

6. **View entry detail**
   - Click `#1 Leaking tap` in the timeline (or from search).
   - Expected: title, kind, room, body, recorded time and occurred time (if set; shown
     with the local UTC offset, e.g. `(UTC+00:00)`), plus **Previous hash** and **Entry
     hash** in full lowercase monospace hex. The entry hash matches the chain head shown
     in the header for the latest entry.
   - The photo loads from the vault with its filename (or `Entry photo`), byte size,
     lowercase sha256, and an explicit UTC `EXIF capture hint (camera time treated as
     UTC)` line if present.
   - Click **Close detail**.

7. **Search**
   - Open **Search**, type `tap` and click **Search** (or press Enter).
   - Results show sequence, title, kind and room. Click the result to open its detail;
     verify body, hashes and photo as above.
   - Submit a blank query: results clear and no search runs.
   - Search for something absent (e.g. `zzz`): *No results.* appears.

8. **Reminders and local notifications**
   - Open **Reminders**. Add a reminder `Call landlord about tap` due about one minute
     from now, optionally linked to entry `#1 Leaking tap`. Add a second reminder due in
     the future.
   - Expected: reminders list title, formatted due time, `Pending` (or `Completed` with a
     time), and the linked entry's short id.
   - If the OS asks for notification permission, allow it. Keep the app running. When the
     first reminder's due time passes (the app checks every 30 seconds and on snapshot
     changes), a local notification titled `tenant-evidence reminder` with the reminder
     title should appear. Notifications are best-effort and only fire while the app is
     running; there is no background daemon.
   - Use **Complete** on a reminder: its status becomes `Completed` with a timestamp and
     the Complete button disappears. Use **Edit** to change a title or due time, then
     **Save changes**; use **Cancel edit** to leave the form without saving. Use
     **Delete** to remove a reminder.

9. **Restart and persistence**
   - Close the app window without clicking **Close vault**. Reopen it with the same run
     command in the same mode (`npm --prefix apps/app run tauri dev`).
   - Expected: the last vault path was remembered in webview local storage and the vault
     auto-opens with rooms, entries, photos and reminders intact and verification passing.
   - Clicking **Close vault** instead returns to the welcome gate, clears the remembered
     last path, and blocks further commands until a vault is opened. Reopening the same
     file manually still shows all data. (The last-vault path is stored per webview
     origin, so dev and built origins keep separate last-path entries.)

10. **Tamper detection and read-only mode**
    - Close the app completely.
    - Edit the test vault's stored projection column directly (this simulates tampering
      outside the app; adjust the vault path):

      ```bash
      python3 -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute(\"UPDATE entries SET body='tampered body' WHERE seq=1\"); c.commit(); c.close()" ~/Documents/tenant-evidence-vault.sqlite3
      ```

    - Reopen the app with the same run command.
    - Expected: a prominent **red failure banner** (`role=alert`) appears saying
      *Verification failed at entry 1: stored column 'body' does not match payload. The
      vault is now read-only: adding entries, changing rooms or reminders, and export are
      blocked. Viewing and search still work.* There is no dismiss button.
    - Confirm **blocked controls**: Timeline **Add entry** is disabled (tooltip
      `Verification failed`); Rooms **Add room**/**Rename**/**Delete** are disabled and
      the add form is disabled; Reminders inputs and **Add reminder**/**Complete**/**Edit**/
      **Delete** are disabled with the note *Verification failed: reminders are
      read-only.*; the header **Export full evidence pack** button is disabled.
    - Confirm **still works**: timeline entries still display (payload-derived, so entry
      #1 shows its original body `Kitchen sink drips`, not the tampered column), entry
      detail still shows hashes and the photo still loads, and Search returns results
      including entry #1. Clicking **Re-verify** (banner or header) reports the same
      failure; the vault is never silently repaired or rewritten. (If instead the stored
      chain head is altered, the banner uses vault-level wording without an entry number:
      *Verification failed: chain head does not match the last entry…*.)
    - Delete the tampered test vault when finished.

11. **Wording check**
    - Welcome gate and header say this is a local tamper-evident evidence record and *not
      legal advice*. No screen claims evidence is "court-admissible". The M2 placeholder
      for evidence pack export has been replaced by the real export in M3; follow
      `docs/manual-test-m3.md` for the export walkthrough.
