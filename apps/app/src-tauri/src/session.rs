//! Testable app session: one open vault plus the latest verification report.
//! Every mutation and the export gate fail closed when verification fails.

use crate::archive::zip_directory;
use crate::error::AppError;
use crate::media::{
    data_url, inspect_media_file, read_media_file, MAX_MEDIA_BYTES, MAX_MEDIA_PATHS,
};
use crate::views::{
    EntryView, ExportSummaryView, MediaData, MediaDraft, NewEntryInput, ReminderView, RoomView,
    ShareExportView, VaultCopyView, VaultInfo, VaultSnapshot, VerificationView,
};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tenant_evidence_core::{
    detect_image_mime, from_hex_32, to_hex, ChainError, EntryKind, NewEntry, Vault, VaultError,
    VerificationReport, VerifyFailure,
};

struct OpenVault {
    vault: Vault,
    path: String,
    verification: VerificationReport,
}

const MAX_VAULT_IMPORT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

fn ensure_private_dir(dir: &Path) -> Result<(), AppError> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn create_private_temp(dir: &Path, prefix: &str) -> Result<(PathBuf, File), AppError> {
    let pid = std::process::id();
    for attempt in 0..1_000u32 {
        let path = dir.join(format!(".{prefix}-{pid}-{attempt}.tmp"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Err(AppError::Config(
        "could not create a temporary file".to_string(),
    ))
}

fn copy_regular_file(source: &Path, dest: &mut File) -> Result<u64, AppError> {
    let mut source_file = File::open(source)?;
    let copied = io::copy(&mut source_file, dest)?;
    dest.sync_all()?;
    Ok(copied)
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_sqlite_sidecars(path: &Path) {
    for suffix in ["-wal", "-shm", "-journal"] {
        let _ = fs::remove_file(sidecar_path(path, suffix));
    }
}

fn reject_sqlite_sidecars(source: &Path) -> Result<(), AppError> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = sidecar_path(source, suffix);
        if fs::symlink_metadata(&sidecar).is_ok() {
            return Err(AppError::Mobile(format!(
                "vault file has an adjacent SQLite {suffix} file; close any program using it and export a vault copy from the app instead"
            )));
        }
    }
    Ok(())
}

/// Reject WAL-mode database headers before SQLite opens them. Rollback journal mode
/// (the app's vault format) stores 1 in header bytes 18 and 19; WAL stores 2 and can
/// carry committed rows in a separate `-wal` file that a single-file copy would lose.
fn reject_wal_mode(path: &Path) -> Result<(), AppError> {
    use std::io::Read;
    let mut header = [0u8; 20];
    let mut file = File::open(path)?;
    let mut filled = 0;
    while filled < header.len() {
        let read = file.read(&mut header[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    if filled >= 20 && &header[..16] == b"SQLite format 3\0" && (header[18] == 2 || header[19] == 2)
    {
        return Err(AppError::Mobile(
            "WAL-mode vault files are not supported; export a vault copy from the app so all committed entries are included".to_string(),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn sync_parent_dir(path: &Path) -> Result<(), AppError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_dir(_path: &Path) -> Result<(), AppError> {
    Ok(())
}

fn verification_error_report(reason: String) -> VerificationReport {
    VerificationReport {
        ok: false,
        entries_checked: 0,
        media_checked: 0,
        chain_head: [0u8; 32],
        first_failure: Some(ChainError {
            seq: 0,
            reason: VerifyFailure::VerificationError(reason),
        }),
    }
}

pub struct Session {
    open: Option<OpenVault>,
    #[cfg(test)]
    fail_reopen_after_rename: bool,
}

/// Current wall-clock time in Unix milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            open: None,
            #[cfg(test)]
            fail_reopen_after_rename: false,
        }
    }

    pub fn create_vault(&mut self, path: &str, now_ms: i64) -> Result<VaultSnapshot, AppError> {
        let vault = Vault::create(Path::new(path), now_ms)?;
        let verification = vault.verify()?;
        let candidate = OpenVault {
            vault,
            path: path.to_string(),
            verification,
        };
        let snapshot = Self::snapshot_of(&candidate)?;
        self.open = Some(candidate);
        Ok(snapshot)
    }

    pub fn open_vault(&mut self, path: &str) -> Result<VaultSnapshot, AppError> {
        let vault = Vault::open(Path::new(path))?;
        let verification = vault.verify()?;
        let candidate = OpenVault {
            vault,
            path: path.to_string(),
            verification,
        };
        let snapshot = Self::snapshot_of(&candidate)?;
        self.open = Some(candidate);
        Ok(snapshot)
    }

    pub fn close_vault(&mut self) {
        self.open = None;
    }

    pub fn verify_vault(&mut self) -> Result<VaultSnapshot, AppError> {
        self.refresh_verification()?;
        self.snapshot()
    }

    fn refresh_verification(&mut self) -> Result<(), AppError> {
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        let report = match open.vault.verify() {
            Ok(report) => report,
            Err(err) => {
                verification_error_report(format!("verification could not be completed: {err}"))
            }
        };
        open.verification = report;
        Ok(())
    }

    fn verify_after_commit(&mut self) -> Result<(), AppError> {
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        let report = match open.vault.verify() {
            Ok(report) => report,
            Err(err) => verification_error_report(format!(
                "changes were saved, but verification could not be completed: {err}"
            )),
        };
        open.verification = report;
        Ok(())
    }

    pub fn snapshot(&self) -> Result<VaultSnapshot, AppError> {
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        Self::snapshot_of(open)
    }

    fn snapshot_of(open: &OpenVault) -> Result<VaultSnapshot, AppError> {
        let mut entries_error = None;
        let entries = match open.vault.entries() {
            Ok(entries) => entries
                .into_iter()
                .map(EntryView::from_entry)
                .collect::<Vec<_>>(),
            Err(err) => {
                entries_error = Some(err.to_string());
                Vec::new()
            }
        };
        let entry_count = open.vault.entry_count()?;
        let rooms = open
            .vault
            .list_rooms()?
            .into_iter()
            .map(RoomView::from)
            .collect();
        let reminders = open
            .vault
            .list_reminders()?
            .into_iter()
            .map(ReminderView::from)
            .collect();
        let chain_head = match open.vault.chain_head_hex() {
            Ok(head) => head,
            Err(_) if !open.verification.ok => "unreadable (verification failed)".to_string(),
            Err(err) => return Err(err.into()),
        };
        let info = VaultInfo {
            path: open.path.clone(),
            vault_id: open.vault.vault_id()?,
            created_at: open.vault.created_at()?,
            entry_count,
            chain_head,
            verification: VerificationView::from_report(&open.verification),
            read_only: !open.verification.ok,
        };
        Ok(VaultSnapshot {
            info,
            rooms,
            entries,
            entries_error,
            reminders,
        })
    }

    fn require_writable(&mut self) -> Result<(), AppError> {
        self.refresh_verification()?;
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        if open.verification.ok {
            return Ok(());
        }
        let (seq, reason) = match &open.verification.first_failure {
            Some(failure) => (failure.seq, failure.reason.to_string()),
            None => (0, "verification failed".to_string()),
        };
        Err(AppError::ReadOnly { seq, reason })
    }

    pub fn add_room(&mut self, name: &str) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.add_room(name)?;
        self.snapshot()
    }

    pub fn rename_room(
        &mut self,
        room_id: &str,
        new_name: &str,
    ) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.rename_room(room_id, new_name)?;
        self.snapshot()
    }

    pub fn delete_room(&mut self, room_id: &str) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.delete_room(room_id)?;
        self.snapshot()
    }

    /// Fixed app-private path of the Android live vault.
    pub fn live_vault_path(data_dir: &Path) -> PathBuf {
        data_dir.join("vault.sqlite3")
    }

    pub fn create_live_vault(
        &mut self,
        data_dir: &Path,
        now_ms: i64,
    ) -> Result<VaultSnapshot, AppError> {
        ensure_private_dir(data_dir)?;
        let path = Self::live_vault_path(data_dir);
        let vault = Vault::create(&path, now_ms)?;
        let verification = vault.verify()?;
        let candidate = OpenVault {
            vault,
            path: path.to_string_lossy().into_owned(),
            verification,
        };
        let snapshot = Self::snapshot_of(&candidate)?;
        self.open = Some(candidate);
        Ok(snapshot)
    }

    pub fn open_live_vault(&mut self, data_dir: &Path) -> Result<VaultSnapshot, AppError> {
        let path = Self::live_vault_path(data_dir);
        let vault = Vault::open(&path)?;
        let verification = vault.verify()?;
        let candidate = OpenVault {
            vault,
            path: path.to_string_lossy().into_owned(),
            verification,
        };
        let snapshot = Self::snapshot_of(&candidate)?;
        self.open = Some(candidate);
        Ok(snapshot)
    }

    /// Replace the app-private live vault with a validated copy of `candidate_src`.
    /// Invalid candidates and I/O failures leave the live file and current session
    /// untouched. A valid vault with a failed verification report is imported as-is and
    /// opened read-only; it is never repaired.
    pub fn import_live_vault(
        &mut self,
        data_dir: &Path,
        candidate_src: &Path,
    ) -> Result<VaultSnapshot, AppError> {
        let metadata = fs::symlink_metadata(candidate_src)?;
        if !metadata.file_type().is_file() {
            return Err(AppError::Mobile(
                "import source must be a regular vault file".to_string(),
            ));
        }
        if metadata.len() > MAX_VAULT_IMPORT_BYTES {
            return Err(AppError::Mobile(
                "vault file is too large (limit 2 GB)".to_string(),
            ));
        }
        reject_sqlite_sidecars(candidate_src)?;
        reject_wal_mode(candidate_src)?;
        ensure_private_dir(data_dir)?;
        let live = Self::live_vault_path(data_dir);
        let (temp, mut temp_file) = create_private_temp(data_dir, "vault-import")?;
        let copy_result = copy_regular_file(candidate_src, &mut temp_file);
        drop(temp_file);
        if let Err(err) = copy_result {
            let _ = fs::remove_file(&temp);
            return Err(err);
        }
        let prepared = (|| -> Result<(), AppError> {
            reject_wal_mode(&temp)?;
            // Validate read-only so an imported copy is never rewritten or converted
            // before verification (a WAL header or journal must not be normalized here).
            let vault = Vault::open_read_only(&temp)?;
            let verification = vault.verify()?;
            let candidate = OpenVault {
                vault,
                path: temp.to_string_lossy().into_owned(),
                verification,
            };
            let _ = Self::snapshot_of(&candidate)?;
            // Drop the connection before renaming: an SQLite connection kept
            // open on the temporary path degrades to read-only on later writes.
            Ok(())
        })();
        remove_sqlite_sidecars(&temp);
        if let Err(err) = prepared {
            let _ = fs::remove_file(&temp);
            return Err(err);
        }
        remove_sqlite_sidecars(&live);
        if let Err(err) = fs::rename(&temp, &live) {
            let _ = fs::remove_file(&temp);
            return Err(err.into());
        }
        #[cfg(test)]
        if self.fail_reopen_after_rename {
            self.fail_reopen_after_rename = false;
            self.open = None;
            return Err(AppError::Mobile(
                "injected failure while reopening the imported live vault".to_string(),
            ));
        }
        let reopened = (|| -> Result<(OpenVault, VaultSnapshot), AppError> {
            sync_parent_dir(&live)?;
            let vault = Vault::open(&live)?;
            let verification = vault.verify()?;
            let candidate = OpenVault {
                vault,
                path: live.to_string_lossy().into_owned(),
                verification,
            };
            let snapshot = Self::snapshot_of(&candidate)?;
            Ok((candidate, snapshot))
        })();
        match reopened {
            Ok((candidate, snapshot)) => {
                self.open = Some(candidate);
                Ok(snapshot)
            }
            Err(err) => {
                self.open = None;
                Err(err)
            }
        }
    }

    /// Copy the open app-private live vault into `share_dir` for explicit sharing.
    pub fn export_live_vault_copy(
        &mut self,
        data_dir: &Path,
        share_dir: &Path,
    ) -> Result<VaultCopyView, AppError> {
        self.ensure_export_allowed()?;
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        let live = Self::live_vault_path(data_dir);
        if open.path != live.to_string_lossy() {
            return Err(AppError::Mobile(
                "the app-private live vault is not open".to_string(),
            ));
        }
        let vault_id = open.vault.vault_id()?;
        let prefix: String = vault_id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect();
        let prefix = if prefix.is_empty() {
            "vault".to_string()
        } else {
            prefix
        };
        let filename = format!("tenant-evidence-vault-{prefix}.sqlite3");
        ensure_private_dir(share_dir)?;
        let target = share_dir.join(&filename);
        let (temp, mut temp_file) = create_private_temp(share_dir, "vault-copy")?;
        let copy_result = copy_regular_file(&live, &mut temp_file);
        drop(temp_file);
        let result = copy_result.and_then(|copied| {
            let validated = (|| -> Result<(), AppError> {
                reject_wal_mode(&temp)?;
                let vault = Vault::open_read_only(&temp)?;
                let report = vault.verify()?;
                if !report.ok {
                    return Err(AppError::Mobile(
                        "exported vault copy failed verification".to_string(),
                    ));
                }
                Ok(())
            })();
            remove_sqlite_sidecars(&temp);
            validated?;
            fs::rename(&temp, &target)?;
            sync_parent_dir(&target)?;
            Ok(copied)
        });
        let byte_len = match result {
            Ok(len) => len,
            Err(err) => {
                let _ = fs::remove_file(&temp);
                return Err(err);
            }
        };
        Ok(VaultCopyView {
            path: target.to_string_lossy().into_owned(),
            filename,
            byte_len,
        })
    }

    /// Export a verified evidence pack and wrap it in a stored ZIP under `share_dir` for
    /// the Android share sheet. The live vault file is never shared or modified.
    pub fn export_evidence_pack_share(
        &mut self,
        export_date: &str,
        work_root: &Path,
        share_dir: &Path,
        now_ms: i64,
    ) -> Result<ShareExportView, AppError> {
        self.ensure_export_allowed()?;
        tenant_evidence_evidence::validate_export_date(export_date)?;
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        ensure_private_dir(work_root)?;
        ensure_private_dir(share_dir)?;
        let pid = std::process::id();
        let mut staging = None;
        for attempt in 0..1_000u32 {
            let candidate = work_root.join(format!(".share-export-{pid}-{now_ms}-{attempt}"));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    staging = Some(candidate);
                    break;
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err.into()),
            }
        }
        let staging = staging.ok_or_else(|| {
            AppError::Config("could not create an export staging directory".to_string())
        })?;
        let result = (|| -> Result<ShareExportView, AppError> {
            let summary = tenant_evidence_evidence::write_pack(&open.vault, export_date, &staging)?;
            let archive_filename = format!(
                "{}.zip",
                tenant_evidence_evidence::pack_dir_name(export_date)
            );
            let archive_path = share_dir.join(&archive_filename);
            // Zip the staging parent so the archive keeps the `evidence-pack-<date>/`
            // folder and extracts to a directory that `verify-pack` accepts directly.
            zip_directory(&staging, &archive_path)?;
            Ok(ShareExportView {
                archive_path: archive_path.to_string_lossy().into_owned(),
                archive_filename,
                export_date: summary.export_date,
                entry_count: summary.entry_count,
                media_count: summary.media_count,
                chain_head: summary.chain_head,
                manifest_sha256: summary.manifest_sha256,
            })
        })();
        let _ = fs::remove_dir_all(&staging);
        result
    }

    pub fn ensure_export_allowed(&mut self) -> Result<(), AppError> {
        self.require_writable()
    }

    pub fn export_evidence_pack(
        &mut self,
        export_date: &str,
        parent_dir: &str,
    ) -> Result<ExportSummaryView, AppError> {
        self.ensure_export_allowed()?;
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        let summary =
            tenant_evidence_evidence::write_pack(&open.vault, export_date, Path::new(parent_dir))?;
        Ok(summary.into())
    }

    pub fn append_entry(
        &mut self,
        input: NewEntryInput,
        now_ms: i64,
    ) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        if input.media_paths.len() > MAX_MEDIA_PATHS {
            return Err(AppError::InvalidMedia(format!(
                "too many media paths (limit {MAX_MEDIA_PATHS})"
            )));
        }
        let kind = EntryKind::parse(&input.kind)
            .ok_or_else(|| VaultError::Validation(format!("unknown entry kind: {}", input.kind)))?;
        let mut media = Vec::with_capacity(input.media_paths.len());
        for path in &input.media_paths {
            media.push(read_media_file(path)?);
        }
        let new = NewEntry {
            kind,
            room_id: input.room_id,
            title: input.title,
            body: input.body,
            occurred_at: input.occurred_at,
            recorded_at: now_ms,
            supersedes_id: input.supersedes_id,
            media,
        };
        {
            let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
            open.vault.append_entry(new)?;
        }
        self.verify_after_commit()?;
        self.snapshot()
    }

    pub fn get_media(&self, sha256_hex: &str) -> Result<MediaData, AppError> {
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        let sha = from_hex_32(sha256_hex).ok_or(VaultError::InvalidHex)?;
        let bytes = open.vault.get_media(&sha)?;
        if bytes.len() as u64 > MAX_MEDIA_BYTES {
            return Err(AppError::InvalidMedia(
                "stored media is too large to preview".into(),
            ));
        }
        let mime = detect_image_mime(&bytes).unwrap_or("application/octet-stream");
        Ok(MediaData {
            sha256: to_hex(&sha),
            mime: mime.to_string(),
            byte_len: bytes.len() as u64,
            data_url: data_url(mime, &bytes),
        })
    }

    pub fn inspect_media(&self, paths: &[String]) -> Result<Vec<MediaDraft>, AppError> {
        if paths.len() > MAX_MEDIA_PATHS {
            return Err(AppError::InvalidMedia(format!(
                "too many media paths (limit {MAX_MEDIA_PATHS})"
            )));
        }
        paths.iter().map(|path| inspect_media_file(path)).collect()
    }

    pub fn search_entries(&self, query: &str) -> Result<Vec<EntryView>, AppError> {
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
        let entries = open.vault.search_entries(query)?;
        Ok(entries.into_iter().map(EntryView::from_entry).collect())
    }

    fn finish_mutation(&mut self) -> Result<VaultSnapshot, AppError> {
        self.verify_after_commit()?;
        self.snapshot()
    }

    pub fn create_reminder(
        &mut self,
        title: &str,
        due_at: i64,
        entry_id: Option<&str>,
    ) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.create_reminder(title, due_at, entry_id)?;
        self.finish_mutation()
    }

    pub fn update_reminder(
        &mut self,
        id: &str,
        title: &str,
        due_at: i64,
        entry_id: Option<&str>,
    ) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.update_reminder(id, title, due_at, entry_id)?;
        self.finish_mutation()
    }

    pub fn complete_reminder(
        &mut self,
        id: &str,
        completed_at: i64,
    ) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.complete_reminder(id, completed_at)?;
        self.finish_mutation()
    }

    pub fn delete_reminder(&mut self, id: &str) -> Result<VaultSnapshot, AppError> {
        self.require_writable()?;
        let open = self.open.as_mut().ok_or(AppError::NoVaultOpen)?;
        open.vault.delete_reminder(id)?;
        self.finish_mutation()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tenant_evidence_core::{EntryKind, NewEntry, VaultError};

    fn temp_vault_path() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        (dir, path.to_string_lossy().into_owned())
    }

    fn is_uuid_like(s: &str) -> bool {
        s.len() == 36
            && [8, 13, 18, 23].iter().all(|&i| s.as_bytes()[i] == b'-')
            && s.bytes()
                .enumerate()
                .all(|(i, b)| [8, 13, 18, 23].contains(&i) || b.is_ascii_hexdigit())
    }

    fn new_entry(title: &str) -> NewEntry {
        NewEntry {
            kind: EntryKind::Condition,
            room_id: None,
            title: title.to_string(),
            body: "Kitchen tap drips".to_string(),
            occurred_at: None,
            recorded_at: 2_000,
            supersedes_id: None,
            media: Vec::new(),
        }
    }

    #[test]
    fn create_and_open_round_trip_metadata_and_rooms() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        assert!(matches!(session.snapshot(), Err(AppError::NoVaultOpen)));

        let snapshot = session.create_vault(&path, 1_000).unwrap();
        assert_eq!(snapshot.info.path, path);
        assert_eq!(snapshot.info.created_at, 1_000);
        assert_eq!(snapshot.info.entry_count, 0);
        assert_eq!(snapshot.info.chain_head, "0".repeat(64));
        assert!(!snapshot.info.read_only);
        assert!(snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.entries_checked, 0);
        assert_eq!(snapshot.info.verification.media_checked, 0);
        assert_eq!(snapshot.info.verification.chain_head, "0".repeat(64));
        assert_eq!(snapshot.info.verification.failure_seq, None);
        assert_eq!(snapshot.info.verification.failure_reason, None);
        assert!(is_uuid_like(&snapshot.info.vault_id));
        assert!(snapshot.rooms.is_empty());
        assert!(snapshot.entries.is_empty());
        assert!(snapshot.entries_error.is_none());
        assert!(snapshot.reminders.is_empty());
        let vault_id = snapshot.info.vault_id.clone();

        let snapshot = session.add_room("Kitchen").unwrap();
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].name, "Kitchen");
        assert_eq!(snapshot.rooms[0].sort_order, 0);
        let kitchen_id = snapshot.rooms[0].id.clone();
        let snapshot = session.add_room("Bathroom").unwrap();
        assert_eq!(snapshot.rooms.len(), 2);
        assert_eq!(snapshot.rooms[1].name, "Bathroom");
        assert_eq!(snapshot.rooms[1].sort_order, 1);

        let snapshot = session.rename_room(&kitchen_id, "Kitchenette").unwrap();
        assert_eq!(snapshot.rooms[0].id, kitchen_id);
        assert_eq!(snapshot.rooms[0].name, "Kitchenette");
        let bathroom_id = snapshot.rooms[1].id.clone();
        let snapshot = session.delete_room(&bathroom_id).unwrap();
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].id, kitchen_id);

        assert!(matches!(
            session.add_room("Kitchenette"),
            Err(AppError::Vault(VaultError::Validation(_)))
        ));
        assert!(matches!(
            session.add_room("   "),
            Err(AppError::Vault(VaultError::Validation(_)))
        ));
        assert!(matches!(
            session.rename_room("missing", "X"),
            Err(AppError::Vault(VaultError::RoomNotFound(id))) if id == "missing"
        ));
        assert!(matches!(
            session.delete_room("missing"),
            Err(AppError::Vault(VaultError::RoomNotFound(id))) if id == "missing"
        ));
        let snapshot = session.add_room("Hall").unwrap();
        let hall_id = snapshot.rooms[1].id.clone();
        assert!(matches!(
            session.rename_room(&hall_id, "Kitchenette"),
            Err(AppError::Vault(VaultError::Validation(_)))
        ));

        drop(session);
        let mut reopened = Session::new();
        let snapshot = reopened.open_vault(&path).unwrap();
        assert_eq!(snapshot.info.vault_id, vault_id);
        assert_eq!(snapshot.info.created_at, 1_000);
        assert_eq!(snapshot.rooms.len(), 2);
        assert_eq!(snapshot.rooms[0].id, kitchen_id);
        assert_eq!(snapshot.rooms[0].name, "Kitchenette");
        assert_eq!(snapshot.rooms[1].id, hall_id);
        assert_eq!(snapshot.rooms[1].name, "Hall");
        assert!(!snapshot.info.read_only);
        assert!(snapshot.info.verification.ok);
    }

    #[test]
    fn open_missing_path_errors_without_creating_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.sqlite3");
        let path_str = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        match session.open_vault(&path_str) {
            Err(AppError::Vault(VaultError::Io(err))) => {
                assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
            }
            other => panic!("expected Io NotFound, got {other:?}"),
        }
        assert!(!path.exists());
        assert!(matches!(session.snapshot(), Err(AppError::NoVaultOpen)));
    }

    #[test]
    fn create_refuses_existing_vault_without_overwriting() {
        let (_dir, path) = temp_vault_path();
        let mut first = Session::new();
        first.create_vault(&path, 1_000).unwrap();
        let snapshot = first.add_room("Kitchen").unwrap();
        let room_id = snapshot.rooms[0].id.clone();
        let mut second = Session::new();
        assert!(matches!(
            second.create_vault(&path, 2_000),
            Err(AppError::Vault(VaultError::AlreadyExists))
        ));
        drop(first);
        let mut reopened = Session::new();
        let snapshot = reopened.open_vault(&path).unwrap();
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].id, room_id);
        assert_eq!(snapshot.info.created_at, 1_000);
    }

    #[test]
    fn open_rejects_unsupported_schema() {
        let (_dir, path) = temp_vault_path();
        {
            let _vault = Vault::create(Path::new(&path), 1_000).unwrap();
        }
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute("UPDATE meta SET value='99' WHERE key='schema_version'", [])
            .unwrap();
        drop(conn);
        let mut session = Session::new();
        assert!(matches!(
            session.open_vault(&path),
            Err(AppError::Vault(VaultError::UnsupportedSchema(v))) if v == "99"
        ));
        assert!(matches!(session.snapshot(), Err(AppError::NoVaultOpen)));
    }

    #[test]
    fn external_tamper_is_caught_on_next_mutation_and_blocks_writes() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        session.add_room("Kitchen").unwrap();
        let tampered_head = "f".repeat(64);
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute(
                "UPDATE meta SET value=?1 WHERE key='chain_head'",
                rusqlite::params![tampered_head],
            )
            .unwrap();
        }
        match session.add_room("Bathroom") {
            Err(AppError::ReadOnly { seq, reason }) => {
                assert_eq!(seq, 0);
                assert!(reason.contains("chain head"), "reason: {reason}");
            }
            other => panic!("expected ReadOnly, got {other:?}"),
        }
        let snapshot = session.snapshot().unwrap();
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(0));
        let reason = snapshot.info.verification.failure_reason.clone().unwrap();
        assert!(reason.contains("chain head"), "reason: {reason}");
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].name, "Kitchen");
        assert!(snapshot.entries.is_empty());

        let snapshot = session.verify_vault().unwrap();
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(0));
        assert!(snapshot
            .info
            .verification
            .failure_reason
            .unwrap()
            .contains("chain head"));
        let head: String = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("SELECT value FROM meta WHERE key='chain_head'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(head, tampered_head);

        let kitchen_id = snapshot.rooms[0].id.clone();
        assert!(matches!(
            session.rename_room(&kitchen_id, "X"),
            Err(AppError::ReadOnly { .. })
        ));
        assert!(matches!(
            session.delete_room(&kitchen_id),
            Err(AppError::ReadOnly { .. })
        ));
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].name, "Kitchen");
    }

    #[test]
    fn malformed_payload_does_not_break_snapshot_and_reports_read_only() {
        let (_dir, path) = temp_vault_path();
        {
            let mut vault = Vault::create(Path::new(&path), 1_000).unwrap();
            vault.append_entry(new_entry("Leaking tap")).unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("UPDATE entries SET payload_json='not json' WHERE seq=1", [])
                .unwrap();
        }
        let mut session = Session::new();
        let snapshot = session.open_vault(&path).unwrap();
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(1));
        let reason = snapshot.info.verification.failure_reason.clone().unwrap();
        assert!(
            reason.to_lowercase().contains("canonical"),
            "reason: {reason}"
        );
        assert!(snapshot.entries.is_empty());
        assert!(snapshot.entries_error.is_some());
        assert_eq!(snapshot.info.entry_count, 1);
    }

    #[test]
    fn malformed_entry_columns_open_read_only_without_verification_error() {
        let (_dir, path) = temp_vault_path();
        {
            let mut vault = Vault::create(Path::new(&path), 1_000).unwrap();
            vault.append_entry(new_entry("Leaking tap")).unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("UPDATE entries SET payload_json=X'FF' WHERE seq=1", [])
                .unwrap();
        }
        let mut session = Session::new();
        let snapshot = session.open_vault(&path).unwrap();
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(1));
        assert!(snapshot
            .info
            .verification
            .failure_reason
            .as_deref()
            .unwrap()
            .contains("payload_json"));
        assert_eq!(snapshot.info.entry_count, 1);
        assert!(snapshot.entries_error.is_some());

        let (_dir2, path2) = temp_vault_path();
        {
            let mut vault = Vault::create(Path::new(&path2), 1_000).unwrap();
            vault.append_entry(new_entry("Payload title")).unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&path2).unwrap();
            conn.execute("UPDATE entries SET title=123 WHERE seq=1", [])
                .unwrap();
        }
        let mut session = Session::new();
        let snapshot = session.open_vault(&path2).unwrap();
        assert!(snapshot.info.read_only);
        assert_eq!(snapshot.info.verification.failure_seq, Some(1));
        assert!(snapshot
            .info
            .verification
            .failure_reason
            .as_deref()
            .unwrap()
            .contains("title"));
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].title, "Payload title");
        assert!(snapshot.entries_error.is_none());
        assert!(matches!(
            session.add_room("Hall"),
            Err(AppError::ReadOnly { seq: 1, .. })
        ));
    }

    #[test]
    fn post_commit_verification_error_marks_session_read_only() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TRIGGER corrupt_head AFTER UPDATE OF value ON meta
                 WHEN NEW.key='chain_head'
                 BEGIN UPDATE meta SET value=X'FF' WHERE key='chain_head'; END;",
            )
            .unwrap();
        }
        let snapshot = session
            .append_entry(
                input("note", "Committed before verify error", vec![]),
                2_000,
            )
            .unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.info.entry_count, 1);
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(0));
        let reason = snapshot.info.verification.failure_reason.clone().unwrap();
        assert!(
            reason.contains("changes were saved") && reason.contains("could not be completed"),
            "reason: {reason}"
        );
        assert!(matches!(
            session.add_room("Hall"),
            Err(AppError::ReadOnly { .. })
        ));
        let snapshot = session.verify_vault().unwrap();
        assert!(snapshot.info.read_only);
        assert_eq!(snapshot.info.entry_count, 1);
    }

    #[test]
    fn close_clears_session() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        session.close_vault();
        assert!(matches!(session.snapshot(), Err(AppError::NoVaultOpen)));
        assert!(matches!(session.verify_vault(), Err(AppError::NoVaultOpen)));
        let snapshot = session.open_vault(&path).unwrap();
        assert!(!snapshot.info.read_only);
    }

    #[test]
    fn failed_open_or_create_keeps_current_vault_open() {
        let (_dir, path) = temp_vault_path();
        let dir = tempfile::tempdir().unwrap();
        let other_existing = dir.path().join("other.sqlite3");
        {
            let _v = Vault::create(&other_existing, 5_000).unwrap();
        }
        let missing = dir
            .path()
            .join("missing.sqlite3")
            .to_string_lossy()
            .into_owned();
        let other_str = other_existing.to_string_lossy().into_owned();
        let mut session = Session::new();
        let original = session.create_vault(&path, 1_000).unwrap();
        session.add_room("Kitchen").unwrap();
        assert!(matches!(
            session.open_vault(&missing),
            Err(AppError::Vault(VaultError::Io(_)))
        ));
        assert!(matches!(
            session.create_vault(&other_str, 9_000),
            Err(AppError::Vault(VaultError::AlreadyExists))
        ));
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.info.vault_id, original.info.vault_id);
        assert_eq!(snapshot.info.path, path);
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].name, "Kitchen");

        let corrupt = dir.path().join("corrupt-rooms.sqlite3");
        {
            let mut vault = Vault::create(&corrupt, 5_000).unwrap();
            vault.add_room("Bathroom").unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&corrupt).unwrap();
            conn.execute("UPDATE rooms SET sort_order='bad'", [])
                .unwrap();
        }
        let corrupt_str = corrupt.to_string_lossy().into_owned();
        assert!(session.open_vault(&corrupt_str).is_err());
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.info.vault_id, original.info.vault_id);
        assert_eq!(snapshot.info.path, path);
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].name, "Kitchen");

        let corrupt_meta = dir.path().join("corrupt-meta.sqlite3");
        {
            let _vault = Vault::create(&corrupt_meta, 6_000).unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&corrupt_meta).unwrap();
            conn.execute("UPDATE meta SET value=X'FF' WHERE key='chain_head'", [])
                .unwrap();
        }
        let corrupt_meta_str = corrupt_meta.to_string_lossy().into_owned();
        assert!(matches!(
            session.open_vault(&corrupt_meta_str),
            Err(AppError::Vault(VaultError::CorruptVault(_)))
        ));
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.info.vault_id, original.info.vault_id);
        assert_eq!(snapshot.info.path, path);
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].name, "Kitchen");
    }

    const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    const JPEG_SHA: &str = "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184";

    fn write_file(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> String {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn input(kind: &str, title: &str, media_paths: Vec<String>) -> NewEntryInput {
        NewEntryInput {
            kind: kind.to_string(),
            room_id: None,
            title: title.to_string(),
            body: "Wall café".to_string(),
            occurred_at: None,
            supersedes_id: None,
            media_paths,
        }
    }

    fn decode_data_url(url: &str) -> (String, Vec<u8>) {
        use base64::Engine as _;
        let rest = url.strip_prefix("data:").unwrap();
        let (meta, payload) = rest.split_once(',').unwrap();
        let mime = meta.strip_suffix(";base64").unwrap().to_string();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .unwrap();
        (mime, bytes)
    }

    #[test]
    fn append_entry_stores_media_and_payload_derived_view() {
        let (_dir, path) = temp_vault_path();
        let media_dir = tempfile::tempdir().unwrap();
        let photo = write_file(&media_dir, "photo.jpg", &JPEG_BYTES);
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session.add_room("Kitchen").unwrap();
        let room_id = snapshot.rooms[0].id.clone();
        let title = "Move-in \"A\"\n😀";
        let body = "Wall café";
        let occurred = 1_700_000_000_000;
        let now = 1_700_000_010_000;
        let snapshot = session
            .append_entry(
                NewEntryInput {
                    kind: "condition".into(),
                    room_id: Some(room_id.clone()),
                    title: title.into(),
                    body: body.into(),
                    occurred_at: Some(occurred),
                    supersedes_id: None,
                    media_paths: vec![photo.clone()],
                },
                now,
            )
            .unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.info.entry_count, 1);
        let entry = &snapshot.entries[0];
        assert_eq!(entry.seq, 1);
        assert_eq!(entry.kind, "condition");
        assert_eq!(entry.title, title);
        assert_eq!(entry.body, body);
        assert_eq!(entry.occurred_at, Some(occurred));
        assert_eq!(entry.recorded_at, now);
        assert_eq!(entry.room.as_deref(), Some("Kitchen"));
        assert_eq!(entry.room_id.as_deref(), Some(room_id.as_str()));
        assert_eq!(entry.supersedes_id, None);
        assert_eq!(entry.prev_hash, "0".repeat(64));
        assert_eq!(entry.entry_hash.len(), 64);
        assert!(entry.entry_hash.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(entry.media.len(), 1);
        let media = &entry.media[0];
        assert_eq!(media.filename.as_deref(), Some("photo.jpg"));
        assert_eq!(media.mime, "image/jpeg");
        assert_eq!(media.byte_len, 7);
        assert_eq!(media.sha256, JPEG_SHA);
        assert_eq!(media.exif_captured_at, None);
        assert_eq!(snapshot.info.chain_head, entry.entry_hash);
        assert!(snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.entries_checked, 1);
        assert_eq!(snapshot.info.verification.media_checked, 1);
        assert_eq!(snapshot.info.verification.chain_head, entry.entry_hash);
        assert!(snapshot.entries_error.is_none());
    }

    #[test]
    fn append_entry_dedupes_identical_media_and_rejects_bad_input_atomically() {
        let (_dir, path) = temp_vault_path();
        let media_dir = tempfile::tempdir().unwrap();
        let photo = write_file(&media_dir, "photo.jpg", &JPEG_BYTES);
        let bad_file = write_file(&media_dir, "notes.jpg", b"hello");
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session.add_room("Kitchen").unwrap();
        let room_id = snapshot.rooms[0].id.clone();
        session
            .append_entry(input("note", "First", vec![photo.clone()]), 2_000)
            .unwrap();
        let snapshot = session
            .append_entry(input("note", "Second", vec![photo.clone()]), 3_000)
            .unwrap();
        assert_eq!(snapshot.entries.len(), 2);
        assert_eq!(
            snapshot.entries[0].media[0].sha256,
            snapshot.entries[1].media[0].sha256
        );
        let baseline = session.snapshot().unwrap();
        let sha = baseline.entries[0].media[0].sha256.clone();

        let cases = vec![
            input("note", "   ", vec![]),
            input("bogus", "Unknown kind", vec![]),
            NewEntryInput {
                kind: "note".into(),
                room_id: Some("missing".into()),
                title: "Missing room".into(),
                body: String::new(),
                occurred_at: None,
                supersedes_id: None,
                media_paths: vec![],
            },
            NewEntryInput {
                kind: "note".into(),
                room_id: Some(room_id.clone()),
                title: "Missing superseded".into(),
                body: String::new(),
                occurred_at: None,
                supersedes_id: Some("missing".into()),
                media_paths: vec![],
            },
            input("note", "Bad media", vec![bad_file.clone()]),
            input(
                "note",
                "Missing media",
                vec!["/nonexistent/photo.jpg".into()],
            ),
        ];
        for (index, case) in cases.into_iter().enumerate() {
            let result = session.append_entry(case, 4_000);
            assert!(result.is_err(), "case {index} unexpectedly succeeded");
            match index {
                0 => assert!(matches!(
                    result,
                    Err(AppError::Vault(VaultError::Validation(_)))
                )),
                1 => match result {
                    Err(AppError::Vault(VaultError::Validation(msg))) => {
                        assert!(msg.contains("unknown entry kind"), "msg: {msg}");
                    }
                    other => panic!("expected unknown kind Validation, got {other:?}"),
                },
                2 => assert!(matches!(
                    result,
                    Err(AppError::Vault(VaultError::RoomNotFound(_)))
                )),
                3 => assert!(matches!(
                    result,
                    Err(AppError::Vault(VaultError::SupersedesNotFound(_)))
                )),
                4 => match result {
                    Err(AppError::InvalidMedia(msg)) => {
                        assert!(msg.contains(&bad_file), "msg: {msg}");
                    }
                    other => panic!("expected InvalidMedia, got {other:?}"),
                },
                _ => assert!(matches!(result, Err(AppError::Io(_)))),
            }
            assert_eq!(session.snapshot().unwrap(), baseline, "case {index}");
        }

        assert!(matches!(
            session.get_media("not-hex"),
            Err(AppError::Vault(VaultError::InvalidHex))
        ));
        let missing_sha = "0".repeat(64);
        assert!(matches!(
            session.get_media(&missing_sha),
            Err(AppError::Vault(VaultError::MediaNotFound(_)))
        ));
        let data = session.get_media(&sha).unwrap();
        assert_eq!(data.sha256, sha);
        assert_eq!(data.mime, "image/jpeg");
        assert_eq!(data.byte_len, 7);
        let (mime, decoded) = decode_data_url(&data.data_url);
        assert_eq!(mime, "image/jpeg");
        assert_eq!(decoded, JPEG_BYTES);
        assert!(matches!(
            Session::new().get_media(&sha),
            Err(AppError::NoVaultOpen)
        ));
        let drafts = Session::new().inspect_media(&[photo]).unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].mime, "image/jpeg");
    }

    #[test]
    fn rejects_too_many_media_paths_and_oversize_photos() {
        let (_dir, path) = temp_vault_path();
        let media_dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let too_many: Vec<String> = (0..=crate::media::MAX_MEDIA_PATHS)
            .map(|i| format!("/nonexistent/{i}.jpg"))
            .collect();
        match session.append_entry(input("note", "Too many", too_many.clone()), 2_000) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains("too many"), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }
        match Session::new().inspect_media(&too_many) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains("too many"), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }

        let oversize = media_dir.path().join("huge.jpg");
        let file = std::fs::File::create(&oversize).unwrap();
        file.set_len(crate::media::MAX_MEDIA_BYTES + 1).unwrap();
        drop(file);
        let oversize_str = oversize.to_string_lossy().into_owned();
        match Session::new().inspect_media(std::slice::from_ref(&oversize_str)) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains("too large"), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }
        match session.append_entry(input("note", "Oversize", vec![oversize_str]), 2_000) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains("too large"), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }
        assert_eq!(
            std::fs::metadata(&oversize).unwrap().len(),
            crate::media::MAX_MEDIA_BYTES + 1
        );
        assert_eq!(session.snapshot().unwrap().info.entry_count, 0);
    }

    #[test]
    fn get_media_and_entries_remain_readable_after_verification_failure() {
        let (_dir, path) = temp_vault_path();
        let media_dir = tempfile::tempdir().unwrap();
        let photo = write_file(&media_dir, "photo.jpg", &JPEG_BYTES);
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session
            .append_entry(input("condition", "Original title", vec![photo]), 2_000)
            .unwrap();
        let sha = snapshot.entries[0].media[0].sha256.clone();
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("UPDATE entries SET body='changed' WHERE seq=1", [])
                .unwrap();
        }
        let snapshot = session.verify_vault().unwrap();
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(1));
        assert!(snapshot
            .info
            .verification
            .failure_reason
            .as_deref()
            .unwrap()
            .contains("body"));
        assert!(snapshot.entries_error.is_none());
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].body, "Wall café");
        let data = session.get_media(&sha).unwrap();
        assert_eq!(data.byte_len, 7);
        assert_eq!(decode_data_url(&data.data_url).1, JPEG_BYTES);
        assert!(matches!(
            session.append_entry(input("note", "Blocked", vec![]), 3_000),
            Err(AppError::ReadOnly { seq: 1, .. })
        ));
        assert_eq!(session.snapshot().unwrap().entries.len(), 1);
        let stored_body: String = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("SELECT body FROM entries WHERE seq=1", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored_body, "changed");
    }

    #[test]
    fn errors_have_clear_messages() {
        assert_eq!(AppError::NoVaultOpen.to_string(), "no vault is open");
        let err = AppError::ReadOnly {
            seq: 2,
            reason: "entry hash does not match payload".into(),
        };
        assert_eq!(
            err.to_string(),
            "verification failed at entry 2: entry hash does not match payload; the vault is read-only"
        );
    }

    fn full_input(
        kind: &str,
        room_id: Option<String>,
        title: &str,
        body: &str,
        supersedes_id: Option<String>,
    ) -> NewEntryInput {
        NewEntryInput {
            kind: kind.to_string(),
            room_id,
            title: title.to_string(),
            body: body.to_string(),
            occurred_at: None,
            supersedes_id,
            media_paths: Vec::new(),
        }
    }

    #[test]
    fn search_finds_entries_by_title_body_room_and_handles_blank() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session.add_room("Kitchen").unwrap();
        let kitchen_id = snapshot.rooms[0].id.clone();
        session
            .append_entry(
                full_input(
                    "condition",
                    Some(kitchen_id.clone()),
                    "Leaking tap",
                    "wall sink drips",
                    None,
                ),
                2_000,
            )
            .unwrap();
        session
            .append_entry(
                full_input(
                    "repair_request",
                    None,
                    "Radiator cold",
                    "wall heat pump noisy",
                    None,
                ),
                3_000,
            )
            .unwrap();

        let by_title = session.search_entries("Leaking").unwrap();
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].seq, 1);
        assert_eq!(by_title[0].title, "Leaking tap");
        assert_eq!(by_title[0].room_id.as_deref(), Some(kitchen_id.as_str()));

        let by_body = session.search_entries("noisy").unwrap();
        assert_eq!(by_body.len(), 1);
        assert_eq!(by_body[0].seq, 2);

        let by_room = session.search_entries("Kitchen").unwrap();
        assert_eq!(by_room.len(), 1);
        assert_eq!(by_room[0].seq, 1);

        let ordered = session.search_entries("wall").unwrap();
        assert_eq!(
            ordered.iter().map(|e| e.seq).collect::<Vec<_>>(),
            vec![1, 2]
        );

        assert!(session.search_entries("").unwrap().is_empty());
        assert!(session.search_entries("   ").unwrap().is_empty());
        assert!(session.search_entries("tap (").is_ok());
    }

    #[test]
    fn search_works_when_read_only() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        session
            .append_entry(
                full_input("condition", None, "Kitchen tap", "drips", None),
                2_000,
            )
            .unwrap();
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute(
                "UPDATE meta SET value=?1 WHERE key='chain_head'",
                rusqlite::params!["f".repeat(64)],
            )
            .unwrap();
        }
        let snapshot = session.verify_vault().unwrap();
        assert!(snapshot.info.read_only);
        let found = session.search_entries("Kitchen").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].seq, 1);
        assert_eq!(found[0].title, "Kitchen tap");
    }

    #[test]
    fn reminders_crud_through_session() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session
            .append_entry(
                full_input("condition", None, "Leaking tap", "drips", None),
                2_000,
            )
            .unwrap();
        let entry_id = snapshot.entries[0].id.clone();
        let chain_head = snapshot.info.chain_head.clone();

        let snapshot = session.create_reminder("Second", 2_000, None).unwrap();
        assert_eq!(snapshot.reminders.len(), 1);
        let second_id = snapshot.reminders[0].id.clone();
        let snapshot = session.create_reminder("First", 1_000, None).unwrap();
        assert_eq!(snapshot.reminders.len(), 2);
        assert_eq!(snapshot.reminders[0].title, "First");
        assert_eq!(snapshot.reminders[1].title, "Second");
        let first_id = snapshot.reminders[0].id.clone();

        let unicode_title = "Inspect \"A\"\n😀";
        let snapshot = session
            .update_reminder(&first_id, unicode_title, 5_000, Some(&entry_id))
            .unwrap();
        let updated = snapshot
            .reminders
            .iter()
            .find(|r| r.id == first_id)
            .unwrap();
        assert_eq!(updated.title, unicode_title);
        assert_eq!(updated.due_at, 5_000);
        assert_eq!(updated.entry_id.as_deref(), Some(entry_id.as_str()));
        assert_eq!(updated.completed_at, None);
        assert_eq!(snapshot.reminders[0].id, second_id);

        let snapshot = session.complete_reminder(&first_id, 5_500).unwrap();
        let completed = snapshot
            .reminders
            .iter()
            .find(|r| r.id == first_id)
            .unwrap();
        assert_eq!(completed.completed_at, Some(5_500));

        assert!(matches!(
            session.create_reminder("   ", 100, None),
            Err(AppError::Vault(VaultError::Validation(_)))
        ));
        assert!(matches!(
            session.update_reminder(&first_id, "  ", 100, None),
            Err(AppError::Vault(VaultError::Validation(_)))
        ));
        assert!(matches!(
            session.create_reminder("Missing link", 100, Some("missing")),
            Err(AppError::Vault(VaultError::EntryNotFound(id))) if id == "missing"
        ));
        assert!(matches!(
            session.update_reminder("missing", "Updated", 100, None),
            Err(AppError::Vault(VaultError::EntryNotFound(id))) if id == "missing"
        ));
        assert!(matches!(
            session.complete_reminder("missing", 100),
            Err(AppError::Vault(VaultError::EntryNotFound(id))) if id == "missing"
        ));
        assert!(matches!(
            session.delete_reminder("missing"),
            Err(AppError::Vault(VaultError::EntryNotFound(id))) if id == "missing"
        ));
        assert_eq!(session.snapshot().unwrap().reminders.len(), 2);

        let snapshot = session.delete_reminder(&second_id).unwrap();
        assert_eq!(snapshot.reminders.len(), 1);
        assert_eq!(snapshot.reminders[0].id, first_id);
        assert_eq!(snapshot.info.chain_head, chain_head);
        assert_eq!(snapshot.info.entry_count, 1);
        assert!(snapshot.info.verification.ok);
    }

    #[test]
    fn reminders_blocked_when_read_only() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session
            .append_entry(
                full_input("condition", None, "Leaking tap", "drips", None),
                2_000,
            )
            .unwrap();
        let entry_id = snapshot.entries[0].id.clone();
        let snapshot = session
            .create_reminder("Existing", 1_000, Some(&entry_id))
            .unwrap();
        let reminder_id = snapshot.reminders[0].id.clone();
        let baseline_reminders = snapshot.reminders.clone();
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute(
                "UPDATE meta SET value=?1 WHERE key='chain_head'",
                rusqlite::params!["f".repeat(64)],
            )
            .unwrap();
        }
        assert!(matches!(
            session.create_reminder("New", 2_000, None),
            Err(AppError::ReadOnly { .. })
        ));
        assert!(matches!(
            session.update_reminder(&reminder_id, "Changed", 3_000, None),
            Err(AppError::ReadOnly { .. })
        ));
        assert!(matches!(
            session.complete_reminder(&reminder_id, 4_000),
            Err(AppError::ReadOnly { .. })
        ));
        assert!(matches!(
            session.delete_reminder(&reminder_id),
            Err(AppError::ReadOnly { .. })
        ));
        let snapshot = session.snapshot().unwrap();
        assert!(snapshot.info.read_only);
        assert_eq!(snapshot.reminders, baseline_reminders);
    }

    #[test]
    fn ensure_export_allowed_reflects_verification() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        assert!(session.ensure_export_allowed().is_ok());
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute(
                "UPDATE meta SET value=?1 WHERE key='chain_head'",
                rusqlite::params!["f".repeat(64)],
            )
            .unwrap();
        }
        assert!(matches!(
            session.ensure_export_allowed(),
            Err(AppError::ReadOnly { seq: 0, .. })
        ));
        assert!(session.snapshot().unwrap().info.read_only);
    }

    #[test]
    fn every_command_without_vault_returns_no_vault_open() {
        let mut session = Session::new();
        assert!(matches!(
            session.append_entry(input("note", "X", vec![]), 1),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.search_entries("x"),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.create_reminder("t", 1, None),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.update_reminder("id", "t", 1, None),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.complete_reminder("id", 1),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.delete_reminder("id"),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.add_room("Kitchen"),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.rename_room("r", "x"),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(
            session.delete_room("r"),
            Err(AppError::NoVaultOpen)
        ));
        assert!(matches!(session.verify_vault(), Err(AppError::NoVaultOpen)));
        assert!(matches!(
            session.ensure_export_allowed(),
            Err(AppError::NoVaultOpen)
        ));
        session.close_vault();
        assert!(session.inspect_media(&[]).unwrap().is_empty());
    }

    #[test]
    fn export_evidence_pack_creates_pack_and_verifies() {
        let (_dir, path) = temp_vault_path();
        let media_dir = tempfile::tempdir().unwrap();
        let photo = write_file(&media_dir, "photo.jpg", &JPEG_BYTES);
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        let snapshot = session
            .append_entry(input("condition", "Leaking tap", vec![photo]), 2_000)
            .unwrap();
        let chain_head = snapshot.info.chain_head.clone();
        assert_eq!(snapshot.entries[0].media[0].sha256, JPEG_SHA);

        let parent_a = tempfile::tempdir().unwrap();
        let parent_b = tempfile::tempdir().unwrap();
        let first = session
            .export_evidence_pack("2026-12-25", &parent_a.path().to_string_lossy())
            .unwrap();
        assert!(first.path.ends_with("evidence-pack-2026-12-25"));
        assert_eq!(first.export_date, "2026-12-25");
        assert_eq!(first.entry_count, 1);
        assert_eq!(first.media_count, 1);
        assert_eq!(first.chain_head, chain_head);
        assert_eq!(first.manifest_sha256.len(), 64);
        let first_path = std::path::Path::new(&first.path);
        assert!(first_path.join("manifest.json").is_file());
        assert!(first_path.join("evidence-pack.pdf").is_file());
        assert_eq!(
            std::fs::read(first_path.join("media").join(JPEG_SHA)).unwrap(),
            JPEG_BYTES
        );
        assert!(
            tenant_evidence_evidence::verify_pack(first_path)
                .unwrap()
                .ok
        );

        let after = session.snapshot().unwrap();
        assert_eq!(after.info.chain_head, chain_head);
        assert!(!after.info.read_only);
        assert!(after.info.verification.ok);

        let second = session
            .export_evidence_pack("2026-12-25", &parent_b.path().to_string_lossy())
            .unwrap();
        let second_path = std::path::Path::new(&second.path);
        assert_eq!(
            std::fs::read(first_path.join("manifest.json")).unwrap(),
            std::fs::read(second_path.join("manifest.json")).unwrap()
        );
        assert_eq!(
            std::fs::read(first_path.join("evidence-pack.pdf")).unwrap(),
            std::fs::read(second_path.join("evidence-pack.pdf")).unwrap()
        );
        assert_eq!(first.manifest_sha256, second.manifest_sha256);
    }

    #[test]
    fn export_evidence_pack_blocks_read_only_invalid_date_and_existing_target() {
        let (_dir, path) = temp_vault_path();
        let mut session = Session::new();
        session.create_vault(&path, 1_000).unwrap();
        session
            .append_entry(input("note", "Leaking tap", vec![]), 2_000)
            .unwrap();
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("UPDATE entries SET title='Tampered' WHERE seq=1", [])
                .unwrap();
        }
        let blocked_parent = tempfile::tempdir().unwrap();
        let blocked_parent_str = blocked_parent.path().to_string_lossy().into_owned();
        assert!(matches!(
            session.export_evidence_pack("2026-12-25", &blocked_parent_str),
            Err(AppError::ReadOnly { seq: 1, .. })
        ));
        assert!(!blocked_parent
            .path()
            .join("evidence-pack-2026-12-25")
            .exists());

        let (_dir2, path2) = temp_vault_path();
        let mut clean = Session::new();
        clean.create_vault(&path2, 1_000).unwrap();
        let parent = tempfile::tempdir().unwrap();
        let parent_str = parent.path().to_string_lossy().into_owned();
        assert!(matches!(
            clean.export_evidence_pack("2026-02-29", &parent_str),
            Err(AppError::Export(
                tenant_evidence_evidence::EvidenceError::InvalidExportDate(_)
            ))
        ));
        assert!(!parent.path().join("evidence-pack-2026-02-29").exists());

        let target = parent.path().join("evidence-pack-2026-12-25");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("marker.txt"), b"keep").unwrap();
        assert!(matches!(
            clean.export_evidence_pack("2026-12-25", &parent_str),
            Err(AppError::Export(
                tenant_evidence_evidence::EvidenceError::ExportExists(_)
            ))
        ));
        assert_eq!(std::fs::read(target.join("marker.txt")).unwrap(), b"keep");

        let missing_parent = parent.path().join("does-not-exist");
        let missing_str = missing_parent.to_string_lossy().into_owned();
        assert!(matches!(
            clean.export_evidence_pack("2026-12-25", &missing_str),
            Err(AppError::Export(
                tenant_evidence_evidence::EvidenceError::NotADirectory(_)
            ))
        ));

        assert!(matches!(
            Session::new().export_evidence_pack("2026-12-25", &parent.path().to_string_lossy()),
            Err(AppError::NoVaultOpen)
        ));
    }

    fn extract_stored_zip(bytes: &[u8], out: &Path) {
        let eocd = (0..=bytes.len() - 22)
            .rev()
            .find(|&pos| u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) == 0x0605_4b50)
            .expect("EOCD");
        let total = u16::from_le_bytes(bytes[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
        let mut pos = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        for _ in 0..total {
            assert_eq!(
                u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()),
                0x0201_4b50
            );
            let size = u32::from_le_bytes(bytes[pos + 20..pos + 24].try_into().unwrap()) as usize;
            let name_len =
                u16::from_le_bytes(bytes[pos + 28..pos + 30].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(bytes[pos + 30..pos + 32].try_into().unwrap()) as usize;
            let comment_len =
                u16::from_le_bytes(bytes[pos + 32..pos + 34].try_into().unwrap()) as usize;
            let local_offset =
                u32::from_le_bytes(bytes[pos + 42..pos + 46].try_into().unwrap()) as usize;
            let name = String::from_utf8(bytes[pos + 46..pos + 46 + name_len].to_vec()).unwrap();
            pos += 46 + name_len + extra_len + comment_len;
            let local = &bytes[local_offset..];
            let local_name_len = u16::from_le_bytes(local[26..28].try_into().unwrap()) as usize;
            let local_extra_len = u16::from_le_bytes(local[28..30].try_into().unwrap()) as usize;
            let start = 30 + local_name_len + local_extra_len;
            let path = out.join(&name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &local[start..start + size]).unwrap();
        }
    }

    fn assert_no_temp_files(dir: &Path) {
        let leftovers: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
    }

    #[test]
    fn live_vault_create_open_round_trip_and_refuses_existing() {
        let data = tempfile::tempdir().unwrap();
        let live = Session::live_vault_path(data.path());
        assert_eq!(live, data.path().join("vault.sqlite3"));
        let mut session = Session::new();
        let snapshot = session.create_live_vault(data.path(), 1_000).unwrap();
        assert_eq!(snapshot.info.path, live.to_string_lossy());
        assert_eq!(snapshot.info.created_at, 1_000);
        assert_eq!(snapshot.info.entry_count, 0);
        let vault_id = snapshot.info.vault_id.clone();
        let snapshot = session.add_room("Kitchen").unwrap();
        let kitchen = snapshot.rooms[0].id.clone();
        let snapshot = session
            .append_entry(
                NewEntryInput {
                    kind: "condition".into(),
                    room_id: Some(kitchen.clone()),
                    title: "Leaking tap".into(),
                    body: "drips".into(),
                    occurred_at: None,
                    supersedes_id: None,
                    media_paths: vec![],
                },
                2_000,
            )
            .unwrap();
        assert_eq!(snapshot.entries.len(), 1);
        assert!(live.is_file());

        let mut other = Session::new();
        assert!(matches!(
            other.create_live_vault(data.path(), 3_000),
            Err(AppError::Vault(VaultError::AlreadyExists))
        ));
        let snapshot = other.open_live_vault(data.path()).unwrap();
        assert_eq!(snapshot.info.vault_id, vault_id);
        assert_eq!(snapshot.info.path, live.to_string_lossy());
        assert_eq!(snapshot.rooms.len(), 1);
        assert_eq!(snapshot.rooms[0].id, kitchen);
        assert_eq!(snapshot.entries.len(), 1);
        assert!(!snapshot.info.read_only);

        let empty = tempfile::tempdir().unwrap();
        let mut fresh = Session::new();
        match fresh.open_live_vault(empty.path()) {
            Err(AppError::Vault(VaultError::Io(err))) => {
                assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
            }
            other => panic!("expected Io NotFound, got {other:?}"),
        }
        assert!(!Session::live_vault_path(empty.path()).exists());
    }

    #[test]
    fn import_live_vault_replaces_atomically_and_rejects_invalid() {
        let data = tempfile::tempdir().unwrap();
        let live = Session::live_vault_path(data.path());
        let mut session = Session::new();
        session.create_live_vault(data.path(), 1_000).unwrap();
        session.add_room("Kitchen").unwrap();
        let original_id = session.snapshot().unwrap().info.vault_id.clone();
        let original_bytes = std::fs::read(&live).unwrap();

        let incoming = tempfile::tempdir().unwrap();
        let candidate = incoming.path().join("incoming.sqlite3");
        let candidate_id;
        {
            let mut vault = Vault::create(&candidate, 5_000).unwrap();
            candidate_id = vault.vault_id().unwrap();
            vault
                .append_entry(NewEntry {
                    kind: EntryKind::Condition,
                    room_id: None,
                    title: "Imported entry".into(),
                    body: "from desktop".into(),
                    occurred_at: None,
                    recorded_at: 6_000,
                    supersedes_id: None,
                    media: vec![],
                })
                .unwrap();
        }
        let candidate_bytes = std::fs::read(&candidate).unwrap();

        let bad = incoming.path().join("not-a-vault.sqlite3");
        std::fs::write(&bad, b"not a vault").unwrap();
        assert!(session.import_live_vault(data.path(), &bad).is_err());
        assert_eq!(std::fs::read(&live).unwrap(), original_bytes);
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.info.vault_id, original_id);
        assert_eq!(snapshot.rooms.len(), 1);
        assert_no_temp_files(data.path());

        let missing = incoming.path().join("missing.sqlite3");
        assert!(matches!(
            session.import_live_vault(data.path(), &missing),
            Err(AppError::Io(_))
        ));
        assert_eq!(std::fs::read(&live).unwrap(), original_bytes);
        assert_eq!(session.snapshot().unwrap().info.vault_id, original_id);

        assert!(session
            .import_live_vault(data.path(), incoming.path())
            .is_err());
        assert_eq!(std::fs::read(&live).unwrap(), original_bytes);

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&candidate, incoming.path().join("link.sqlite3")).unwrap();
            assert!(session
                .import_live_vault(data.path(), &incoming.path().join("link.sqlite3"))
                .is_err());
            assert_eq!(std::fs::read(&live).unwrap(), original_bytes);
        }

        let snapshot = session.import_live_vault(data.path(), &candidate).unwrap();
        assert_eq!(snapshot.info.vault_id, candidate_id);
        assert_eq!(snapshot.info.path, live.to_string_lossy());
        assert_eq!(snapshot.info.entry_count, 1);
        assert_eq!(snapshot.entries[0].title, "Imported entry");
        assert!(!snapshot.info.read_only);
        assert_eq!(std::fs::read(&live).unwrap(), candidate_bytes);
        assert_no_temp_files(data.path());

        // Regression: the imported live vault must stay writable in the same
        // session. On Android an SQLite connection kept open on the temporary
        // path across the rename degrades to "attempt to write a readonly
        // database", so the live path must be reopened after the rename.
        let snapshot = session
            .append_entry(input("note", "After import", vec![]), 7_000)
            .unwrap();
        assert_eq!(snapshot.info.entry_count, 2);
        assert_eq!(snapshot.entries[1].title, "After import");
        assert!(snapshot.info.verification.ok);
        assert!(!snapshot.info.read_only);
        assert_no_temp_files(data.path());

        // A valid-but-tampered vault imports as-is and opens read-only.
        let tampered = incoming.path().join("tampered.sqlite3");
        std::fs::copy(&candidate, &tampered).unwrap();
        {
            let conn = rusqlite::Connection::open(&tampered).unwrap();
            conn.execute("UPDATE entries SET title='Changed' WHERE seq=1", [])
                .unwrap();
        }
        let tampered_bytes = std::fs::read(&tampered).unwrap();
        let snapshot = session.import_live_vault(data.path(), &tampered).unwrap();
        assert!(snapshot.info.read_only);
        assert!(!snapshot.info.verification.ok);
        assert_eq!(snapshot.info.verification.failure_seq, Some(1));
        assert_eq!(std::fs::read(&live).unwrap(), tampered_bytes);
        assert!(matches!(
            session.add_room("Hall"),
            Err(AppError::ReadOnly { seq: 1, .. })
        ));
        assert_no_temp_files(data.path());
    }

    #[test]
    fn import_live_vault_post_rename_reopen_failure_clears_session_without_losing_live_file() {
        let data = tempfile::tempdir().unwrap();
        let live = Session::live_vault_path(data.path());
        let mut session = Session::new();
        session.create_live_vault(data.path(), 1_000).unwrap();
        let incoming = tempfile::tempdir().unwrap();
        let candidate = incoming.path().join("incoming.sqlite3");
        let candidate_id;
        {
            let mut vault = Vault::create(&candidate, 5_000).unwrap();
            candidate_id = vault.vault_id().unwrap();
            vault.add_room("Imported").unwrap();
        }
        let candidate_bytes = std::fs::read(&candidate).unwrap();

        session.fail_reopen_after_rename = true;
        match session.import_live_vault(data.path(), &candidate) {
            Err(AppError::Mobile(msg)) => assert!(msg.contains("injected"), "msg: {msg}"),
            other => panic!("expected injected reopen failure, got {other:?}"),
        }
        // The live file was atomically replaced, but the stale session must not pretend
        // the old vault is still open.
        assert_eq!(std::fs::read(&live).unwrap(), candidate_bytes);
        assert!(matches!(session.snapshot(), Err(AppError::NoVaultOpen)));
        assert!(matches!(session.verify_vault(), Err(AppError::NoVaultOpen)));
        assert!(matches!(
            session.export_live_vault_copy(data.path(), &incoming.path().join("share")),
            Err(AppError::NoVaultOpen)
        ));
        assert_no_temp_files(data.path());

        // The recovered live vault can be opened normally afterwards.
        let snapshot = session.open_live_vault(data.path()).unwrap();
        assert_eq!(snapshot.info.vault_id, candidate_id);
        assert_eq!(snapshot.rooms[0].name, "Imported");
        assert!(!snapshot.info.read_only);
    }

    #[test]
    fn import_live_vault_rejects_wal_sidecars_and_unsupported_schema_without_touching_data() {
        let data = tempfile::tempdir().unwrap();
        let live = Session::live_vault_path(data.path());
        let mut session = Session::new();
        session.create_live_vault(data.path(), 1_000).unwrap();
        let original_bytes = std::fs::read(&live).unwrap();
        let incoming = tempfile::tempdir().unwrap();

        // WAL-mode candidate: valid vault, header says WAL; must be rejected as-is.
        let wal = incoming.path().join("wal.sqlite3");
        {
            let _vault = Vault::create(&wal, 5_000).unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&wal).unwrap();
            let mode: String = conn
                .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
                .unwrap();
            assert_eq!(mode.to_ascii_lowercase(), "wal");
        }
        let wal_bytes = std::fs::read(&wal).unwrap();
        assert_eq!(wal_bytes.get(18), Some(&2));
        match session.import_live_vault(data.path(), &wal) {
            Err(AppError::Mobile(msg)) => assert!(msg.contains("WAL"), "msg: {msg}"),
            other => panic!("expected WAL rejection, got {other:?}"),
        }
        assert_eq!(std::fs::read(&wal).unwrap(), wal_bytes);
        assert_eq!(std::fs::read(&live).unwrap(), original_bytes);
        assert_no_temp_files(data.path());

        // Candidate with an adjacent SQLite sidecar is rejected and the sidecar is kept.
        let with_sidecar = incoming.path().join("sidecar.sqlite3");
        std::fs::write(&with_sidecar, {
            let mut v = Vault::create(&incoming.path().join("make.sqlite3"), 5_000).unwrap();
            v.add_room("Kitchen").unwrap();
            drop(v);
            std::fs::read(incoming.path().join("make.sqlite3")).unwrap()
        })
        .unwrap();
        let sidecar = incoming.path().join("sidecar.sqlite3-wal");
        std::fs::write(&sidecar, b"wal").unwrap();
        match session.import_live_vault(data.path(), &with_sidecar) {
            Err(AppError::Mobile(msg)) => assert!(msg.contains("sidecar") || msg.contains("-wal")),
            other => panic!("expected sidecar rejection, got {other:?}"),
        }
        assert_eq!(std::fs::read(&sidecar).unwrap(), b"wal");
        assert_eq!(std::fs::read(&live).unwrap(), original_bytes);

        // Unsupported schema version is rejected without replacing the live vault.
        let schema = incoming.path().join("schema99.sqlite3");
        {
            let _vault = Vault::create(&schema, 6_000).unwrap();
            let conn = rusqlite::Connection::open(&schema).unwrap();
            conn.execute("UPDATE meta SET value='99' WHERE key='schema_version'", [])
                .unwrap();
        }
        let schema_bytes = std::fs::read(&schema).unwrap();
        assert!(matches!(
            session.import_live_vault(data.path(), &schema),
            Err(AppError::Vault(VaultError::UnsupportedSchema(v))) if v == "99"
        ));
        assert_eq!(std::fs::read(&live).unwrap(), original_bytes);
        assert_eq!(std::fs::read(&schema).unwrap(), schema_bytes);
        assert_no_temp_files(data.path());
    }

    #[test]
    fn export_live_vault_copy_is_byte_identical_and_deterministic() {
        let data = tempfile::tempdir().unwrap();
        let share = tempfile::tempdir().unwrap();
        let share_dir = share.path().join("nested").join("share");
        let mut session = Session::new();
        let snapshot = session.create_live_vault(data.path(), 1_000).unwrap();
        let vault_id = snapshot.info.vault_id.clone();
        session
            .append_entry(input("note", "Copy me", vec![]), 2_000)
            .unwrap();
        let live = Session::live_vault_path(data.path());
        let live_bytes = std::fs::read(&live).unwrap();

        let copy = session
            .export_live_vault_copy(data.path(), &share_dir)
            .unwrap();
        let prefix: String = vault_id
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .take(8)
            .collect();
        assert_eq!(
            copy.filename,
            format!("tenant-evidence-vault-{prefix}.sqlite3")
        );
        assert_eq!(copy.path, share_dir.join(&copy.filename).to_string_lossy());
        assert_eq!(copy.byte_len, live_bytes.len() as u64);
        let copy_path = Path::new(&copy.path);
        assert_eq!(std::fs::read(copy_path).unwrap(), live_bytes);
        assert_no_temp_files(&share_dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(copy_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let reopened = Vault::open(copy_path).unwrap();
        let report = reopened.verify().unwrap();
        assert!(report.ok);
        assert_eq!(reopened.entry_count().unwrap(), 1);

        let second = session
            .export_live_vault_copy(data.path(), &share_dir)
            .unwrap();
        assert_eq!(second, copy);
        assert_eq!(std::fs::read(copy_path).unwrap(), live_bytes);

        let foreign = tempfile::tempdir().unwrap();
        let foreign_path = foreign.path().join("other.sqlite3");
        let mut foreign_session = Session::new();
        let other_snapshot = foreign_session
            .create_vault(&foreign_path.to_string_lossy(), 3_000)
            .unwrap();
        assert_ne!(other_snapshot.info.vault_id, vault_id);
        assert!(matches!(
            foreign_session.export_live_vault_copy(data.path(), &share_dir),
            Err(AppError::Mobile(_))
        ));
        assert!(matches!(
            Session::new().export_live_vault_copy(data.path(), &share_dir),
            Err(AppError::NoVaultOpen)
        ));

        // A vault with a failed verification is read-only and refuses vault-copy export.
        {
            let conn = rusqlite::Connection::open(&live).unwrap();
            conn.execute("UPDATE entries SET title='Tampered' WHERE seq=1", [])
                .unwrap();
        }
        session.verify_vault().unwrap();
        let blocked_share = share.path().join("blocked-share");
        assert!(matches!(
            session.export_live_vault_copy(data.path(), &blocked_share),
            Err(AppError::ReadOnly { seq: 1, .. })
        ));
        assert!(!blocked_share.exists());
    }

    #[test]
    fn export_evidence_pack_share_zips_verified_pack_and_blocks_read_only() {
        let data = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        session.create_live_vault(data.path(), 1_000).unwrap();
        let snapshot = session.add_room("Kitchen").unwrap();
        let kitchen = snapshot.rooms[0].id.clone();
        let media_dir = tempfile::tempdir().unwrap();
        let photo = write_file(&media_dir, "photo.jpg", &JPEG_BYTES);
        let snapshot = session
            .append_entry(
                NewEntryInput {
                    kind: "condition".into(),
                    room_id: Some(kitchen),
                    title: "Leaking tap".into(),
                    body: "Kitchen sink drips".into(),
                    occurred_at: None,
                    supersedes_id: None,
                    media_paths: vec![photo],
                },
                2_000,
            )
            .unwrap();

        let work_root = tempfile::tempdir().unwrap();
        let share = tempfile::tempdir().unwrap();
        let view = session
            .export_evidence_pack_share("2026-12-25", work_root.path(), share.path(), 12_345)
            .unwrap();
        assert_eq!(view.archive_filename, "evidence-pack-2026-12-25.zip");
        assert_eq!(
            view.archive_path,
            share.path().join(&view.archive_filename).to_string_lossy()
        );
        assert_eq!(view.export_date, "2026-12-25");
        assert_eq!(view.entry_count, 1);
        assert_eq!(view.media_count, 1);
        assert_eq!(view.chain_head, snapshot.info.chain_head);
        assert_eq!(view.manifest_sha256.len(), 64);
        let archive = Path::new(&view.archive_path);
        assert!(archive.is_file());
        assert_no_temp_files(share.path());
        assert_no_temp_files(work_root.path());

        let extracted_root = tempfile::tempdir().unwrap();
        extract_stored_zip(&std::fs::read(archive).unwrap(), extracted_root.path());
        let extracted = extracted_root.path().join("evidence-pack-2026-12-25");
        assert!(extracted.join("manifest.json").is_file());
        assert!(extracted.join("evidence-pack.pdf").is_file());
        let report = tenant_evidence_evidence::verify_pack(&extracted).unwrap();
        assert!(report.ok, "pack failed: {:?}", report.first_failure);
        assert_eq!(report.entries_checked, 1);
        assert_eq!(report.media_checked, 1);
        assert_eq!(report.manifest_sha256, view.manifest_sha256);

        // Desktop export of the same vault produces identical manifest and PDF bytes.
        let desktop_parent = tempfile::tempdir().unwrap();
        let desktop = session
            .export_evidence_pack("2026-12-25", &desktop_parent.path().to_string_lossy())
            .unwrap();
        let desktop_dir = Path::new(&desktop.path);
        assert_eq!(
            std::fs::read(extracted.join("manifest.json")).unwrap(),
            std::fs::read(desktop_dir.join("manifest.json")).unwrap()
        );
        assert_eq!(
            std::fs::read(extracted.join("evidence-pack.pdf")).unwrap(),
            std::fs::read(desktop_dir.join("evidence-pack.pdf")).unwrap()
        );

        // Exporting again replaces the cache copy and cleans staging.
        let again = session
            .export_evidence_pack_share("2026-12-25", work_root.path(), share.path(), 12_346)
            .unwrap();
        assert_eq!(again.archive_path, view.archive_path);
        assert_no_temp_files(work_root.path());
        assert_no_temp_files(share.path());

        // Invalid date fails before creating any work/share directories.
        let fresh_work = work_root.path().join("fresh-work");
        let fresh_share = share.path().join("fresh-share");
        assert!(matches!(
            session.export_evidence_pack_share("2026-02-29", &fresh_work, &fresh_share, 1),
            Err(AppError::Export(
                tenant_evidence_evidence::EvidenceError::InvalidExportDate(_)
            ))
        ));
        assert!(!fresh_work.exists());
        assert!(!fresh_share.exists());

        // Tamper with the live vault: share export is refused and creates nothing.
        {
            let conn = rusqlite::Connection::open(Session::live_vault_path(data.path())).unwrap();
            conn.execute("UPDATE entries SET title='Tampered' WHERE seq=1", [])
                .unwrap();
        }
        let blocked_work = work_root.path().join("blocked-work");
        let blocked_share = share.path().join("blocked-share");
        assert!(matches!(
            session.export_evidence_pack_share("2026-12-25", &blocked_work, &blocked_share, 2),
            Err(AppError::ReadOnly { seq: 1, .. })
        ));
        assert!(!blocked_work.exists());
        assert!(!blocked_share.exists());
    }
}
