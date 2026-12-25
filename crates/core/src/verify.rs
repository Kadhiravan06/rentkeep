//! Vault verification: chain, canonical payloads, columns and media.

use crate::canonical::canonical_json;
use crate::chain::{
    entry_hash, from_hex_32, validate_payload_shape, PayloadShapeError, GENESIS_PREV_HASH,
};
use crate::model::{ChainError, VaultError, VerificationReport, VerifyFailure};
use crate::store::Vault;
use rusqlite::types::ValueRef;
use rusqlite::OptionalExtension;
use serde_json::Value;
use sha2::{Digest, Sha256};

struct RawEntry {
    seq: i64,
    id: Option<String>,
    kind: Option<String>,
    title: Option<String>,
    body: Option<String>,
    occurred_at: Option<Option<i64>>,
    recorded_at: Option<i64>,
    payload_json: Option<String>,
    prev_hash: Option<Vec<u8>>,
    entry_hash: Option<Vec<u8>>,
    supersedes_id: Option<Option<String>>,
}

fn text_ref(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Text(bytes) => std::str::from_utf8(bytes).ok().map(str::to_string),
        _ => None,
    }
}

fn blob_ref(value: ValueRef<'_>) -> Option<Vec<u8>> {
    match value {
        ValueRef::Blob(bytes) => Some(bytes.to_vec()),
        _ => None,
    }
}

fn nullable_int(value: ValueRef<'_>) -> Option<Option<i64>> {
    match value {
        ValueRef::Null => Some(None),
        ValueRef::Integer(value) => Some(Some(value)),
        _ => None,
    }
}

fn nullable_text(value: ValueRef<'_>) -> Option<Option<String>> {
    match value {
        ValueRef::Null => Some(None),
        ValueRef::Text(_) => Some(text_ref(value)),
        _ => None,
    }
}

fn fail(
    entries_checked: u64,
    media_checked: u64,
    chain_head: [u8; 32],
    seq: i64,
    reason: VerifyFailure,
) -> VerificationReport {
    VerificationReport {
        ok: false,
        entries_checked,
        media_checked,
        chain_head,
        first_failure: Some(ChainError { seq, reason }),
    }
}

impl Vault {
    pub fn verify(&self) -> Result<VerificationReport, VaultError> {
        let raw: Vec<RawEntry> = {
            let mut stmt = self.conn.prepare(
                "SELECT seq, id, kind, title, body, occurred_at, recorded_at, payload_json, prev_hash, entry_hash, supersedes_id
                 FROM entries ORDER BY seq",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(RawEntry {
                    seq: row.get(0)?,
                    id: text_ref(row.get_ref(1)?),
                    kind: text_ref(row.get_ref(2)?),
                    title: text_ref(row.get_ref(3)?),
                    body: text_ref(row.get_ref(4)?),
                    occurred_at: nullable_int(row.get_ref(5)?),
                    recorded_at: match row.get_ref(6)? {
                        ValueRef::Integer(value) => Some(value),
                        _ => None,
                    },
                    payload_json: text_ref(row.get_ref(7)?),
                    prev_hash: blob_ref(row.get_ref(8)?),
                    entry_hash: blob_ref(row.get_ref(9)?),
                    supersedes_id: nullable_text(row.get_ref(10)?),
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut expected_prev = GENESIS_PREV_HASH;
        let mut entries_checked: u64 = 0;
        let mut media_checked: u64 = 0;

        for (expected_seq, row) in (1_i64..).zip(raw) {
            let malformed = |field: &'static str| {
                fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::MalformedColumn { field },
                )
            };
            if row.seq != expected_seq {
                return Ok(fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::SeqGap {
                        expected: expected_seq,
                        found: row.seq,
                    },
                ));
            }
            let prev_hash = match row.prev_hash.as_deref() {
                Some(hash) if hash.len() == 32 => hash,
                _ => return Ok(malformed("prev_hash")),
            };
            if prev_hash != expected_prev.as_slice() {
                return Ok(fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::PrevHashMismatch,
                ));
            }
            let payload_json = match row.payload_json.as_deref() {
                Some(json) => json,
                None => return Ok(malformed("payload_json")),
            };
            let payload: Value = match serde_json::from_str(payload_json) {
                Ok(v) => v,
                Err(_) => {
                    return Ok(fail(
                        entries_checked,
                        media_checked,
                        expected_prev,
                        row.seq,
                        VerifyFailure::PayloadNotCanonical,
                    ));
                }
            };
            let canon = match canonical_json(&payload) {
                Ok(bytes) => bytes,
                Err(_) => {
                    return Ok(fail(
                        entries_checked,
                        media_checked,
                        expected_prev,
                        row.seq,
                        VerifyFailure::PayloadNotCanonical,
                    ));
                }
            };
            if canon != payload_json.as_bytes() {
                return Ok(fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::PayloadNotCanonical,
                ));
            }
            match validate_payload_shape(&payload) {
                Ok(()) => {}
                Err(PayloadShapeError::UnsupportedSchema) => {
                    return Ok(fail(
                        entries_checked,
                        media_checked,
                        expected_prev,
                        row.seq,
                        VerifyFailure::UnsupportedSchema,
                    ));
                }
                Err(PayloadShapeError::Malformed) => {
                    return Ok(fail(
                        entries_checked,
                        media_checked,
                        expected_prev,
                        row.seq,
                        VerifyFailure::MalformedPayload,
                    ));
                }
            }

            let mismatch = |field: &'static str| {
                fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::ColumnMismatch { field },
                )
            };
            let id = match row.id.as_deref() {
                Some(value) => value,
                None => return Ok(malformed("id")),
            };
            if payload.get("entry_id").and_then(Value::as_str) != Some(id) {
                return Ok(mismatch("id"));
            }
            let kind = match row.kind.as_deref() {
                Some(value) => value,
                None => return Ok(malformed("kind")),
            };
            if payload.get("kind").and_then(Value::as_str) != Some(kind) {
                return Ok(mismatch("kind"));
            }
            let title = match row.title.as_deref() {
                Some(value) => value,
                None => return Ok(malformed("title")),
            };
            if payload.get("title").and_then(Value::as_str) != Some(title) {
                return Ok(mismatch("title"));
            }
            let body = match row.body.as_deref() {
                Some(value) => value,
                None => return Ok(malformed("body")),
            };
            if payload.get("body").and_then(Value::as_str) != Some(body) {
                return Ok(mismatch("body"));
            }
            let payload_occurred = match payload.get("occurred_at") {
                Some(Value::Null) => Some(None),
                Some(v) => v.as_i64().map(Some),
                None => None,
            };
            let stored_occurred = match row.occurred_at {
                Some(value) => value,
                None => return Ok(malformed("occurred_at")),
            };
            if payload_occurred != Some(stored_occurred) {
                return Ok(mismatch("occurred_at"));
            }
            let recorded_at = match row.recorded_at {
                Some(value) => value,
                None => return Ok(malformed("recorded_at")),
            };
            if payload.get("recorded_at").and_then(Value::as_i64) != Some(recorded_at) {
                return Ok(mismatch("recorded_at"));
            }
            let payload_supersedes = match payload.get("supersedes_id") {
                Some(Value::Null) => Some(None),
                Some(Value::String(s)) => Some(Some(s.as_str())),
                _ => None,
            };
            let stored_supersedes = match row.supersedes_id.as_ref() {
                Some(value) => value.as_deref(),
                None => return Ok(malformed("supersedes_id")),
            };
            if payload_supersedes != Some(stored_supersedes) {
                return Ok(mismatch("supersedes_id"));
            }

            let computed = entry_hash(&expected_prev, &canon);
            let entry_hash_stored = match row.entry_hash.as_deref() {
                Some(hash) if hash.len() == 32 => hash,
                _ => return Ok(malformed("entry_hash")),
            };
            if entry_hash_stored != computed.as_slice() {
                return Ok(fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::HashMismatch,
                ));
            }

            if let Some(items) = payload.get("media").and_then(Value::as_array) {
                for item in items {
                    let sha_hex = match item.get("sha256").and_then(Value::as_str) {
                        Some(s) => s.to_string(),
                        None => {
                            return Ok(fail(
                                entries_checked,
                                media_checked,
                                expected_prev,
                                row.seq,
                                VerifyFailure::MediaMissing {
                                    sha256: String::new(),
                                },
                            ));
                        }
                    };
                    let sha = match from_hex_32(&sha_hex) {
                        Some(s) => s,
                        None => {
                            return Ok(fail(
                                entries_checked,
                                media_checked,
                                expected_prev,
                                row.seq,
                                VerifyFailure::MediaMissing { sha256: sha_hex },
                            ));
                        }
                    };
                    let stored: Option<rusqlite::types::Value> = self
                        .conn
                        .query_row(
                            "SELECT bytes FROM media_blobs WHERE sha256=?1",
                            rusqlite::params![&sha[..]],
                            |r| r.get(0),
                        )
                        .optional()?;
                    let bytes = match stored {
                        Some(rusqlite::types::Value::Blob(b)) => b,
                        Some(_) => {
                            return Ok(fail(
                                entries_checked,
                                media_checked,
                                expected_prev,
                                row.seq,
                                VerifyFailure::MediaHashMismatch { sha256: sha_hex },
                            ));
                        }
                        None => {
                            return Ok(fail(
                                entries_checked,
                                media_checked,
                                expected_prev,
                                row.seq,
                                VerifyFailure::MediaMissing { sha256: sha_hex },
                            ));
                        }
                    };
                    let expected_len = item.get("byte_len").and_then(Value::as_u64);
                    if expected_len != Some(bytes.len() as u64) {
                        return Ok(fail(
                            entries_checked,
                            media_checked,
                            expected_prev,
                            row.seq,
                            VerifyFailure::MediaLengthMismatch { sha256: sha_hex },
                        ));
                    }
                    let digest: [u8; 32] = Sha256::digest(&bytes).into();
                    if digest != sha {
                        return Ok(fail(
                            entries_checked,
                            media_checked,
                            expected_prev,
                            row.seq,
                            VerifyFailure::MediaHashMismatch { sha256: sha_hex },
                        ));
                    }
                    media_checked += 1;
                }
            }

            expected_prev = computed;
            entries_checked += 1;
        }

        let meta_head: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key='chain_head'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let head_ok = meta_head
            .as_deref()
            .and_then(from_hex_32)
            .map(|h| h == expected_prev)
            .unwrap_or(false);
        if !head_ok {
            return Ok(fail(
                entries_checked,
                media_checked,
                expected_prev,
                0,
                VerifyFailure::ChainHeadMismatch,
            ));
        }

        Ok(VerificationReport {
            ok: true,
            entries_checked,
            media_checked,
            chain_head: expected_prev,
            first_failure: None,
        })
    }
}

impl std::fmt::Display for VerifyFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VerifyFailure::SeqGap { expected, found } => {
                write!(f, "sequence gap: expected entry {expected}, found {found}")
            }
            VerifyFailure::PrevHashMismatch => {
                write!(f, "previous entry hash does not match")
            }
            VerifyFailure::PayloadNotCanonical => {
                write!(f, "payload is not canonical JSON")
            }
            VerifyFailure::UnsupportedSchema => write!(f, "unsupported entry schema"),
            VerifyFailure::MalformedPayload => write!(f, "payload is malformed"),
            VerifyFailure::HashMismatch => write!(f, "entry hash does not match payload"),
            VerifyFailure::ColumnMismatch { field } => {
                write!(f, "stored column '{field}' does not match payload")
            }
            VerifyFailure::MalformedColumn { field } => {
                write!(f, "stored column '{field}' is malformed")
            }
            VerifyFailure::ChainHeadMismatch => {
                write!(f, "chain head does not match the last entry")
            }
            VerifyFailure::MediaMissing { sha256 } => write!(f, "media missing: {sha256}"),
            VerifyFailure::MediaLengthMismatch { sha256 } => {
                write!(f, "media length mismatch: {sha256}")
            }
            VerifyFailure::MediaHashMismatch { sha256 } => {
                write!(f, "media hash mismatch: {sha256}")
            }
            VerifyFailure::VerificationError(reason) => write!(f, "{reason}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AddMedia, EntryKind, NewEntry};
    use crate::store::Vault;
    use rusqlite::Connection;
    use std::path::{Path, PathBuf};

    const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    const JPEG_SHA: &str = "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184";

    fn entry(title: &str) -> NewEntry {
        NewEntry {
            kind: EntryKind::RepairRequest,
            room_id: None,
            title: title.to_string(),
            body: format!("body of {title}"),
            occurred_at: None,
            recorded_at: 1000,
            supersedes_id: None,
            media: vec![],
        }
    }

    fn setup_with_entries(count: usize) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let mut v = Vault::create(&path, 1).unwrap();
        let mut first = entry("Leaking tap");
        first.media.push(AddMedia {
            bytes: JPEG_BYTES.to_vec(),
            filename: Some("tap.jpg".to_string()),
            exif_captured_at: None,
        });
        v.append_entry(first).unwrap();
        for i in 2..=count {
            v.append_entry(entry(&format!("Entry {i}"))).unwrap();
        }
        (dir, path)
    }

    fn setup() -> (tempfile::TempDir, PathBuf) {
        setup_with_entries(2)
    }

    fn verify_path(path: &Path) -> VerificationReport {
        Vault::open(path).unwrap().verify().unwrap()
    }

    fn rehash_single_entry_payload(path: &Path, mutate: impl FnOnce(&mut Value)) {
        let v = Vault::open(path).unwrap();
        let entry = v.entries().unwrap().remove(0);
        drop(v);
        let mut payload = entry.payload.clone();
        mutate(&mut payload);
        let bytes = crate::canonical::canonical_json(&payload).unwrap();
        let hash = crate::chain::entry_hash(&entry.prev_hash, &bytes);
        let payload_json = String::from_utf8(bytes).unwrap();
        let conn = Connection::open(path).unwrap();
        conn.execute(
            "UPDATE entries SET payload_json=?1, entry_hash=?2 WHERE seq=1",
            rusqlite::params![payload_json, &hash[..]],
        )
        .unwrap();
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key='chain_head'",
            rusqlite::params![crate::chain::to_hex(&hash)],
        )
        .unwrap();
    }

    fn tamper(path: &Path, sql: &str) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
        conn.execute_batch(sql).unwrap();
    }

    #[test]
    fn clean_vault_verifies() {
        let (_dir, path) = setup();
        let v = Vault::open(&path).unwrap();
        let report = v.verify().unwrap();
        assert!(report.ok);
        assert_eq!(report.entries_checked, 2);
        assert_eq!(report.media_checked, 1);
        assert!(report.first_failure.is_none());
        assert_eq!(report.chain_head, v.entries().unwrap()[1].entry_hash);
    }

    #[test]
    fn empty_vault_verifies_and_detects_head_tamper() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let _v = Vault::create(&path, 1).unwrap();
        let report = verify_path(&path);
        assert!(report.ok);
        assert_eq!(report.entries_checked, 0);
        assert_eq!(report.chain_head, [0u8; 32]);
        tamper(
            &path,
            "UPDATE meta SET value='ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff' WHERE key='chain_head'",
        );
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 0,
                reason: VerifyFailure::ChainHeadMismatch
            })
        );
    }

    #[test]
    fn detects_scalar_column_edit() {
        let (_dir, path) = setup();
        tamper(&path, "UPDATE entries SET body='changed' WHERE seq=1");
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::ColumnMismatch { field: "body" }
            })
        );
    }

    #[test]
    fn detects_noncanonical_payload() {
        let (_dir, path) = setup();
        tamper(
            &path,
            "UPDATE entries SET payload_json = substr(payload_json, 1, length(payload_json)-1) || ' }' WHERE seq=1",
        );
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::PayloadNotCanonical
            })
        );
    }

    #[test]
    fn detects_hash_mismatch_after_canonical_payload_edit() {
        let (_dir, path) = setup();
        tamper(
            &path,
            "UPDATE entries SET payload_json = replace(payload_json, '\"title\":\"Leaking tap\"', '\"title\":\"Edited tap\"'), title='Edited tap' WHERE seq=1",
        );
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::HashMismatch
            })
        );
    }

    #[test]
    fn detects_sequence_gap_and_tail_truncation() {
        let (_dir, path) = setup_with_entries(3);
        tamper(&path, "DELETE FROM entries WHERE seq=2");
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 3,
                reason: VerifyFailure::SeqGap {
                    expected: 2,
                    found: 3
                }
            })
        );

        let (_dir2, path2) = setup();
        tamper(&path2, "DELETE FROM entries WHERE seq=2");
        let report = verify_path(&path2);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 0,
                reason: VerifyFailure::ChainHeadMismatch
            })
        );
    }

    #[test]
    fn detects_broken_link_and_hash() {
        let (_dir, path) = setup();
        tamper(
            &path,
            "UPDATE entries SET prev_hash=zeroblob(32) WHERE seq=2",
        );
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 2,
                reason: VerifyFailure::PrevHashMismatch
            })
        );

        let (_dir2, path2) = setup();
        tamper(
            &path2,
            "UPDATE entries SET entry_hash=zeroblob(32) WHERE seq=1",
        );
        let report = verify_path(&path2);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::HashMismatch
            })
        );
    }

    #[test]
    fn detects_media_tampering() {
        let (_dir, path) = setup();
        tamper(&path, "UPDATE media_blobs SET bytes=X'FFD8FFE0010204'");
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::MediaHashMismatch {
                    sha256: JPEG_SHA.to_string()
                }
            })
        );

        let (_dir2, path2) = setup();
        tamper(&path2, "UPDATE media_blobs SET bytes=X'FFD8FFE0'");
        let report = verify_path(&path2);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::MediaLengthMismatch {
                    sha256: JPEG_SHA.to_string()
                }
            })
        );

        let (_dir3, path3) = setup();
        tamper(&path3, "DELETE FROM media_blobs");
        let report = verify_path(&path3);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::MediaMissing {
                    sha256: JPEG_SHA.to_string()
                }
            })
        );
    }

    #[test]
    fn detects_seq_reorder() {
        let (_dir, path) = setup_with_entries(3);
        tamper(&path, "UPDATE entries SET seq=seq+100 WHERE seq IN (1,2)");
        tamper(
            &path,
            "UPDATE entries SET seq=103-seq WHERE seq IN (101,102)",
        );
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::PrevHashMismatch
            })
        );
    }

    #[test]
    fn rejects_reordered_keys_even_when_rehashed_and_invalid_json() {
        let (_dir, path) = setup_with_entries(1);
        let v = Vault::open(&path).unwrap();
        let entry = v.entries().unwrap().remove(0);
        let canon = &entry.payload_json;
        let inner = &canon[1..canon.len() - 1];
        let comma = inner.find(',').unwrap();
        let reordered = format!("{{{},{}}}", &inner[comma + 1..], &inner[..comma]);
        let new_hash = crate::chain::entry_hash(&entry.prev_hash, reordered.as_bytes());
        drop(v);
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE entries SET payload_json=?1, entry_hash=?2 WHERE seq=1",
            rusqlite::params![reordered, &new_hash[..]],
        )
        .unwrap();
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key='chain_head'",
            rusqlite::params![crate::chain::to_hex(&new_hash)],
        )
        .unwrap();
        drop(conn);
        let report = verify_path(&path);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::PayloadNotCanonical
            })
        );

        let (_dir2, path2) = setup();
        tamper(
            &path2,
            "UPDATE entries SET payload_json='not json' WHERE seq=1",
        );
        let report = verify_path(&path2);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::PayloadNotCanonical
            })
        );
    }

    #[test]
    fn detects_every_scalar_column_mismatch() {
        let cases = [
            ("UPDATE entries SET id='other-id' WHERE seq=1", "id"),
            ("UPDATE entries SET kind='note' WHERE seq=1", "kind"),
            ("UPDATE entries SET title='other' WHERE seq=1", "title"),
            ("UPDATE entries SET body='other' WHERE seq=1", "body"),
            (
                "UPDATE entries SET occurred_at=123 WHERE seq=1",
                "occurred_at",
            ),
            (
                "UPDATE entries SET recorded_at=1001 WHERE seq=1",
                "recorded_at",
            ),
            (
                "UPDATE entries SET supersedes_id='missing-id' WHERE seq=1",
                "supersedes_id",
            ),
        ];
        for (sql, field) in cases {
            let (_dir, path) = setup();
            tamper(&path, sql);
            let report = verify_path(&path);
            assert_eq!(
                report.first_failure,
                Some(ChainError {
                    seq: 1,
                    reason: VerifyFailure::ColumnMismatch { field }
                }),
                "field {field}"
            );
        }
    }

    #[test]
    fn unicode_and_control_characters_round_trip_and_verify() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let mut v = Vault::create(&path, 1).unwrap();
        let room_name = "Kitchen \"A\"\n\u{1} 😀";
        let room = v.add_room(room_name).unwrap();
        assert_eq!(room.name, room_name);
        let mut e = entry("Quote \" and \n newline \u{7} 😀 café 管理");
        e.body = "Body \"quotes\" \\ backslash \n \u{1} 😀".to_string();
        e.room_id = Some(room.id);
        e.media.push(AddMedia {
            bytes: JPEG_BYTES.to_vec(),
            filename: Some("tap.jpg".to_string()),
            exif_captured_at: None,
        });
        let appended = v.append_entry(e).unwrap();
        let report = v.verify().unwrap();
        assert!(report.ok);
        assert_eq!(report.entries_checked, 1);
        assert_eq!(report.media_checked, 1);
        let fetched = v.entries().unwrap();
        assert_eq!(
            fetched[0].payload["title"],
            "Quote \" and \n newline \u{7} 😀 café 管理"
        );
        assert_eq!(fetched[0].payload["room"], room_name);
        assert_eq!(fetched[0].entry_hash, appended.entry_hash);
    }

    #[test]
    fn renaming_room_does_not_fail_verification() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let mut v = Vault::create(&path, 1).unwrap();
        let kitchen = v.add_room("Kitchen").unwrap();
        let mut e = entry("Leaking tap");
        e.room_id = Some(kitchen.id.clone());
        v.append_entry(e).unwrap();
        v.rename_room(&kitchen.id, "Kitchenette").unwrap();
        let report = v.verify().unwrap();
        assert!(report.ok);
        assert_eq!(report.entries_checked, 1);
    }

    #[test]
    fn verify_does_not_mutate_vault() {
        let (_dir, path) = setup();
        let v = Vault::open(&path).unwrap();
        let head = v.chain_head_hex().unwrap();
        let before = v.entries().unwrap().len();
        assert!(v.verify().unwrap().ok);
        assert_eq!(v.chain_head_hex().unwrap(), head);
        assert_eq!(v.entries().unwrap().len(), before);
    }

    #[test]
    fn malformed_column_types_produce_verification_failure_not_error() {
        let cases = [
            (
                "UPDATE entries SET title=X'FF' WHERE seq=1",
                VerifyFailure::MalformedColumn { field: "title" },
            ),
            (
                "UPDATE entries SET title=123 WHERE seq=1",
                VerifyFailure::ColumnMismatch { field: "title" },
            ),
            (
                "UPDATE entries SET payload_json=X'FF' WHERE seq=1",
                VerifyFailure::MalformedColumn {
                    field: "payload_json",
                },
            ),
            (
                "UPDATE entries SET payload_json=CAST(X'FF' AS TEXT) WHERE seq=1",
                VerifyFailure::MalformedColumn {
                    field: "payload_json",
                },
            ),
            (
                "UPDATE entries SET occurred_at='garbage' WHERE seq=1",
                VerifyFailure::MalformedColumn {
                    field: "occurred_at",
                },
            ),
            (
                "UPDATE entries SET supersedes_id=X'FF' WHERE seq=1",
                VerifyFailure::MalformedColumn {
                    field: "supersedes_id",
                },
            ),
            (
                "UPDATE entries SET supersedes_id=123 WHERE seq=1",
                VerifyFailure::ColumnMismatch {
                    field: "supersedes_id",
                },
            ),
            (
                "UPDATE entries SET prev_hash='not a blob' WHERE seq=1",
                VerifyFailure::MalformedColumn { field: "prev_hash" },
            ),
            (
                "UPDATE entries SET entry_hash=zeroblob(4) WHERE seq=1",
                VerifyFailure::MalformedColumn {
                    field: "entry_hash",
                },
            ),
        ];
        for (sql, expected) in cases {
            let (_dir, path) = setup();
            tamper(&path, sql);
            let report = verify_path(&path);
            assert!(!report.ok, "{sql}");
            assert_eq!(
                report.first_failure,
                Some(ChainError {
                    seq: 1,
                    reason: expected
                }),
                "{sql}"
            );
        }

        let (_dir, path) = setup();
        tamper(&path, "UPDATE media_blobs SET bytes=123");
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure,
            Some(ChainError {
                seq: 1,
                reason: VerifyFailure::MediaHashMismatch {
                    sha256: JPEG_SHA.to_string()
                }
            })
        );
    }

    #[test]
    fn rejects_structurally_malformed_payloads_even_when_rehashed() {
        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload["schema"] = serde_json::json!("tenant-evidence/entry/v2");
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        let reason = report.first_failure.unwrap().reason;
        assert_eq!(reason.to_string(), "unsupported entry schema");

        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload["kind"] = serde_json::json!("bogus_kind");
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure.unwrap().reason.to_string(),
            "payload is malformed"
        );

        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload["room"] = serde_json::json!(123);
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure.unwrap().reason.to_string(),
            "payload is malformed"
        );

        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload["supersedes_id"] = serde_json::json!(5);
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure.unwrap().reason.to_string(),
            "payload is malformed"
        );

        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload.as_object_mut().unwrap().remove("media");
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure.unwrap().reason.to_string(),
            "payload is malformed"
        );

        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload["media"] = serde_json::json!("not an array");
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure.unwrap().reason.to_string(),
            "payload is malformed"
        );

        let (_dir, path) = setup_with_entries(1);
        rehash_single_entry_payload(&path, |payload| {
            payload["media"][0]["sha256"] = serde_json::json!("AB".repeat(32));
        });
        let report = verify_path(&path);
        assert!(!report.ok);
        assert_eq!(
            report.first_failure.unwrap().reason.to_string(),
            "payload is malformed"
        );
    }
}
