//! Mutable reminder metadata (not part of the hash chain).

use crate::model::{Reminder, VaultError};
use crate::store::Vault;
use rusqlite::params;

impl Vault {
    pub fn create_reminder(
        &mut self,
        title: &str,
        due_at: i64,
        entry_id: Option<&str>,
    ) -> Result<Reminder, VaultError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(VaultError::Validation(
                "reminder title must not be empty".into(),
            ));
        }
        if let Some(entry_id) = entry_id {
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM entries WHERE id=?1)",
                params![entry_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(VaultError::EntryNotFound(entry_id.to_string()));
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO reminders(id, title, due_at, completed_at, entry_id) VALUES(?1, ?2, ?3, NULL, ?4)",
            params![id, title, due_at, entry_id],
        )?;
        Ok(Reminder {
            id,
            title: title.to_string(),
            due_at,
            completed_at: None,
            entry_id: entry_id.map(str::to_string),
        })
    }

    pub fn list_reminders(&self) -> Result<Vec<Reminder>, VaultError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, due_at, completed_at, entry_id FROM reminders ORDER BY due_at, id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Reminder {
                id: row.get(0)?,
                title: row.get(1)?,
                due_at: row.get(2)?,
                completed_at: row.get(3)?,
                entry_id: row.get(4)?,
            })
        })?;
        let mut reminders = Vec::new();
        for reminder in rows {
            reminders.push(reminder?);
        }
        Ok(reminders)
    }

    pub fn complete_reminder(&mut self, id: &str, completed_at: i64) -> Result<(), VaultError> {
        let changed = self.conn.execute(
            "UPDATE reminders SET completed_at=?1 WHERE id=?2",
            params![completed_at, id],
        )?;
        if changed == 0 {
            return Err(VaultError::EntryNotFound(id.to_string()));
        }
        Ok(())
    }

    pub fn delete_reminder(&mut self, id: &str) -> Result<(), VaultError> {
        let changed = self
            .conn
            .execute("DELETE FROM reminders WHERE id=?1", params![id])?;
        if changed == 0 {
            return Err(VaultError::EntryNotFound(id.to_string()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EntryKind, NewEntry};
    use crate::store::Vault;

    fn open_vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let vault = Vault::create(&path, 1).unwrap();
        (dir, vault)
    }

    fn entry(title: &str) -> NewEntry {
        NewEntry {
            kind: EntryKind::Note,
            room_id: None,
            title: title.to_string(),
            body: String::new(),
            occurred_at: None,
            recorded_at: 1000,
            supersedes_id: None,
            media: vec![],
        }
    }

    #[test]
    fn reminders_crud_and_ordering() {
        let (_dir, mut v) = open_vault();
        let head = v.chain_head_hex().unwrap();
        let deposit = v.create_reminder("Deposit return", 2000, None).unwrap();
        let inspection = v.create_reminder("Inspection", 1000, None).unwrap();
        let list = v.list_reminders().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, inspection.id);
        assert_eq!(list[1].id, deposit.id);
        assert_eq!(list[0].completed_at, None);

        v.complete_reminder(&inspection.id, 1500).unwrap();
        let list = v.list_reminders().unwrap();
        assert_eq!(list[0].completed_at, Some(1500));
        assert!(matches!(
            v.complete_reminder("missing", 1),
            Err(VaultError::EntryNotFound(_))
        ));
        v.delete_reminder(&deposit.id).unwrap();
        assert_eq!(v.list_reminders().unwrap().len(), 1);
        assert!(matches!(
            v.delete_reminder("missing"),
            Err(VaultError::EntryNotFound(_))
        ));
        assert_eq!(v.chain_head_hex().unwrap(), head);
    }

    #[test]
    fn reminders_validate_title_and_entry_link() {
        let (_dir, mut v) = open_vault();
        assert!(matches!(
            v.create_reminder("   ", 1000, None),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(
            v.create_reminder("Inspection", 1000, Some("missing")),
            Err(VaultError::EntryNotFound(id)) if id == "missing"
        ));
        assert!(v.list_reminders().unwrap().is_empty());
        let appended = v.append_entry(entry("Leaking tap")).unwrap();
        let linked = v
            .create_reminder("Fix tap", 1000, Some(&appended.id))
            .unwrap();
        assert_eq!(linked.entry_id.as_deref(), Some(appended.id.as_str()));
    }
}
