//! Entry payload construction and hash-chain primitives.

use crate::canonical::canonical_json;
use crate::model::{EntryKind, MediaRef, NewEntry, VaultError};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const GENESIS_PREV_HASH: [u8; 32] = [0u8; 32];
pub const HASH_DOMAIN: &[u8] = b"tenant-evidence/entry/v1\n";
pub const ENTRY_SCHEMA: &str = "tenant-evidence/entry/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadShapeError {
    UnsupportedSchema,
    Malformed,
}

fn is_lower_hex_32(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Validate the v1 entry payload schema and shape shared by vault and pack verification.
pub fn validate_payload_shape(payload: &Value) -> Result<(), PayloadShapeError> {
    let Some(map) = payload.as_object() else {
        return Err(PayloadShapeError::Malformed);
    };
    if map.get("schema").and_then(Value::as_str) != Some(ENTRY_SCHEMA) {
        return Err(PayloadShapeError::UnsupportedSchema);
    }
    if map.get("entry_id").and_then(Value::as_str).is_none() {
        return Err(PayloadShapeError::Malformed);
    }
    match map.get("kind").and_then(Value::as_str) {
        Some(kind) if EntryKind::parse(kind).is_some() => {}
        _ => return Err(PayloadShapeError::Malformed),
    }
    for key in ["title", "body"] {
        if map.get(key).and_then(Value::as_str).is_none() {
            return Err(PayloadShapeError::Malformed);
        }
    }
    if map.get("recorded_at").and_then(Value::as_i64).is_none() {
        return Err(PayloadShapeError::Malformed);
    }
    let occurred_ok = match map.get("occurred_at") {
        Some(Value::Null) => true,
        Some(value) => value.as_i64().is_some(),
        None => false,
    };
    if !occurred_ok {
        return Err(PayloadShapeError::Malformed);
    }
    for key in ["room", "supersedes_id"] {
        if !matches!(map.get(key), Some(Value::Null | Value::String(_))) {
            return Err(PayloadShapeError::Malformed);
        }
    }
    let Some(media) = map.get("media").and_then(Value::as_array) else {
        return Err(PayloadShapeError::Malformed);
    };
    for item in media {
        let Some(item) = item.as_object() else {
            return Err(PayloadShapeError::Malformed);
        };
        let Some(sha) = item.get("sha256").and_then(Value::as_str) else {
            return Err(PayloadShapeError::Malformed);
        };
        if !is_lower_hex_32(sha) {
            return Err(PayloadShapeError::Malformed);
        }
        let Some(mime) = item.get("mime").and_then(Value::as_str) else {
            return Err(PayloadShapeError::Malformed);
        };
        if mime.trim().is_empty() {
            return Err(PayloadShapeError::Malformed);
        }
        if item.get("byte_len").and_then(Value::as_u64).is_none() {
            return Err(PayloadShapeError::Malformed);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedEntry {
    pub payload: Value,
    pub payload_bytes: Vec<u8>,
    pub media: Vec<MediaRef>,
    pub media_bytes: Vec<Vec<u8>>,
}

pub fn detect_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn from_hex_32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let bytes = s.as_bytes();
    let nibble = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = nibble(bytes[i * 2])?;
        let lo = nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

pub fn prepare_entry(
    new: &NewEntry,
    room_name: Option<&str>,
    id: &str,
) -> Result<PreparedEntry, VaultError> {
    let mut media: Vec<MediaRef> = Vec::with_capacity(new.media.len());
    let mut media_bytes: Vec<Vec<u8>> = Vec::with_capacity(new.media.len());
    for item in &new.media {
        let mime = detect_image_mime(&item.bytes).ok_or(VaultError::UnsupportedMedia)?;
        let sha256: [u8; 32] = Sha256::digest(&item.bytes).into();
        media.push(MediaRef {
            sha256,
            mime: mime.to_string(),
            byte_len: item.bytes.len() as u64,
            filename: item.filename.clone(),
            exif_captured_at: item.exif_captured_at,
        });
        media_bytes.push(item.bytes.clone());
    }
    let mut pairs: Vec<(MediaRef, Vec<u8>)> = media.into_iter().zip(media_bytes).collect();
    pairs.sort_by_key(|(m, _)| to_hex(&m.sha256));
    pairs.dedup_by_key(|(m, _)| m.sha256);
    let (media, media_bytes): (Vec<MediaRef>, Vec<Vec<u8>>) = pairs.into_iter().unzip();

    let media_json: Vec<Value> = media
        .iter()
        .map(|m| {
            json!({
                "byte_len": m.byte_len,
                "mime": m.mime,
                "sha256": to_hex(&m.sha256),
            })
        })
        .collect();

    let payload = json!({
        "body": new.body,
        "entry_id": id,
        "kind": new.kind.as_str(),
        "media": media_json,
        "occurred_at": new.occurred_at,
        "recorded_at": new.recorded_at,
        "room": room_name,
        "schema": ENTRY_SCHEMA,
        "supersedes_id": new.supersedes_id,
        "title": new.title,
    });
    let payload_bytes = canonical_json(&payload)?;
    Ok(PreparedEntry {
        payload,
        payload_bytes,
        media,
        media_bytes,
    })
}

pub fn entry_hash(prev_hash: &[u8; 32], payload_bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(HASH_DOMAIN);
    hasher.update(prev_hash);
    hasher.update(payload_bytes);
    hasher.finalize().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AddMedia, EntryKind};

    const ID: &str = "00000000-0000-4000-8000-000000000001";
    const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

    fn new_entry() -> NewEntry {
        NewEntry {
            kind: EntryKind::RepairRequest,
            room_id: Some("r1".to_string()),
            title: "Leaking tap".to_string(),
            body: "Kitchen tap drips".to_string(),
            occurred_at: None,
            recorded_at: 1_798_038_043_000,
            supersedes_id: None,
            media: vec![],
        }
    }

    #[test]
    fn payload_vector_is_pinned() {
        let p = prepare_entry(&new_entry(), Some("Kitchen"), ID).unwrap();
        assert_eq!(
            std::str::from_utf8(&p.payload_bytes).unwrap(),
            r#"{"body":"Kitchen tap drips","entry_id":"00000000-0000-4000-8000-000000000001","kind":"repair_request","media":[],"occurred_at":null,"recorded_at":1798038043000,"room":"Kitchen","schema":"tenant-evidence/entry/v1","supersedes_id":null,"title":"Leaking tap"}"#
        );
        assert_eq!(
            to_hex(&entry_hash(&GENESIS_PREV_HASH, &p.payload_bytes)),
            "a4cfe44227a0cbb9599bd4e2d9b656e558d1bf3b4c8638eedf2af3a748e22a1b"
        );
    }

    #[test]
    fn hash_depends_on_prev_hash() {
        let p = prepare_entry(&new_entry(), Some("Kitchen"), ID).unwrap();
        let mut prev = GENESIS_PREV_HASH;
        prev[0] = 1;
        assert_ne!(
            entry_hash(&GENESIS_PREV_HASH, &p.payload_bytes),
            entry_hash(&prev, &p.payload_bytes)
        );
    }

    #[test]
    fn detects_supported_image_magic_bytes() {
        assert_eq!(
            detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("image/jpeg")
        );
        assert_eq!(
            detect_image_mime(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
            Some("image/png")
        );
        assert_eq!(
            detect_image_mime(b"RIFF\x00\x00\x00\x00WEBP"),
            Some("image/webp")
        );
        assert_eq!(detect_image_mime(b"hello"), None);
    }

    #[test]
    fn rejects_empty_and_truncated_image_magic() {
        assert_eq!(detect_image_mime(&[]), None);
        assert_eq!(detect_image_mime(&[0xFF, 0xD8]), None);
        assert_eq!(detect_image_mime(&[0x89, 0x50, 0x4E, 0x47]), None);
        assert_eq!(
            detect_image_mime(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A]),
            None
        );
        assert_eq!(detect_image_mime(b"RIFF\x00\x00\x00\x00WEB"), None);
        assert_eq!(detect_image_mime(b"RIFF\x00\x00\x00\x00"), None);
        let mut e = new_entry();
        e.media = vec![AddMedia {
            bytes: vec![],
            filename: None,
            exif_captured_at: None,
        }];
        assert!(matches!(
            prepare_entry(&e, None, ID),
            Err(VaultError::UnsupportedMedia)
        ));
    }

    #[test]
    fn unicode_and_control_characters_hash_deterministically() {
        let mut e = new_entry();
        e.title = "Quote \" and \n newline \u{7} 😀 café 管理".to_string();
        e.body = "Body \"quotes\" \\ backslash \n \u{1} 😀".to_string();
        let first = prepare_entry(&e, Some("Kitchen \"A\"\n\u{1} 😀"), ID).unwrap();
        let second = prepare_entry(&e, Some("Kitchen \"A\"\n\u{1} 😀"), ID).unwrap();
        assert_eq!(first.payload_bytes, second.payload_bytes);
        assert_eq!(
            entry_hash(&GENESIS_PREV_HASH, &first.payload_bytes),
            entry_hash(&GENESIS_PREV_HASH, &second.payload_bytes)
        );
        assert_eq!(first.payload_bytes, canonical_json(&first.payload).unwrap());
        assert_eq!(
            first.payload["title"],
            "Quote \" and \n newline \u{7} 😀 café 管理"
        );
        assert_eq!(
            first.payload["body"],
            "Body \"quotes\" \\ backslash \n \u{1} 😀"
        );
        assert_eq!(first.payload["room"], "Kitchen \"A\"\n\u{1} 😀");
    }

    #[test]
    fn hex_round_trips_and_rejects_bad_input() {
        let bytes: [u8; 32] = std::array::from_fn(|i| i as u8);
        assert_eq!(
            to_hex(&bytes),
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
        );
        assert_eq!(from_hex_32(&to_hex(&bytes)), Some(bytes));
        assert_eq!(from_hex_32("zz"), None);
        assert_eq!(from_hex_32("00"), None);
    }

    #[test]
    fn prepare_entry_hashes_and_sorts_media() {
        let mut e = new_entry();
        e.media = vec![
            AddMedia {
                bytes: JPEG_BYTES.to_vec(),
                filename: Some("tap.jpg".to_string()),
                exif_captured_at: Some(1_700_000_000_000),
            },
            AddMedia {
                bytes: JPEG_BYTES.to_vec(),
                filename: Some("duplicate.jpg".to_string()),
                exif_captured_at: None,
            },
        ];
        let p = prepare_entry(&e, Some("Kitchen"), ID).unwrap();
        assert_eq!(p.media.len(), 1);
        assert_eq!(p.media[0].mime, "image/jpeg");
        assert_eq!(p.media[0].byte_len, JPEG_BYTES.len() as u64);
        assert_eq!(
            to_hex(&p.media[0].sha256),
            "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184"
        );
        assert_eq!(
            p.payload["media"][0],
            serde_json::json!({
                "byte_len": JPEG_BYTES.len() as u64,
                "mime": "image/jpeg",
                "sha256": "474ebe266cd7f9ed28807fa3fdfe0c04cdb3cef9313cdda5c08b15910fcc8184"
            })
        );
    }

    #[test]
    fn prepare_entry_rejects_unsupported_media() {
        let mut e = new_entry();
        e.media = vec![AddMedia {
            bytes: b"hello".to_vec(),
            filename: Some("notes.txt".to_string()),
            exif_captured_at: None,
        }];
        assert!(matches!(
            prepare_entry(&e, None, ID),
            Err(VaultError::UnsupportedMedia)
        ));
    }
}
