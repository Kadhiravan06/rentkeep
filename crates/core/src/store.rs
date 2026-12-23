//! SQLite vault storage: schema, rooms, entries, media, reminders.

use crate::chain::{entry_hash, from_hex_32, prepare_entry, to_hex};
use crate::model::{Entry, NewEntry, Room, VaultError};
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

    pub fn append_entry(&mut self, new: NewEntry) -> Result<Entry, VaultError> {
        if new.title.trim().is_empty() {
            return Err(VaultError::Validation("title must not be empty".into()));
        }
        let room_name: Option<String> = match &new.room_id {
            Some(room_id) => Some(
                self.conn
                    .query_row(
                        "SELECT name FROM rooms WHERE id=?1",
                        params![room_id],
                        |row| row.get(0),
                    )
                    .optional()?
                    .ok_or_else(|| VaultError::RoomNotFound(room_id.clone()))?,
            ),
            None => None,
        };
        if let Some(supersedes_id) = &new.supersedes_id {
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM entries WHERE id=?1)",
                params![supersedes_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(VaultError::SupersedesNotFound(supersedes_id.clone()));
            }
        }

        let id = uuid::Uuid::new_v4().to_string();
        let prepared = prepare_entry(&new, room_name.as_deref(), &id)?;

        let tx = self.conn.transaction()?;
        let head_row: Option<String> = tx
            .query_row("SELECT value FROM meta WHERE key='chain_head'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let prev_hash = head_row
            .as_deref()
            .and_then(from_hex_32)
            .ok_or(VaultError::InvalidHex)?;
        let seq: i64 =
            tx.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM entries", [], |row| {
                row.get(0)
            })?;
        let hash = entry_hash(&prev_hash, &prepared.payload_bytes);
        let payload_json = String::from_utf8(prepared.payload_bytes.clone())
            .map_err(|_| VaultError::Validation("payload was not valid UTF-8".into()))?;
        let room_name_for_fts = room_name.clone().unwrap_or_default();

        tx.execute(
            "INSERT INTO entries(seq, id, kind, room_id, title, body, occurred_at, recorded_at, payload_json, prev_hash, entry_hash, supersedes_id)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                seq,
                id,
                new.kind.as_str(),
                new.room_id,
                new.title,
                new.body,
                new.occurred_at,
                new.recorded_at,
                payload_json,
                &prev_hash[..],
                &hash[..],
                new.supersedes_id,
            ],
        )?;

        for (media, bytes) in prepared.media.iter().zip(prepared.media_bytes.iter()) {
            tx.execute(
                "INSERT OR IGNORE INTO media_blobs(sha256, bytes) VALUES(?1, ?2)",
                params![&media.sha256[..], &bytes[..]],
            )?;
            tx.execute(
                "INSERT INTO entry_media(entry_id, sha256, mime, byte_len, filename, exif_captured_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    &media.sha256[..],
                    media.mime,
                    media.byte_len as i64,
                    media.filename,
                    media.exif_captured_at,
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO entries_fts(entry_id, title, body, room_name) VALUES(?1, ?2, ?3, ?4)",
            params![id, new.title, new.body, room_name_for_fts],
        )?;
        tx.execute(
            "UPDATE meta SET value=?1 WHERE key='chain_head'",
            params![to_hex(&hash)],
        )?;
        tx.commit()?;

        Ok(Entry {
            seq,
            id,
            payload_json: std::str::from_utf8(&prepared.payload_bytes)
                .map_err(|_| VaultError::Validation("payload was not valid UTF-8".into()))?
                .to_string(),
            payload: prepared.payload,
            prev_hash,
            entry_hash: hash,
            media: prepared.media,
        })
    }

    pub fn get_media(&self, sha256: &[u8; 32]) -> Result<Vec<u8>, VaultError> {
        self.conn
            .query_row(
                "SELECT bytes FROM media_blobs WHERE sha256=?1",
                params![&sha256[..]],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(VaultError::MediaNotFound(*sha256))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain::GENESIS_PREV_HASH;
    use crate::model::{EntryKind, VaultError};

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

    const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

    fn new_entry(title: &str) -> NewEntry {
        NewEntry {
            kind: EntryKind::RepairRequest,
            room_id: None,
            title: title.to_string(),
            body: "Kitchen tap drips".to_string(),
            occurred_at: Some(1_798_000_000_000),
            recorded_at: 1_798_038_043_000,
            supersedes_id: None,
            media: vec![],
        }
    }

    fn open_vault() -> (tempfile::TempDir, std::path::PathBuf, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let v = Vault::create(&path, 1).unwrap();
        (dir, path, v)
    }

    #[test]
    fn append_chains_entries_and_updates_head() {
        let (_dir, _path, mut v) = open_vault();
        let e1 = v.append_entry(new_entry("Leaking tap")).unwrap();
        let e2 = v.append_entry(new_entry("Broken oven")).unwrap();
        assert_eq!(e1.seq, 1);
        assert_eq!(e2.seq, 2);
        assert_eq!(e1.prev_hash, GENESIS_PREV_HASH);
        assert_eq!(e2.prev_hash, e1.entry_hash);
        assert_eq!(v.chain_head_hex().unwrap(), to_hex(&e2.entry_hash));
        assert!(uuid::Uuid::parse_str(&e1.id).is_ok());
        assert_eq!(e1.payload["kind"], "repair_request");
        assert_eq!(e1.payload["recorded_at"], 1_798_038_043_000i64);
        let stored_json: String = v
            .conn
            .query_row("SELECT payload_json FROM entries WHERE seq=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            stored_json.as_bytes(),
            crate::canonical_json(&e1.payload).unwrap().as_slice()
        );
    }

    #[test]
    fn append_snapshots_room_name_and_rejects_missing_room() {
        let (_dir, _path, mut v) = open_vault();
        let kitchen = v.add_room("Kitchen").unwrap();
        let mut e = new_entry("Leaking tap");
        e.room_id = Some(kitchen.id.clone());
        let appended = v.append_entry(e.clone()).unwrap();
        assert_eq!(appended.payload["room"], "Kitchen");
        v.rename_room(&kitchen.id, "Kitchenette").unwrap();
        let stored_json: String = v
            .conn
            .query_row("SELECT payload_json FROM entries WHERE seq=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&stored_json).unwrap();
        assert_eq!(stored["room"], "Kitchen");
        let room_id: Option<String> = v
            .conn
            .query_row("SELECT room_id FROM entries WHERE seq=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(room_id, Some(kitchen.id));
        e.room_id = Some("missing".to_string());
        assert!(matches!(
            v.append_entry(e),
            Err(VaultError::RoomNotFound(id)) if id == "missing"
        ));
    }

    #[test]
    fn append_stores_and_dedupes_media() {
        let (_dir, _path, mut v) = open_vault();
        let mut e1 = new_entry("Photo 1");
        e1.media.push(crate::model::AddMedia {
            bytes: JPEG_BYTES.to_vec(),
            filename: Some("tap.jpg".to_string()),
            exif_captured_at: Some(1_700_000_000_000),
        });
        let appended1 = v.append_entry(e1).unwrap();
        let sha = appended1.media[0].sha256;
        assert_eq!(
            to_hex(&sha),
            "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184"
        );
        assert_eq!(v.get_media(&sha).unwrap(), JPEG_BYTES);
        let mut e2 = new_entry("Photo 2");
        e2.media.push(crate::model::AddMedia {
            bytes: JPEG_BYTES.to_vec(),
            filename: None,
            exif_captured_at: None,
        });
        v.append_entry(e2).unwrap();
        let blobs: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM media_blobs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(blobs, 1);
        assert_eq!(v.get_media(&sha).unwrap(), JPEG_BYTES);
        assert!(matches!(
            v.get_media(&[9u8; 32]),
            Err(VaultError::MediaNotFound(h)) if h == [9u8; 32]
        ));
    }

    #[test]
    fn append_rejects_invalid_input_without_side_effects() {
        let (_dir, _path, mut v) = open_vault();
        let head = v.chain_head_hex().unwrap();
        let bad_cases: Vec<NewEntry> = vec![
            {
                let mut e = new_entry("");
                e.title = "   ".to_string();
                e
            },
            {
                let mut e = new_entry("x");
                e.room_id = Some("missing".to_string());
                e
            },
            {
                let mut e = new_entry("x");
                e.supersedes_id = Some("missing".to_string());
                e
            },
            {
                let mut e = new_entry("x");
                e.media.push(crate::model::AddMedia {
                    bytes: b"hello".to_vec(),
                    filename: Some("notes.txt".to_string()),
                    exif_captured_at: None,
                });
                e
            },
        ];
        for bad in bad_cases {
            assert!(v.append_entry(bad).is_err());
        }
        assert_eq!(v.chain_head_hex().unwrap(), head);
        let entries: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0))
            .unwrap();
        let blobs: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM media_blobs", [], |row| row.get(0))
            .unwrap();
        let fts: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM entries_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!((entries, blobs, fts), (0, 0, 0));
    }

    #[test]
    fn append_accepts_valid_supersedes() {
        let (_dir, _path, mut v) = open_vault();
        let first = v.append_entry(new_entry("Leaking tap")).unwrap();
        let mut second = new_entry("Repair update");
        second.supersedes_id = Some(first.id.clone());
        let appended = v.append_entry(second).unwrap();
        assert_eq!(appended.payload["supersedes_id"], first.id);
    }
}
