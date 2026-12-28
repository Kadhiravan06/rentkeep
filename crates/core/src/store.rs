//! SQLite vault storage: schema, rooms, entries, media, reminders.

use crate::chain::{entry_hash, from_hex_32, prepare_entry, to_hex};
use crate::model::{Entry, MediaRef, NewEntry, Room, VaultError};
use crate::search::sanitize_fts_query;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::fs::OpenOptions;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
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
    pub(crate) conn: Connection,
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

fn create_file_owner_only(path: &Path) -> Result<(), VaultError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    match options.open(path) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(VaultError::AlreadyExists)
        }
        Err(err) => Err(VaultError::Io(err)),
    }
}

fn map_open_error(path: &Path, error: rusqlite::Error) -> VaultError {
    if let rusqlite::Error::SqliteFailure(sql_err, _) = &error {
        if sql_err.code == rusqlite::ErrorCode::CannotOpen {
            return VaultError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("vault not found or unreadable: {}", path.display()),
            ));
        }
    }
    VaultError::Sqlite(error)
}

fn meta_text(conn: &Connection, key: &str) -> Result<Option<String>, VaultError> {
    let value: Option<rusqlite::types::Value> = conn
        .query_row("SELECT value FROM meta WHERE key=?1", params![key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(match value {
        Some(rusqlite::types::Value::Text(text)) => Some(text),
        _ => None,
    })
}

fn validate_schema(conn: &Connection) -> Result<(), VaultError> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type IN ('table','view')")?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for required in [
        "meta",
        "rooms",
        "entries",
        "entry_media",
        "media_blobs",
        "reminders",
        "entries_fts",
    ] {
        if !names.iter().any(|name| name == required) {
            return Err(VaultError::CorruptVault(format!(
                "missing required table: {required}"
            )));
        }
    }
    match meta_text(conn, "schema_version")?.as_deref() {
        Some(SCHEMA_VERSION) => {}
        other => {
            return Err(VaultError::UnsupportedSchema(
                other.unwrap_or("missing").to_string(),
            ));
        }
    }
    match meta_text(conn, "vault_id")? {
        Some(vault_id) if !vault_id.is_empty() => {}
        _ => {
            return Err(VaultError::CorruptVault(
                "meta key vault_id is missing or invalid".into(),
            ));
        }
    }
    match meta_text(conn, "created_at")? {
        Some(value) if value.parse::<i64>().is_ok() => {}
        _ => {
            return Err(VaultError::CorruptVault(
                "meta key created_at is missing or invalid".into(),
            ));
        }
    }
    match meta_text(conn, "chain_head")? {
        Some(value) if from_hex_32(&value).is_some() => {}
        _ => {
            return Err(VaultError::CorruptVault(
                "meta key chain_head is missing or invalid".into(),
            ));
        }
    }
    Ok(())
}

impl Vault {
    pub fn create(path: &Path, now_ms: i64) -> Result<Vault, VaultError> {
        create_file_owner_only(path)?;
        let result = Self::init_created(path, now_ms);
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
        result
    }

    fn init_created(path: &Path, now_ms: i64) -> Result<Vault, VaultError> {
        let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure(&conn)?;
        let vault_id = uuid::Uuid::new_v4().to_string();
        let zeros = "0".repeat(64);
        {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA_SQL)?;
            tx.execute(
                "INSERT INTO meta(key, value) VALUES('schema_version', ?1)",
                params![SCHEMA_VERSION],
            )?;
            tx.execute(
                "INSERT INTO meta(key, value) VALUES('vault_id', ?1)",
                params![vault_id],
            )?;
            tx.execute(
                "INSERT INTO meta(key, value) VALUES('created_at', ?1)",
                params![now_ms.to_string()],
            )?;
            tx.execute(
                "INSERT INTO meta(key, value) VALUES('chain_head', ?1)",
                params![zeros],
            )?;
            tx.commit()?;
        }
        Ok(Vault { conn })
    }

    pub fn open(path: &Path) -> Result<Vault, VaultError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|err| map_open_error(path, err))?;
        configure(&conn)?;
        validate_schema(&conn)?;
        Ok(Vault { conn })
    }

    /// Open a vault for verification without write access or journal-mode changes.
    /// Used for validating imported copies without mutating the candidate file.
    pub fn open_read_only(path: &Path) -> Result<Vault, VaultError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|err| map_open_error(path, err))?;
        validate_schema(&conn)?;
        Ok(Vault { conn })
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

    pub fn entry_count(&self) -> Result<u64, VaultError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0))?;
        Ok(count as u64)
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
            room_id: new.room_id.clone(),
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

    fn load_entry(
        &self,
        seq: i64,
        id: String,
        room_id: Option<String>,
        payload_json: String,
        prev_hash: Vec<u8>,
        entry_hash: Vec<u8>,
    ) -> Result<Entry, VaultError> {
        let payload: serde_json::Value = serde_json::from_str(&payload_json)
            .map_err(|e| VaultError::Validation(format!("invalid payload json: {e}")))?;
        let mut media = Vec::new();
        if let Some(items) = payload.get("media").and_then(|v| v.as_array()) {
            for item in items {
                let sha_hex = item
                    .get("sha256")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| VaultError::Validation("media item missing sha256".into()))?;
                let sha256 = from_hex_32(sha_hex).ok_or(VaultError::InvalidHex)?;
                let mime = item
                    .get("mime")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| VaultError::Validation("media item missing mime".into()))?
                    .to_string();
                let byte_len = item
                    .get("byte_len")
                    .and_then(|v| v.as_u64())
                    .ok_or_else(|| VaultError::Validation("media item missing byte_len".into()))?;
                let meta: Option<(Option<String>, Option<i64>)> = self
                    .conn
                    .query_row(
                        "SELECT filename, exif_captured_at FROM entry_media WHERE entry_id=?1 AND sha256=?2",
                        params![id, &sha256[..]],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                let (filename, exif_captured_at) = meta.unwrap_or((None, None));
                media.push(MediaRef {
                    sha256,
                    mime,
                    byte_len,
                    filename,
                    exif_captured_at,
                });
            }
        }
        Ok(Entry {
            seq,
            id,
            room_id,
            payload_json,
            payload,
            prev_hash: prev_hash
                .as_slice()
                .try_into()
                .map_err(|_| VaultError::Validation("invalid prev_hash length".into()))?,
            entry_hash: entry_hash
                .as_slice()
                .try_into()
                .map_err(|_| VaultError::Validation("invalid entry_hash length".into()))?,
            media,
        })
    }

    fn query_entries(&self, sql: &str, param: Option<&str>) -> Result<Vec<Entry>, VaultError> {
        let mut stmt = self.conn.prepare(sql)?;
        let map_row = |row: &rusqlite::Row<'_>| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Vec<u8>>(4)?,
                row.get::<_, Vec<u8>>(5)?,
            ))
        };
        let raw: Vec<_> = match param {
            Some(p) => stmt
                .query_map(params![p], map_row)?
                .collect::<Result<Vec<_>, _>>()?,
            None => stmt
                .query_map([], map_row)?
                .collect::<Result<Vec<_>, _>>()?,
        };
        let mut entries = Vec::with_capacity(raw.len());
        for (seq, id, room_id, payload_json, prev_hash, entry_hash) in raw {
            entries.push(self.load_entry(seq, id, room_id, payload_json, prev_hash, entry_hash)?);
        }
        Ok(entries)
    }

    pub fn entries(&self) -> Result<Vec<Entry>, VaultError> {
        self.query_entries(
            "SELECT seq, id, room_id, payload_json, prev_hash, entry_hash FROM entries ORDER BY seq",
            None,
        )
    }

    pub fn search_entries(&self, query: &str) -> Result<Vec<Entry>, VaultError> {
        let sanitized = sanitize_fts_query(query);
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }
        self.query_entries(
            "SELECT e.seq, e.id, e.room_id, e.payload_json, e.prev_hash, e.entry_hash
             FROM entries_fts f JOIN entries e ON e.id = f.entry_id
             WHERE entries_fts MATCH ?1 ORDER BY e.seq",
            Some(&sanitized),
        )
    }

    pub fn rebuild_search_index(&mut self) -> Result<(), VaultError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM entries_fts", [])?;
        let rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare("SELECT id, payload_json FROM entries ORDER BY seq")?;
            let mapped = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        for (id, payload_json) in rows {
            let payload: serde_json::Value = serde_json::from_str(&payload_json)
                .map_err(|e| VaultError::Validation(format!("invalid payload json: {e}")))?;
            let title = payload.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let body = payload.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let room = payload.get("room").and_then(|v| v.as_str()).unwrap_or("");
            tx.execute(
                "INSERT INTO entries_fts(entry_id, title, body, room_name) VALUES(?1, ?2, ?3, ?4)",
                params![id, title, body, room],
            )?;
        }
        tx.commit()?;
        Ok(())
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
    fn open_missing_path_fails_without_creating_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.sqlite3");
        let err = match Vault::open(&path) {
            Err(e) => e,
            Ok(_) => panic!("opening a missing vault must fail"),
        };
        assert!(matches!(
            err,
            VaultError::Io(ref e) if e.kind() == std::io::ErrorKind::NotFound
        ));
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn created_vault_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let _v = Vault::create(&path, 1).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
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
    fn open_rejects_partial_schema_and_corrupt_meta() {
        let dir = tempfile::tempdir().unwrap();

        let partial = dir.path().join("partial.sqlite3");
        {
            let conn = rusqlite::Connection::open(&partial).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta(key, value) VALUES('schema_version', '1');",
            )
            .unwrap();
        }
        match Vault::open(&partial) {
            Err(VaultError::CorruptVault(msg)) => {
                assert!(msg.contains("missing required table"), "{msg}")
            }
            Err(other) => panic!("expected CorruptVault, got {other:?}"),
            Ok(_) => panic!("expected CorruptVault, got ok"),
        }

        let full = dir.path().join("full.sqlite3");
        Vault::create(&full, 1).unwrap();
        {
            let conn = rusqlite::Connection::open(&full).unwrap();
            conn.execute_batch("DELETE FROM meta WHERE key='vault_id';")
                .unwrap();
        }
        match Vault::open(&full) {
            Err(VaultError::CorruptVault(msg)) => assert!(msg.contains("vault_id"), "{msg}"),
            Err(other) => panic!("expected CorruptVault, got {other:?}"),
            Ok(_) => panic!("expected CorruptVault, got ok"),
        }

        let typed = dir.path().join("typed.sqlite3");
        Vault::create(&typed, 1).unwrap();
        {
            let conn = rusqlite::Connection::open(&typed).unwrap();
            conn.execute("UPDATE meta SET value=X'FF' WHERE key='chain_head'", [])
                .unwrap();
        }
        match Vault::open(&typed) {
            Err(VaultError::CorruptVault(msg)) => assert!(msg.contains("chain_head"), "{msg}"),
            Err(other) => panic!("expected CorruptVault, got {other:?}"),
            Ok(_) => panic!("expected CorruptVault, got ok"),
        }

        let created = dir.path().join("created.sqlite3");
        Vault::create(&created, 1).unwrap();
        {
            let conn = rusqlite::Connection::open(&created).unwrap();
            conn.execute("UPDATE meta SET value='garbage' WHERE key='created_at'", [])
                .unwrap();
        }
        match Vault::open(&created) {
            Err(VaultError::CorruptVault(msg)) => assert!(msg.contains("created_at"), "{msg}"),
            Err(other) => panic!("expected CorruptVault, got {other:?}"),
            Ok(_) => panic!("expected CorruptVault, got ok"),
        }
    }

    #[test]
    fn entry_count_counts_rows_independently_of_entry_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let mut v = Vault::create(&path, 1).unwrap();
        assert_eq!(v.entry_count().unwrap(), 0);
        v.append_entry(crate::model::NewEntry {
            kind: EntryKind::Note,
            room_id: None,
            title: "One".into(),
            body: String::new(),
            occurred_at: None,
            recorded_at: 1,
            supersedes_id: None,
            media: vec![],
        })
        .unwrap();
        assert_eq!(v.entry_count().unwrap(), 1);
        v.conn
            .execute("UPDATE entries SET payload_json='not json' WHERE seq=1", [])
            .unwrap();
        assert_eq!(v.entry_count().unwrap(), 1);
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
        let entry_media: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM entry_media", [], |row| row.get(0))
            .unwrap();
        assert_eq!((entries, blobs, fts, entry_media), (0, 0, 0, 0));
    }

    #[test]
    fn append_rolls_back_when_a_statement_fails_inside_transaction() {
        let (_dir, _path, mut v) = open_vault();
        let head = v.chain_head_hex().unwrap();
        v.conn
            .execute_batch(
                "CREATE TRIGGER fail_blob BEFORE INSERT ON media_blobs
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )
            .unwrap();
        let mut e = new_entry("Photo entry");
        e.media.push(crate::model::AddMedia {
            bytes: JPEG_BYTES.to_vec(),
            filename: Some("tap.jpg".to_string()),
            exif_captured_at: None,
        });
        assert!(v.append_entry(e).is_err());
        assert_eq!(v.chain_head_hex().unwrap(), head);
        let entries: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0))
            .unwrap();
        let blobs: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM media_blobs", [], |row| row.get(0))
            .unwrap();
        let entry_media: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM entry_media", [], |row| row.get(0))
            .unwrap();
        let fts: i64 = v
            .conn
            .query_row("SELECT COUNT(*) FROM entries_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!((entries, blobs, entry_media, fts), (0, 0, 0, 0));
        v.conn.execute("DROP TRIGGER fail_blob", []).unwrap();
        assert_eq!(v.append_entry(new_entry("After")).unwrap().seq, 1);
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

    #[test]
    fn entries_round_trip_payloads_and_media_metadata() {
        let (_dir, _path, mut v) = open_vault();
        let mut e1 = new_entry("Quote \" and \n newline café 管理");
        e1.body = "Body with\nnewline and \"quotes\"".to_string();
        e1.media.push(crate::model::AddMedia {
            bytes: JPEG_BYTES.to_vec(),
            filename: Some("tap.jpg".to_string()),
            exif_captured_at: Some(1_700_000_000_000),
        });
        let appended1 = v.append_entry(e1).unwrap();
        v.append_entry(new_entry("Second entry")).unwrap();
        let all = v.entries().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].seq, 1);
        assert_eq!(all[1].seq, 2);
        assert_eq!(all[0].id, appended1.id);
        assert_eq!(all[0].payload["title"], "Quote \" and \n newline café 管理");
        assert_eq!(all[0].payload["body"], "Body with\nnewline and \"quotes\"");
        assert_eq!(all[0].media.len(), 1);
        assert_eq!(all[0].media[0].filename.as_deref(), Some("tap.jpg"));
        assert_eq!(all[0].media[0].exif_captured_at, Some(1_700_000_000_000));
    }

    #[test]
    fn search_finds_title_body_room_and_recovers_after_rebuild() {
        let (_dir, _path, mut v) = open_vault();
        let kitchen = v.add_room("Kitchen").unwrap();
        let mut e1 = new_entry("Leaking tap");
        e1.room_id = Some(kitchen.id.clone());
        e1.body = "Kitchen tap drips".to_string();
        let first = v.append_entry(e1).unwrap();
        let mut e2 = new_entry("Broken oven");
        e2.body = "Oven does not heat".to_string();
        let second = v.append_entry(e2).unwrap();

        let by_title = v.search_entries("Leaking").unwrap();
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].id, first.id);
        let by_body = v.search_entries("heat").unwrap();
        assert_eq!(by_body.len(), 1);
        assert_eq!(by_body[0].id, second.id);
        let by_room = v.search_entries("Kitchen").unwrap();
        assert_eq!(by_room.len(), 1);
        assert_eq!(by_room[0].id, first.id);
        assert!(v.search_entries("   ").unwrap().is_empty());
        assert!(v.search_entries("tap (").is_ok());

        v.conn.execute("DELETE FROM entries_fts", []).unwrap();
        assert!(v.search_entries("Leaking").unwrap().is_empty());
        v.rebuild_search_index().unwrap();
        let restored = v.search_entries("Leaking").unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].id, first.id);
        assert_eq!(v.search_entries("Kitchen").unwrap().len(), 1);
    }

    #[test]
    fn entries_expose_room_id_grouping_metadata() {
        let (_dir, _path, mut v) = open_vault();
        let no_room = v.append_entry(new_entry("No room")).unwrap();
        assert_eq!(no_room.room_id, None);
        let kitchen = v.add_room("Kitchen").unwrap();
        let mut with_room = new_entry("Leaking tap");
        with_room.room_id = Some(kitchen.id.clone());
        let appended = v.append_entry(with_room).unwrap();
        assert_eq!(appended.room_id, Some(kitchen.id.clone()));
        v.rename_room(&kitchen.id, "Kitchenette").unwrap();
        let entries = v.entries().unwrap();
        assert_eq!(entries[0].room_id, None);
        assert_eq!(entries[1].room_id, Some(kitchen.id.clone()));
        assert_eq!(entries[1].payload["room"], "Kitchen");
        let found = v.search_entries("Kitchen").unwrap();
        let matched = found.iter().find(|entry| entry.seq == 2).unwrap();
        assert_eq!(matched.room_id, Some(kitchen.id));
    }
}
