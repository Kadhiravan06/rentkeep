//! Evidence pack manifest v1: build, canonical serialize and strict parse.

use crate::error::EvidenceError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tenant_evidence_core::{
    canonical_json, from_hex_32, to_hex, validate_payload_shape, PayloadShapeError, Vault,
    GENESIS_PREV_HASH,
};

pub const PACK_FORMAT: &str = "tenant-evidence-pack/v1";
pub const MANIFEST_FILE: &str = "manifest.json";
pub const PDF_FILE: &str = "evidence-pack.pdf";
pub const MEDIA_DIR: &str = "media";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    pub format: String,
    pub export_date: String,
    pub vault_id: String,
    pub chain_head: String,
    pub entry_count: u64,
    pub entries: Vec<PackEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackEntry {
    pub seq: i64,
    pub id: String,
    pub entry_hash: String,
    pub prev_hash: String,
    pub payload: Value,
    pub media: Vec<PackMedia>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackMedia {
    pub sha256: String,
    pub file: String,
    pub mime: String,
    pub byte_len: u64,
}

pub fn validate_export_date(date: &str) -> Result<(), EvidenceError> {
    let invalid = || EvidenceError::InvalidExportDate(date.to_string());
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(invalid());
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return Err(invalid());
    }
    let year: u32 = date[..4].parse().map_err(|_| invalid())?;
    let month: u32 = date[5..7].parse().map_err(|_| invalid())?;
    let day: u32 = date[8..].parse().map_err(|_| invalid())?;
    if year == 0 || !(1..=12).contains(&month) {
        return Err(invalid());
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(invalid()),
    };
    if day == 0 || day > max_day {
        return Err(invalid());
    }
    Ok(())
}

pub fn is_lower_hex_32(s: &str) -> bool {
    s.len() == 64
        && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && from_hex_32(s).is_some()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    to_hex(&digest)
}

pub fn build_manifest(vault: &Vault, export_date: &str) -> Result<PackManifest, EvidenceError> {
    validate_export_date(export_date)?;
    let vault_entries = vault.entries()?;
    let mut entries = Vec::with_capacity(vault_entries.len());
    for entry in &vault_entries {
        validate_payload_shape(&entry.payload).map_err(|shape| {
            let reason = match shape {
                PayloadShapeError::UnsupportedSchema => "has an unsupported schema",
                PayloadShapeError::Malformed => "is malformed",
            };
            EvidenceError::InvalidManifest(format!("entry {} payload {reason}", entry.seq))
        })?;
        let payload_media = entry
            .payload
            .get("media")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                EvidenceError::InvalidManifest(format!(
                    "entry {} payload has no media array",
                    entry.seq
                ))
            })?;
        let mut media = Vec::with_capacity(payload_media.len());
        for item in payload_media {
            let sha256 = item
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    EvidenceError::InvalidManifest(format!(
                        "entry {} payload media item has no sha256",
                        entry.seq
                    ))
                })?
                .to_string();
            if !is_lower_hex_32(&sha256) {
                return Err(EvidenceError::InvalidManifest(format!(
                    "entry {} payload media sha256 is not lowercase hex",
                    entry.seq
                )));
            }
            let mime = item
                .get("mime")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    EvidenceError::InvalidManifest(format!(
                        "entry {} payload media item has no mime",
                        entry.seq
                    ))
                })?
                .to_string();
            let byte_len = item
                .get("byte_len")
                .and_then(Value::as_u64)
                .ok_or_else(|| {
                    EvidenceError::InvalidManifest(format!(
                        "entry {} payload media item has no byte_len",
                        entry.seq
                    ))
                })?;
            media.push(PackMedia {
                file: format!("{MEDIA_DIR}/{sha256}"),
                sha256,
                mime,
                byte_len,
            });
        }
        entries.push(PackEntry {
            seq: entry.seq,
            id: entry.id.clone(),
            entry_hash: to_hex(&entry.entry_hash),
            prev_hash: to_hex(&entry.prev_hash),
            payload: entry.payload.clone(),
            media,
        });
    }
    let chain_head = vault_entries
        .last()
        .map(|entry| to_hex(&entry.entry_hash))
        .unwrap_or_else(|| to_hex(&GENESIS_PREV_HASH));
    Ok(PackManifest {
        format: PACK_FORMAT.to_string(),
        export_date: export_date.to_string(),
        vault_id: vault.vault_id()?,
        chain_head,
        entry_count: entries.len() as u64,
        entries,
    })
}

pub fn manifest_bytes(manifest: &PackManifest) -> Result<Vec<u8>, EvidenceError> {
    let value = serde_json::to_value(manifest)?;
    Ok(canonical_json(&value)?)
}

pub fn parse_manifest(bytes: &[u8]) -> Result<PackManifest, EvidenceError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|err| EvidenceError::InvalidManifest(format!("invalid JSON: {err}")))?;
    let canonical = canonical_json(&value)
        .map_err(|err| EvidenceError::InvalidManifest(format!("invalid values: {err}")))?;
    if canonical != bytes {
        return Err(EvidenceError::InvalidManifest(
            "manifest.json is not canonical JSON".into(),
        ));
    }
    let manifest: PackManifest = serde_json::from_value(value)
        .map_err(|err| EvidenceError::InvalidManifest(format!("schema error: {err}")))?;
    validate_manifest_fields(&manifest).map_err(EvidenceError::InvalidManifest)?;
    Ok(manifest)
}

fn validate_manifest_fields(manifest: &PackManifest) -> Result<(), String> {
    if manifest.format != PACK_FORMAT {
        return Err(format!("unsupported format: {}", manifest.format));
    }
    validate_export_date(&manifest.export_date)
        .map_err(|_| format!("invalid export_date: {}", manifest.export_date))?;
    if manifest.vault_id.trim().is_empty() {
        return Err("vault_id is missing".into());
    }
    if !is_lower_hex_32(&manifest.chain_head) {
        return Err("chain_head is not lowercase 64-char hex".into());
    }
    if manifest.entry_count != manifest.entries.len() as u64 {
        return Err("entry_count does not match entries length".into());
    }
    for entry in &manifest.entries {
        if entry.seq < 1 {
            return Err("entry seq must be at least 1".into());
        }
        if entry.id.trim().is_empty() {
            return Err(format!("entry {} id is missing", entry.seq));
        }
        if !is_lower_hex_32(&entry.entry_hash) {
            return Err(format!(
                "entry {} entry_hash is not lowercase 64-char hex",
                entry.seq
            ));
        }
        if !is_lower_hex_32(&entry.prev_hash) {
            return Err(format!(
                "entry {} prev_hash is not lowercase 64-char hex",
                entry.seq
            ));
        }
        if !entry.payload.is_object() {
            return Err(format!("entry {} payload is not an object", entry.seq));
        }
        for item in &entry.media {
            if !is_lower_hex_32(&item.sha256) {
                return Err(format!(
                    "entry {} media sha256 is not lowercase 64-char hex",
                    entry.seq
                ));
            }
            let expected_file = format!("{MEDIA_DIR}/{}", item.sha256);
            if item.file != expected_file {
                return Err(format!(
                    "entry {} media file path is invalid: {}",
                    entry.seq, item.file
                ));
            }
            if item.mime.trim().is_empty() {
                return Err(format!("entry {} media mime is missing", entry.seq));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use tenant_evidence_core::{canonical_json, AddMedia, EntryKind, NewEntry, Vault, VaultError};

    const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    const JPEG_SHA: &str = "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184";

    fn temp_vault() -> (tempfile::TempDir, PathBuf, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.sqlite3");
        let vault = Vault::create(&path, 1_000).unwrap();
        (dir, path, vault)
    }

    fn entry(title: &str, body: &str, room_id: Option<String>, media: Vec<AddMedia>) -> NewEntry {
        NewEntry {
            kind: EntryKind::Condition,
            room_id,
            title: title.to_string(),
            body: body.to_string(),
            occurred_at: Some(1_798_038_043_000),
            recorded_at: 1_798_038_100_000,
            supersedes_id: None,
            media,
        }
    }

    #[test]
    fn validates_strict_export_dates() {
        for good in ["2026-12-25", "2024-02-29", "2000-02-29"] {
            assert!(validate_export_date(good).is_ok(), "{good}");
        }
        for bad in [
            "2026-02-29",
            "1900-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-12-00",
            "2026-12-32",
            "2026-1-01",
            "26-01-01",
            "2026-12-25\n",
            "",
            "garbage",
        ] {
            assert!(
                matches!(
                    validate_export_date(bad),
                    Err(EvidenceError::InvalidExportDate(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn builds_and_parses_canonical_manifest_for_entries_with_media() {
        let (_dir, _path, mut vault) = temp_vault();
        let kitchen = vault.add_room("Kitchen").unwrap();
        vault
            .append_entry(entry(
                "Leaking tap",
                "Kitchen tap drips",
                Some(kitchen.id.clone()),
                vec![AddMedia {
                    bytes: JPEG_BYTES.to_vec(),
                    filename: Some("tap.jpg".to_string()),
                    exif_captured_at: None,
                }],
            ))
            .unwrap();
        vault
            .append_entry(entry("Fix tap", "Please repair", None, vec![]))
            .unwrap();

        let manifest = build_manifest(&vault, "2026-12-25").unwrap();
        assert_eq!(manifest.format, PACK_FORMAT);
        assert_eq!(manifest.export_date, "2026-12-25");
        assert_eq!(manifest.vault_id, vault.vault_id().unwrap());
        assert_eq!(manifest.entry_count, 2);
        assert_eq!(manifest.chain_head, vault.chain_head_hex().unwrap());
        assert_eq!(
            manifest.entries.iter().map(|e| e.seq).collect::<Vec<_>>(),
            vec![1, 2]
        );

        let vault_entries = vault.entries().unwrap();
        assert_eq!(manifest.entries.len(), 2);
        for (packed, stored) in manifest.entries.iter().zip(vault_entries.iter()) {
            assert_eq!(packed.id, stored.id);
            assert_eq!(
                packed.entry_hash,
                tenant_evidence_core::to_hex(&stored.entry_hash)
            );
            assert_eq!(
                packed.prev_hash,
                tenant_evidence_core::to_hex(&stored.prev_hash)
            );
            assert_eq!(packed.payload, stored.payload);
        }
        assert_eq!(manifest.entries[0].media.len(), 1);
        let media = &manifest.entries[0].media[0];
        assert_eq!(media.sha256, JPEG_SHA);
        assert_eq!(media.file, format!("media/{JPEG_SHA}"));
        assert_eq!(media.mime, "image/jpeg");
        assert_eq!(media.byte_len, 7);

        let bytes = manifest_bytes(&manifest).unwrap();
        assert_eq!(
            bytes,
            canonical_json(&serde_json::to_value(&manifest).unwrap()).unwrap()
        );
        assert!(bytes.starts_with(b"{\"chain_head\":"));
        assert!(!bytes.contains(&b'\n'));
        assert_eq!(parse_manifest(&bytes).unwrap(), manifest);

        let empty_dir = tempfile::tempdir().unwrap();
        let empty_path = empty_dir.path().join("empty.sqlite3");
        let empty_vault = Vault::create(&empty_path, 1_000).unwrap();
        let empty_manifest = build_manifest(&empty_vault, "2026-12-25").unwrap();
        assert_eq!(empty_manifest.entry_count, 0);
        assert!(empty_manifest.entries.is_empty());
        assert_eq!(empty_manifest.chain_head, "0".repeat(64));
        let empty_bytes = manifest_bytes(&empty_manifest).unwrap();
        assert_eq!(parse_manifest(&empty_bytes).unwrap(), empty_manifest);
    }

    #[test]
    fn preserves_unicode_and_control_characters_in_payload() {
        let (_dir, _path, mut vault) = temp_vault();
        let tricky = "Quote \" and \n \u{1} 😀 café 管理";
        let room = vault.add_room(tricky).unwrap();
        vault
            .append_entry(entry(
                tricky,
                "Body \\ backslash \t tab",
                Some(room.id),
                vec![],
            ))
            .unwrap();
        let manifest = build_manifest(&vault, "2026-12-25").unwrap();
        let bytes = manifest_bytes(&manifest).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains("😀"));
        assert!(text.contains("\\u0001"));
        let parsed = parse_manifest(&bytes).unwrap();
        assert_eq!(parsed, manifest);
        assert_eq!(parsed.entries[0].payload["title"], tricky);
        assert_eq!(parsed.entries[0].payload["room"], tricky);
    }

    #[test]
    fn parse_rejects_noncanonical_invalid_and_missing_fields() {
        let (_dir, _path, mut vault) = temp_vault();
        vault
            .append_entry(entry(
                "Leaking tap",
                "Kitchen tap drips",
                None,
                vec![AddMedia {
                    bytes: JPEG_BYTES.to_vec(),
                    filename: None,
                    exif_captured_at: None,
                }],
            ))
            .unwrap();
        let manifest = build_manifest(&vault, "2026-12-25").unwrap();
        let bytes = manifest_bytes(&manifest).unwrap();
        let base: Value = serde_json::from_slice(&bytes).unwrap();

        let pretty = serde_json::to_vec_pretty(&base).unwrap();
        assert!(matches!(
            parse_manifest(&pretty),
            Err(EvidenceError::InvalidManifest(_))
        ));
        let canonical_text = std::str::from_utf8(&bytes).unwrap();
        let format_value = base["format"].as_str().unwrap();
        let reordered_bytes =
            format!("{{\"format\":\"{format_value}\",{}", &canonical_text[1..]).into_bytes();
        assert!(matches!(
            parse_manifest(&reordered_bytes),
            Err(EvidenceError::InvalidManifest(_))
        ));
        assert!(matches!(
            parse_manifest(b"not json"),
            Err(EvidenceError::InvalidManifest(_))
        ));
        assert!(matches!(
            parse_manifest(&[0xff, 0xfe]),
            Err(EvidenceError::InvalidManifest(_))
        ));

        let canonical = |value: &Value| canonical_json(value).unwrap();
        let mut cases: Vec<(&str, Value)> = Vec::new();
        let mut v = base.clone();
        v["format"] = json!("tenant-evidence-pack/v2");
        cases.push(("format", v));
        let mut v = base.clone();
        v["export_date"] = json!("2026-02-29");
        cases.push(("date", v));
        let mut v = base.clone();
        v["chain_head"] = json!("AB".repeat(32));
        cases.push(("chain_head uppercase", v));
        let mut v = base.clone();
        v["entries"][0]["entry_hash"] = json!("AB".repeat(32));
        cases.push(("entry_hash uppercase", v));
        let mut v = base.clone();
        v["entry_count"] = json!(99);
        cases.push(("entry_count", v));
        let mut v = base.clone();
        v.as_object_mut().unwrap().remove("format");
        cases.push(("missing format", v));
        let mut v = base.clone();
        v["extra"] = json!(1);
        cases.push(("extra field", v));
        let mut v = base.clone();
        v["entries"][0]["media"][0]["file"] = json!("media/../evil");
        cases.push(("media traversal", v));
        let mut v = base.clone();
        v["entries"][0]["media"][0]["sha256"] = json!("AB".repeat(32));
        cases.push(("media sha uppercase", v));
        let mut v = base.clone();
        v["entries"][0]["media"][0]["byte_len"] = json!(-1);
        cases.push(("negative byte_len", v));
        let mut v = base.clone();
        v["entries"][0]["seq"] = json!(0);
        cases.push(("seq zero", v));
        let mut v = base.clone();
        v["vault_id"] = json!("");
        cases.push(("empty vault id", v));
        let mut v = base.clone();
        v["entries"][0]["payload"] = json!("text");
        cases.push(("payload not object", v));
        cases.push(("manifest not object", json!([])));
        let mut v = base.clone();
        v["entries"][0]["media"][0]["byte_len"] = json!(1.5);
        cases.push(("float byte_len", v));

        for (name, value) in cases {
            let raw = if name == "float byte_len" {
                serde_json::to_vec(&value).unwrap()
            } else {
                canonical(&value)
            };
            assert!(
                matches!(parse_manifest(&raw), Err(EvidenceError::InvalidManifest(_))),
                "{name}"
            );
        }

        assert!(matches!(
            build_manifest(&vault, "2026-02-29"),
            Err(EvidenceError::InvalidExportDate(_))
        ));
    }

    #[test]
    fn sha256_hex_known_vector() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_lower_hex_32(&sha256_hex(b"abc")));
        assert!(!is_lower_hex_32(&sha256_hex(b"abc").to_uppercase()));
        assert!(!is_lower_hex_32("00"));
    }

    #[test]
    fn exported_evidence_types_are_reachable() {
        let _: Option<PackEntry> = None;
        let _: Option<PackMedia> = None;
        let _ = VaultError::Validation(String::new());
    }
}
