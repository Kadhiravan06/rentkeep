//! Vault verification: chain, canonical payloads, columns and media.

use crate::canonical::canonical_json;
use crate::chain::{entry_hash, from_hex_32, GENESIS_PREV_HASH};
use crate::model::{ChainError, VaultError, VerificationReport, VerifyFailure};
use crate::store::Vault;
use rusqlite::OptionalExtension;
use serde_json::Value;
use sha2::{Digest, Sha256};

struct RawEntry {
    seq: i64,
    id: String,
    kind: String,
    title: String,
    body: String,
    occurred_at: Option<i64>,
    recorded_at: i64,
    payload_json: String,
    prev_hash: Vec<u8>,
    entry_hash: Vec<u8>,
    supersedes_id: Option<String>,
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
                    id: row.get(1)?,
                    kind: row.get(2)?,
                    title: row.get(3)?,
                    body: row.get(4)?,
                    occurred_at: row.get(5)?,
                    recorded_at: row.get(6)?,
                    payload_json: row.get(7)?,
                    prev_hash: row.get(8)?,
                    entry_hash: row.get(9)?,
                    supersedes_id: row.get(10)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut expected_prev = GENESIS_PREV_HASH;
        let mut entries_checked: u64 = 0;
        let mut media_checked: u64 = 0;

        for (expected_seq, row) in (1_i64..).zip(raw) {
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
            if row.prev_hash.as_slice() != expected_prev.as_slice() {
                return Ok(fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::PrevHashMismatch,
                ));
            }
            let payload: Value = match serde_json::from_str(&row.payload_json) {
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
            if canon != row.payload_json.as_bytes() {
                return Ok(fail(
                    entries_checked,
                    media_checked,
                    expected_prev,
                    row.seq,
                    VerifyFailure::PayloadNotCanonical,
                ));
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
            if payload.get("entry_id").and_then(Value::as_str) != Some(row.id.as_str()) {
                return Ok(mismatch("id"));
            }
            if payload.get("kind").and_then(Value::as_str) != Some(row.kind.as_str()) {
                return Ok(mismatch("kind"));
            }
            if payload.get("title").and_then(Value::as_str) != Some(row.title.as_str()) {
                return Ok(mismatch("title"));
            }
            if payload.get("body").and_then(Value::as_str) != Some(row.body.as_str()) {
                return Ok(mismatch("body"));
            }
            let payload_occurred = match payload.get("occurred_at") {
                Some(Value::Null) => Some(None),
                Some(v) => v.as_i64().map(Some),
                None => None,
            };
            if payload_occurred != Some(row.occurred_at) {
                return Ok(mismatch("occurred_at"));
            }
            if payload.get("recorded_at").and_then(Value::as_i64) != Some(row.recorded_at) {
                return Ok(mismatch("recorded_at"));
            }
            let payload_supersedes = match payload.get("supersedes_id") {
                Some(Value::Null) => Some(None),
                Some(Value::String(s)) => Some(Some(s.as_str())),
                _ => None,
            };
            if payload_supersedes != Some(row.supersedes_id.as_deref()) {
                return Ok(mismatch("supersedes_id"));
            }

            let computed = entry_hash(&expected_prev, &canon);
            if row.entry_hash.as_slice() != computed.as_slice() {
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
                    let stored: Option<Vec<u8>> = self
                        .conn
                        .query_row(
                            "SELECT bytes FROM media_blobs WHERE sha256=?1",
                            rusqlite::params![&sha[..]],
                            |r| r.get(0),
                        )
                        .optional()?;
                    let bytes = match stored {
                        Some(b) => b,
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
                entries_checked as i64,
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
            VerifyFailure::HashMismatch => write!(f, "entry hash does not match payload"),
            VerifyFailure::ColumnMismatch { field } => {
                write!(f, "stored column '{field}' does not match payload")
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
                seq: 1,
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
}
