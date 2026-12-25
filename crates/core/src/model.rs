//! Domain types for tenant-evidence.

use crate::canonical::CanonicalError;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Condition,
    RepairRequest,
    Communication,
    Note,
}

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EntryKind::Condition => "condition",
            EntryKind::RepairRequest => "repair_request",
            EntryKind::Communication => "communication",
            EntryKind::Note => "note",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "condition" => Some(EntryKind::Condition),
            "repair_request" => Some(EntryKind::RepairRequest),
            "communication" => Some(EntryKind::Communication),
            "note" => Some(EntryKind::Note),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaRef {
    pub sha256: [u8; 32],
    pub mime: String,
    pub byte_len: u64,
    pub filename: Option<String>,
    pub exif_captured_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddMedia {
    pub bytes: Vec<u8>,
    pub filename: Option<String>,
    pub exif_captured_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    pub kind: EntryKind,
    pub room_id: Option<String>,
    pub title: String,
    pub body: String,
    pub occurred_at: Option<i64>,
    pub recorded_at: i64,
    pub supersedes_id: Option<String>,
    pub media: Vec<AddMedia>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub seq: i64,
    pub id: String,
    pub room_id: Option<String>,
    pub payload_json: String,
    pub payload: serde_json::Value,
    pub prev_hash: [u8; 32],
    pub entry_hash: [u8; 32],
    pub media: Vec<MediaRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub due_at: i64,
    pub completed_at: Option<i64>,
    pub entry_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainError {
    pub seq: i64,
    pub reason: VerifyFailure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyFailure {
    SeqGap { expected: i64, found: i64 },
    PrevHashMismatch,
    PayloadNotCanonical,
    UnsupportedSchema,
    MalformedPayload,
    HashMismatch,
    ColumnMismatch { field: &'static str },
    MalformedColumn { field: &'static str },
    ChainHeadMismatch,
    MediaMissing { sha256: String },
    MediaLengthMismatch { sha256: String },
    MediaHashMismatch { sha256: String },
    VerificationError(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    pub ok: bool,
    pub entries_checked: u64,
    pub media_checked: u64,
    pub chain_head: [u8; 32],
    pub first_failure: Option<ChainError>,
}

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("canonical json error: {0}")]
    Canonical(#[from] CanonicalError),
    #[error("unsupported media type (only JPEG, PNG and WebP photos are accepted)")]
    UnsupportedMedia,
    #[error("validation error: {0}")]
    Validation(String),
    #[error("room not found: {0}")]
    RoomNotFound(String),
    #[error("room is still used by entries: {0}")]
    RoomInUse(String),
    #[error("entry not found: {0}")]
    EntryNotFound(String),
    #[error("superseded entry not found: {0}")]
    SupersedesNotFound(String),
    #[error("media not found: {0:?}")]
    MediaNotFound([u8; 32]),
    #[error("vault already exists")]
    AlreadyExists,
    #[error("unsupported vault schema version: {0}")]
    UnsupportedSchema(String),
    #[error("corrupt vault: {0}")]
    CorruptVault(String),
    #[error("invalid hex value")]
    InvalidHex,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_kind_round_trips() {
        for kind in [
            EntryKind::Condition,
            EntryKind::RepairRequest,
            EntryKind::Communication,
            EntryKind::Note,
        ] {
            assert_eq!(EntryKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(EntryKind::parse("unknown"), None);
    }
}
