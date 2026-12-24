//! Testable app session: one open vault plus the latest verification report.
//! Every mutation and the export gate fail closed when verification fails.

use crate::error::AppError;
use crate::views::{EntryView, ReminderView, RoomView, VaultInfo, VaultSnapshot, VerificationView};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tenant_evidence_core::{Vault, VerificationReport};

struct OpenVault {
    vault: Vault,
    path: String,
    verification: VerificationReport,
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
        self.open = Some(OpenVault {
            vault,
            path: path.to_string(),
            verification,
        });
        self.snapshot()
    }

    pub fn open_vault(&mut self, path: &str) -> Result<VaultSnapshot, AppError> {
        let vault = Vault::open(Path::new(path))?;
        let verification = vault.verify()?;
        self.open = Some(OpenVault {
            vault,
            path: path.to_string(),
            verification,
        });
        self.snapshot()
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
        let report = open.vault.verify()?;
        open.verification = report;
        Ok(())
    }

    pub fn snapshot(&self) -> Result<VaultSnapshot, AppError> {
        let open = self.open.as_ref().ok_or(AppError::NoVaultOpen)?;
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
        let entry_count = entries.len() as u64;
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
        let info = VaultInfo {
            path: open.path.clone(),
            vault_id: open.vault.vault_id()?,
            created_at: open.vault.created_at()?,
            entry_count,
            chain_head: open.vault.chain_head_hex()?,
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
        assert_eq!(snapshot.info.entry_count, 0);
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
}
