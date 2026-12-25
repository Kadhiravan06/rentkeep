# M3 evidence pack — manual test script

Date: 2026-12-25
Scope: full-vault evidence-pack export from the desktop app (date picker + folder
picker), canonical manifest v1, deterministic PDF, original media copies, standalone
`verify-pack` verification, reproducibility and the read-only export gate.

Wording reminder: call the result a **tamper-evident evidence record**. Never claim it is
"court-admissible". The app and PDF give no legal advice.

## Prerequisites

- Linux desktop with the Tauri 2 system libraries and the Rust/Node toolchain described
  in `docs/manual-test-m2.md`.
- Frontend dependencies installed (`npm ci --prefix apps/app` or
  `npm --prefix apps/app install`).
- A test photo or two (JPEG, PNG or WebP). Note that exported original photo files are
  copied unchanged, so any embedded EXIF/GPS metadata in them is included in the pack.
- Optional CLI build to run verification directly:

```bash
cargo build -p tenant-evidence-cli
```

The examples below use `./target/debug/tenant-evidence`; `cargo run -p
tenant-evidence-cli --bin tenant-evidence --` works too.

## Walkthrough

1. **Create a vault with entries and photos**
   - Start the app (`npm --prefix apps/app run tauri dev`, or build and run the desktop
     binary per `docs/manual-test-m2.md`).
   - Create a vault under a temporary folder, add a room (for example `Kitchen`), add an
     entry with a photo and a second entry with no photo. Keep the vault path handy.

2. **Export from the app**
   - In the vault header, check the new **Export date** date input and the hint
     *Writes evidence-pack-YYYY-MM-DD/ (evidence-pack.pdf, manifest.json and original
     media) into a folder you choose. Original photo files are copied unchanged and may
     contain embedded EXIF/GPS metadata.* The input defaults to today's local date.
   - Pick an export date (for example `2026-12-25`), click **Export full evidence pack**
     and choose a parent folder in the directory dialog.
   - Expected: a notice appears with `Exported evidence pack to
     <parent>/evidence-pack-2026-12-25 (2 entries, 1 media, manifest <64-hex>).`
   - Inspect the folder:
     - `evidence-pack-2026-12-25/evidence-pack.pdf`
     - `evidence-pack-2026-12-25/manifest.json`
     - `evidence-pack-2026-12-25/media/<sha256>` containing the original photo bytes
       (`cmp` against the source photo, or `sha256sum` matches the file name).
     - `sha256sum evidence-pack-2026-12-25/manifest.json` equals the manifest hash shown
       in the notice.
   - Open `evidence-pack.pdf` in a PDF viewer. Confirm:
     - Cover: `tenant-evidence`, `Tamper-evident evidence pack`, vault id, export date,
       entry count, chain head, Manifest SHA-256.
     - Wording: *This is a tamper-evident evidence record and not legal advice.*,
       verification caveat (integrity since recording does not prove timestamps/content
       are true), and the no-external-anchoring limitation paragraph.
     - Verification instructions: `Run: tenant-evidence verify-pack <pack-dir>` and
       references to `manifest.json`, `media/<sha256>` and `evidence-pack.pdf`, plus the
       instruction to compare the manifest SHA-256.
     - Timeline: each entry shows `Entry #<seq> - <kind>`, title, room, recorded/occurred
       timestamps in UTC, body, photo metadata line and preview (or *Photo preview
       unavailable for this file.* for undecodable test bytes), entry id, previous hash
       and entry hash. Every page has `tenant-evidence - page N of M` footer.
     - The PDF never contains the phrase "court-admissible".

3. **Verify the pack with the CLI**
   - Run:

     ```bash
     ./target/debug/tenant-evidence verify-pack <parent>/evidence-pack-2026-12-25
     echo $?
     ```

   - Expected: exit code `0`; stdout `OK: 2 entries, 1 media checked, chain head
     <head>, manifest <manifest-sha>`; empty stderr.
   - Copy the pack folder and test tamper cases (each should exit `1`, print
     `FAIL at ...` on stdout and keep stderr empty):
     - Flip a byte in `media/<sha256>` (same length): `FAIL at media/<sha256>: media hash
       mismatch: <sha256>`.
     - Truncate or append a byte to `media/<sha256>`: `FAIL at media/<sha256>: media
       length mismatch: <sha256>`.
     - Delete `media/<sha256>`: `FAIL at media/<sha256>: media file is missing or
       unreadable: ...`.
     - Edit `manifest.json` (for example replace a title string with a different title
       without updating hashes): `FAIL at entry 1: entry hash does not match payload`.
     - Delete `manifest.json`: `FAIL at manifest.json: manifest.json is missing or
       unreadable: ...`.
     - Delete `evidence-pack.pdf`: `FAIL at evidence-pack.pdf: evidence-pack.pdf is
       missing`.
     - Make `evidence-pack.pdf` empty: `FAIL at evidence-pack.pdf: evidence-pack.pdf is
       empty`.
     - Replace `evidence-pack.pdf` with plain text: `FAIL at evidence-pack.pdf:
       evidence-pack.pdf does not start with a PDF header`.
     - Truncate the end of `evidence-pack.pdf`: `FAIL at evidence-pack.pdf:
       evidence-pack.pdf does not end with %%EOF`.
     - Change `D:20261225000000Z` in the PDF metadata to another date: `FAIL at
       evidence-pack.pdf: evidence-pack.pdf metadata does not match the export date`.
     - Alter the disclaimer or manifest SHA-256 in the PDF cover text: `FAIL at
       evidence-pack.pdf: evidence-pack.pdf does not match the manifest`.
     - On Unix, replace `media/<sha256>` with a symlink to a copy outside the pack:
       `FAIL at media/<sha256>: media file is missing or unreadable: not a regular file`,
       and similarly for a symlinked `manifest.json` or `evidence-pack.pdf`.
   - Run against a path that does not exist or is a regular file: exit code `2`, stdout
     empty, stderr starts with `error:`.

4. **Reproducibility**
   - Export the same unchanged vault with the same export date into two different parent
     folders (use two separate parent directories so neither target already exists).
   - Expected: `cmp` reports both `manifest.json` and `evidence-pack.pdf` are
     byte-identical between the two packs, and the manifest SHA-256 in the notices
     matches.
   - Export the same vault with a different date (for example `2026-12-26`): the
     manifest bytes and PDF bytes differ, and the PDF `/CreationDate`/`/ModDate` metadata
     shows `D:20261226000000Z`.
   - Try exporting again into the same parent/date: the app shows an export-directory
     already-exists error and does not overwrite the earlier pack.

5. **Read-only gate and export refusal**
   - Close the app completely, then tamper with the vault's stored projection column
     (same command as `docs/manual-test-m2.md` step 10):

     ```bash
     python3 -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute(\"UPDATE entries SET body='tampered body' WHERE seq=1\"); c.commit(); c.close()" ~/Documents/tenant-evidence-vault.sqlite3
     ```

   - Reopen the app with the same vault. Expected: red failure banner
     *Verification failed at entry 1: …*; the **Export date** input and **Export full
     evidence pack** button are both disabled, and the timeline/rooms/reminders display
     read-only.
   - Click **Re-verify**: the same failure is reported; the vault is not repaired.
   - No `evidence-pack-*` directory is created in the previously chosen export folder.
     (The backend also calls `Session::ensure_export_allowed()` before writing; a
     tamper detected at export time returns `ReadOnly` and creates no folder, covered by
     backend tests.)

6. **Cancel and failure handling**
   - On a writable vault, click **Export full evidence pack** and cancel the directory
     picker: no new folder is created and no export notice is shown.
   - Choose a parent folder that already contains an `evidence-pack-<date>/` directory
     with a marker file: export shows an error alert (`export directory already exists`);
     the marker file is untouched.
   - After a successful export, click **Re-verify**: the export notice is cleared (also
     when re-verification reports a failure or errors).
   - After a successful export, switch to another tab (for example **Rooms**): the
     export notice is cleared.
   - Clear the date input and click export: nothing happens (no dialog, no backend call).

7. **Empty vault**
   - Create a fresh vault with no entries, export it for a date, and run `verify-pack`.
   - Expected: notice/result reports 0 entries and 0 media; pack contains
     `manifest.json`, `evidence-pack.pdf` and an empty `media/` directory; `verify-pack`
     exits `0` with `OK: 0 entries, 0 media checked, chain head
     0000000000000000000000000000000000000000000000000000000000000000, manifest ...`.

8. **Wording and cleanup**
   - Confirm every screen and PDF uses tamper-evident evidence record language and
     never claims "court-admissible" or gives legal advice.
   - Delete the test vault and exported pack folders when finished.
