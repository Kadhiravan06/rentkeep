//! SQLite vault storage: schema, rooms, entries, media, reminders.

use crate::model::{Room, VaultError};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const SCHEMA_VERSION: &str = "1";

const SCHEMA_SQL: &str = r#"
CREATE TABLE meta(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE rooms(
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  sort_order INTEGER NOT NULL
);
CREATE TABLE entries(
  seq INTEGER PRIMARY KEY,
  id TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,
  room_id TEXT NULL REFERENCES rooms(id),
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  occurred_at INTEGER NULL,
  recorded_at INTEGER NOT NULL,
  payload_json TEXT NOT NULL,
  prev_hash BLOB NOT NULL,
  entry_hash BLOB NOT NULL UNIQUE,
  supersedes_id TEXT NULL
);
CREATE TABLE entry_media(
  entry_id TEXT NOT NULL REFERENCES entries(id),
  sha256 BLOB NOT NULL,
  mime TEXT NOT NULL,
  byte_len INTEGER NOT NULL,
  filename TEXT NULL,
  exif_captured_at INTEGER NULL,
  PRIMARY KEY(entry_id, sha256)
);
CREATE TABLE media_blobs(
  sha256 BLOB PRIMARY KEY,
  bytes BLOB NOT NULL
);
CREATE TABLE reminders(
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  due_at INTEGER NOT NULL,
  completed_at INTEGER NULL,
  entry_id TEXT NULL
);
CREATE VIRTUAL TABLE entries_fts USING fts5(
  entry_id UNINDEXED,
  title,
  body,
  room_name
);
"#;

pub struct Vault {
    conn: Connection,
}

fn configure(conn: &Connection) -> Result<(), VaultError> {
    conn.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
    )?;
    Ok(())
}

fn validate_room_name(name: &str) -> Result<String, VaultError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(VaultError::Validation("room name must not be empty".into()));
    }
    Ok(trimmed.to_string())
}

impl Vault {
    pub fn create(path: &Path, now_ms: i64) -> Result<Vault, VaultError> {
        if path.exists() {
            return Err(VaultError::AlreadyExists);
        }
        let conn = Connection::open(path)?;
        configure(&conn)?;
        conn.execute_batch(SCHEMA_SQL)?;
        let vault_id = uuid::Uuid::new_v4().to_string();
        let zeros = "0".repeat(64);
        conn.execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1)",
            params![SCHEMA_VERSION],
        )?;
        conn.execute(
            "INSERT INTO meta(key, value) VALUES('vault_id', ?1)",
            params![vault_id],
        )?;
        conn.execute(
            "INSERT INTO meta(key, value) VALUES('created_at', ?1)",
            params![now_ms.to_string()],
        )?;
        conn.execute(
            "INSERT INTO meta(key, value) VALUES('chain_head', ?1)",
            params![zeros],
        )?;
        Ok(Vault { conn })
    }

    pub fn open(path: &Path) -> Result<Vault, VaultError> {
        let conn = Connection::open(path)?;
        configure(&conn)?;
        let found: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match found.as_deref() {
            Some(SCHEMA_VERSION) => Ok(Vault { conn }),
            other => Err(VaultError::UnsupportedSchema(
                other.unwrap_or("missing").to_string(),
            )),
        }
    }

    fn meta(&self, key: &str) -> Result<String, VaultError> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key=?1", params![key], |row| {
                row.get(0)
            })
            .optional()?
            .ok_or_else(|| VaultError::Validation(format!("missing meta key: {key}")))
    }

    pub fn vault_id(&self) -> Result<String, VaultError> {
        self.meta("vault_id")
    }

    pub fn created_at(&self) -> Result<i64, VaultError> {
        self.meta("created_at")?
            .parse::<i64>()
            .map_err(|_| VaultError::Validation("invalid created_at meta value".into()))
    }

    pub fn chain_head_hex(&self) -> Result<String, VaultError> {
        self.meta("chain_head")
    }

    pub fn add_room(&mut self, name: &str) -> Result<Room, VaultError> {
        let name = validate_room_name(name)?;
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE name=?1)",
            params![name],
            |row| row.get(0),
        )?;
        if exists {
            return Err(VaultError::Validation(format!(
                "room already exists: {name}"
            )));
        }
        let sort_order: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM rooms",
            [],
            |row| row.get(0),
        )?;
        let id = uuid::Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO rooms(id, name, sort_order) VALUES(?1, ?2, ?3)",
            params![id, name, sort_order],
        )?;
        Ok(Room {
            id,
            name,
            sort_order,
        })
    }

    pub fn list_rooms(&self) -> Result<Vec<Room>, VaultError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, sort_order FROM rooms ORDER BY sort_order, id")?;
        let rows = stmt.query_map([], |row| {
            Ok(Room {
                id: row.get(0)?,
                name: row.get(1)?,
                sort_order: row.get(2)?,
            })
        })?;
        let mut rooms = Vec::new();
        for room in rows {
            rooms.push(room?);
        }
        Ok(rooms)
    }

    pub fn rename_room(&mut self, room_id: &str, new_name: &str) -> Result<(), VaultError> {
        let new_name = validate_room_name(new_name)?;
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE id=?1)",
            params![room_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(VaultError::RoomNotFound(room_id.to_string()));
        }
        let duplicate: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE name=?1 AND id<>?2)",
            params![new_name, room_id],
            |row| row.get(0),
        )?;
        if duplicate {
            return Err(VaultError::Validation(format!(
                "room already exists: {new_name}"
            )));
        }
        self.conn.execute(
            "UPDATE rooms SET name=?1 WHERE id=?2",
            params![new_name, room_id],
        )?;
        Ok(())
    }

    pub fn delete_room(&mut self, room_id: &str) -> Result<(), VaultError> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE id=?1)",
            params![room_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(VaultError::RoomNotFound(room_id.to_string()));
        }
        let in_use: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE room_id=?1)",
            params![room_id],
            |row| row.get(0),
        )?;
        if in_use {
            return Err(VaultError::RoomInUse(room_id.to_string()));
        }
        self.conn
            .execute("DELETE FROM rooms WHERE id=?1", params![room_id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::VaultError;

    #[test]
    fn create_initializes_meta_and_single_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let v = Vault::create(&path, 1000).unwrap();
        assert_eq!(v.created_at().unwrap(), 1000);
        assert_eq!(v.chain_head_hex().unwrap(), "0".repeat(64));
        assert!(uuid::Uuid::parse_str(&v.vault_id().unwrap()).is_ok());
        drop(v);
        assert!(path.exists());
        assert!(!dir.path().join("vault.sqlite3-wal").exists());
        assert!(!dir.path().join("vault.sqlite3-shm").exists());
        assert!(!dir.path().join("vault.sqlite3-journal").exists());
        assert!(Vault::open(&path).is_ok());
    }

    #[test]
    fn create_refuses_existing_file_and_open_rejects_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        Vault::create(&path, 1).unwrap();
        assert!(matches!(
            Vault::create(&path, 2),
            Err(VaultError::AlreadyExists)
        ));
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute("UPDATE meta SET value='99' WHERE key='schema_version'", [])
                .unwrap();
        }
        assert!(matches!(
            Vault::open(&path),
            Err(VaultError::UnsupportedSchema(found)) if found == "99"
        ));
    }

    #[test]
    fn rooms_crud() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let mut v = Vault::create(&path, 1).unwrap();
        let kitchen = v.add_room(" Kitchen ").unwrap();
        let bath = v.add_room("Bathroom").unwrap();
        assert_eq!(kitchen.name, "Kitchen");
        assert_eq!(kitchen.sort_order, 0);
        assert_eq!(bath.sort_order, 1);
        assert!(matches!(
            v.add_room("Kitchen"),
            Err(VaultError::Validation(_))
        ));
        assert!(matches!(v.add_room("  "), Err(VaultError::Validation(_))));
        let rooms = v.list_rooms().unwrap();
        assert_eq!(rooms.len(), 2);
        assert_eq!(rooms[0].name, "Kitchen");
        v.rename_room(&kitchen.id, "Kitchenette").unwrap();
        assert_eq!(v.list_rooms().unwrap()[0].name, "Kitchenette");
        assert!(matches!(
            v.rename_room("missing", "X"),
            Err(VaultError::RoomNotFound(_))
        ));
        v.delete_room(&bath.id).unwrap();
        assert_eq!(v.list_rooms().unwrap().len(), 1);
        assert!(matches!(
            v.delete_room("missing"),
            Err(VaultError::RoomNotFound(_))
        ));
    }
}
