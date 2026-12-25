//! IPC DTOs for the desktop app (serialized camelCase across Tauri IPC).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tenant_evidence_core::{to_hex, Entry, MediaRef, Reminder, Room, VerificationReport};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewEntryInput {
    pub kind: String,
    pub room_id: Option<String>,
    pub title: String,
    pub body: String,
    pub occurred_at: Option<i64>,
    pub supersedes_id: Option<String>,
    #[serde(default)]
    pub media_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDraft {
    pub path: String,
    pub filename: Option<String>,
    pub mime: String,
    pub byte_len: u64,
    pub exif_captured_at: Option<i64>,
    pub preview_data_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaData {
    pub sha256: String,
    pub mime: String,
    pub byte_len: u64,
    pub data_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationView {
    pub ok: bool,
    pub entries_checked: u64,
    pub media_checked: u64,
    pub chain_head: String,
    pub failure_seq: Option<i64>,
    pub failure_reason: Option<String>,
}

impl VerificationView {
    pub fn from_report(report: &VerificationReport) -> Self {
        let (failure_seq, failure_reason) = match &report.first_failure {
            Some(failure) => (Some(failure.seq), Some(failure.reason.to_string())),
            None => (None, None),
        };
        Self {
            ok: report.ok,
            entries_checked: report.entries_checked,
            media_checked: report.media_checked,
            chain_head: to_hex(&report.chain_head),
            failure_seq,
            failure_reason,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub id: String,
    pub name: String,
    pub sort_order: i64,
}

impl From<Room> for RoomView {
    fn from(room: Room) -> Self {
        Self {
            id: room.id,
            name: room.name,
            sort_order: room.sort_order,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderView {
    pub id: String,
    pub title: String,
    pub due_at: i64,
    pub completed_at: Option<i64>,
    pub entry_id: Option<String>,
}

impl From<Reminder> for ReminderView {
    fn from(reminder: Reminder) -> Self {
        Self {
            id: reminder.id,
            title: reminder.title,
            due_at: reminder.due_at,
            completed_at: reminder.completed_at,
            entry_id: reminder.entry_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaView {
    pub sha256: String,
    pub mime: String,
    pub byte_len: u64,
    pub filename: Option<String>,
    pub exif_captured_at: Option<i64>,
}

impl From<MediaRef> for MediaView {
    fn from(media: MediaRef) -> Self {
        Self {
            sha256: to_hex(&media.sha256),
            mime: media.mime,
            byte_len: media.byte_len,
            filename: media.filename,
            exif_captured_at: media.exif_captured_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    pub seq: i64,
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub occurred_at: Option<i64>,
    pub recorded_at: i64,
    pub room: Option<String>,
    pub room_id: Option<String>,
    pub supersedes_id: Option<String>,
    pub prev_hash: String,
    pub entry_hash: String,
    pub media: Vec<MediaView>,
}

impl EntryView {
    /// Build the view from the authoritative payload, never from scalar columns.
    pub fn from_entry(entry: Entry) -> Self {
        let text = |key: &str| {
            entry
                .payload
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let optional_text = |key: &str| {
            entry
                .payload
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        Self {
            seq: entry.seq,
            id: entry.id,
            kind: text("kind"),
            title: text("title"),
            body: text("body"),
            occurred_at: entry.payload.get("occurred_at").and_then(Value::as_i64),
            recorded_at: entry
                .payload
                .get("recorded_at")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            room: optional_text("room"),
            room_id: entry.room_id,
            supersedes_id: optional_text("supersedes_id"),
            prev_hash: to_hex(&entry.prev_hash),
            entry_hash: to_hex(&entry.entry_hash),
            media: entry.media.into_iter().map(MediaView::from).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultInfo {
    pub path: String,
    pub vault_id: String,
    pub created_at: i64,
    pub entry_count: u64,
    pub chain_head: String,
    pub verification: VerificationView,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSnapshot {
    pub info: VaultInfo,
    pub rooms: Vec<RoomView>,
    pub entries: Vec<EntryView>,
    pub entries_error: Option<String>,
    pub reminders: Vec<ReminderView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummaryView {
    pub path: String,
    pub export_date: String,
    pub entry_count: u64,
    pub media_count: u64,
    pub chain_head: String,
    pub manifest_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultCopyView {
    pub path: String,
    pub filename: String,
    pub byte_len: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareExportView {
    pub archive_path: String,
    pub archive_filename: String,
    pub export_date: String,
    pub entry_count: u64,
    pub media_count: u64,
    pub chain_head: String,
    pub manifest_sha256: String,
}

impl From<tenant_evidence_evidence::PackSummary> for ExportSummaryView {
    fn from(summary: tenant_evidence_evidence::PackSummary) -> Self {
        Self {
            path: summary.path.to_string_lossy().into_owned(),
            export_date: summary.export_date,
            entry_count: summary.entry_count,
            media_count: summary.media_count,
            chain_head: summary.chain_head,
            manifest_sha256: summary.manifest_sha256,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tenant_evidence_core::{ChainError, VerifyFailure};

    #[test]
    fn verification_view_camel_case_and_failure_mapping() {
        let report = VerificationReport {
            ok: false,
            entries_checked: 3,
            media_checked: 1,
            chain_head: [0xab; 32],
            first_failure: Some(ChainError {
                seq: 2,
                reason: VerifyFailure::HashMismatch,
            }),
        };
        let view = VerificationView::from_report(&report);
        assert!(!view.ok);
        assert_eq!(view.entries_checked, 3);
        assert_eq!(view.media_checked, 1);
        assert_eq!(view.chain_head, "ab".repeat(32));
        assert_eq!(view.failure_seq, Some(2));
        assert_eq!(
            view.failure_reason.as_deref(),
            Some("entry hash does not match payload")
        );
        let value = serde_json::to_value(&view).unwrap();
        assert_eq!(value["entriesChecked"], 3);
        assert_eq!(value["mediaChecked"], 1);
        assert_eq!(value["chainHead"], "ab".repeat(32));
        assert_eq!(value["failureSeq"], 2);
        assert_eq!(value["failureReason"], "entry hash does not match payload");
        assert!(value.get("entries_checked").is_none());
    }

    #[test]
    fn entry_view_derives_fields_from_payload_and_serializes_camel_case() {
        let entry = Entry {
            seq: 1,
            id: "entry-1".into(),
            room_id: Some("room-1".into()),
            payload_json: "{}".into(),
            payload: serde_json::json!({
                "body": "payload body",
                "entry_id": "entry-1",
                "kind": "condition",
                "media": [],
                "occurred_at": 1234,
                "recorded_at": 5678,
                "room": "Kitchen",
                "schema": "tenant-evidence/entry/v1",
                "supersedes_id": "prior-id",
                "title": "Payload title"
            }),
            prev_hash: [0xab; 32],
            entry_hash: [0xcd; 32],
            media: vec![tenant_evidence_core::MediaRef {
                sha256: [0x11; 32],
                mime: "image/jpeg".into(),
                byte_len: 7,
                filename: Some("photo.jpg".into()),
                exif_captured_at: Some(42),
            }],
        };
        let view = EntryView::from_entry(entry);
        assert_eq!(view.kind, "condition");
        assert_eq!(view.title, "Payload title");
        assert_eq!(view.body, "payload body");
        assert_eq!(view.occurred_at, Some(1234));
        assert_eq!(view.recorded_at, 5678);
        assert_eq!(view.room.as_deref(), Some("Kitchen"));
        assert_eq!(view.room_id.as_deref(), Some("room-1"));
        assert_eq!(view.supersedes_id.as_deref(), Some("prior-id"));
        assert_eq!(view.prev_hash, "ab".repeat(32));
        assert_eq!(view.entry_hash, "cd".repeat(32));
        assert_eq!(view.media[0].sha256, "11".repeat(32));
        let value = serde_json::to_value(&view).unwrap();
        assert_eq!(value["roomId"], "room-1");
        assert_eq!(value["occurredAt"], 1234);
        assert_eq!(value["recordedAt"], 5678);
        assert_eq!(value["supersedesId"], "prior-id");
        assert_eq!(value["entryHash"], "cd".repeat(32));
        assert_eq!(value["prevHash"], "ab".repeat(32));
        assert_eq!(value["media"][0]["byteLen"], 7);
        assert_eq!(value["media"][0]["exifCapturedAt"], 42);
        assert!(value.get("room_id").is_none());
        assert!(value.get("byte_len").is_none());
    }

    #[test]
    fn room_view_serializes_camel_case() {
        let value = serde_json::to_value(RoomView {
            id: "r1".into(),
            name: "Kitchen".into(),
            sort_order: 0,
        })
        .unwrap();
        assert_eq!(value["id"], "r1");
        assert_eq!(value["name"], "Kitchen");
        assert_eq!(value["sortOrder"], 0);
        assert!(value.get("sort_order").is_none());
    }

    #[test]
    fn export_summary_view_serializes_camel_case() {
        let summary = tenant_evidence_evidence::PackSummary {
            path: std::path::PathBuf::from("/tmp/exports/evidence-pack-2026-12-25"),
            export_date: "2026-12-25".to_string(),
            entry_count: 2,
            media_count: 1,
            chain_head: "ab".repeat(32),
            manifest_sha256: "cd".repeat(32),
        };
        let value = serde_json::to_value(ExportSummaryView::from(summary)).unwrap();
        assert_eq!(value["path"], "/tmp/exports/evidence-pack-2026-12-25");
        assert_eq!(value["exportDate"], "2026-12-25");
        assert_eq!(value["entryCount"], 2);
        assert_eq!(value["mediaCount"], 1);
        assert_eq!(value["chainHead"], "ab".repeat(32));
        assert_eq!(value["manifestSha256"], "cd".repeat(32));
        assert!(value.get("export_date").is_none());
        assert!(value.get("entry_count").is_none());
        assert!(value.get("manifest_sha256").is_none());
    }

    #[test]
    fn vault_copy_and_share_export_views_serialize_camel_case() {
        let copy = VaultCopyView {
            path: "/cache/share/tenant-evidence-vault-1234abcd.sqlite3".into(),
            filename: "tenant-evidence-vault-1234abcd.sqlite3".into(),
            byte_len: 4096,
        };
        let value = serde_json::to_value(copy).unwrap();
        assert_eq!(
            value["path"],
            "/cache/share/tenant-evidence-vault-1234abcd.sqlite3"
        );
        assert_eq!(value["filename"], "tenant-evidence-vault-1234abcd.sqlite3");
        assert_eq!(value["byteLen"], 4096);
        assert!(value.get("byte_len").is_none());

        let share = ShareExportView {
            archive_path: "/cache/share/evidence-pack-2026-12-25.zip".into(),
            archive_filename: "evidence-pack-2026-12-25.zip".into(),
            export_date: "2026-12-25".into(),
            entry_count: 2,
            media_count: 1,
            chain_head: "ab".repeat(32),
            manifest_sha256: "cd".repeat(32),
        };
        let value = serde_json::to_value(share).unwrap();
        assert_eq!(
            value["archivePath"],
            "/cache/share/evidence-pack-2026-12-25.zip"
        );
        assert_eq!(value["archiveFilename"], "evidence-pack-2026-12-25.zip");
        assert_eq!(value["exportDate"], "2026-12-25");
        assert_eq!(value["entryCount"], 2);
        assert_eq!(value["mediaCount"], 1);
        assert_eq!(value["chainHead"], "ab".repeat(32));
        assert_eq!(value["manifestSha256"], "cd".repeat(32));
        assert!(value.get("archive_path").is_none());
        assert!(value.get("archive_filename").is_none());
        assert!(value.get("export_date").is_none());
        assert!(value.get("entry_count").is_none());
        assert!(value.get("media_count").is_none());
        assert!(value.get("chain_head").is_none());
        assert!(value.get("manifest_sha256").is_none());
    }
}
