//! Testable app session: one open vault plus the latest verification report.
//! Every mutation and the export gate fail closed when verification fails.

use crate::error::AppError;
use crate::media::{
    data_url, inspect_media_file, read_media_file, MAX_MEDIA_BYTES, MAX_MEDIA_PATHS,
};
use crate::views::{
    EntryView, ExportSummaryView, MediaData, MediaDraft, NewEntryInput, ReminderView, RoomView,
    VaultInfo, VaultSnapshot, VerificationView,
};
use std::path::Path;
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
        Self { open: None }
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
}
