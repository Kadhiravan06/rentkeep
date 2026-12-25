//! Evidence pack writer and standalone verifier.

use crate::error::EvidenceError;
use crate::manifest::{
    build_manifest, manifest_bytes, parse_manifest, sha256_hex, validate_export_date, PackEntry,
    MANIFEST_FILE, MEDIA_DIR, PDF_FILE,
};
use crate::pdf::render_pack_pdf;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use tenant_evidence_core::{
    canonical_json, entry_hash, from_hex_32, to_hex, validate_payload_shape, PayloadShapeError,
    Vault, VerifyFailure, GENESIS_PREV_HASH,
};

const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
const PDF_DISCLAIMER: &str = "This is a tamper-evident evidence record and not legal advice.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSummary {
    pub path: PathBuf,
    pub export_date: String,
    pub entry_count: u64,
    pub media_count: u64,
    pub chain_head: String,
    pub manifest_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFailure {
    pub location: String,
    pub reason: String,
}

impl std::fmt::Display for PackFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.location, self.reason)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackVerifyReport {
    pub ok: bool,
    pub entries_checked: u64,
    pub media_checked: u64,
    pub chain_head: String,
    pub manifest_sha256: String,
    pub first_failure: Option<PackFailure>,
}

impl PackVerifyReport {
    fn failed(
        entries_checked: u64,
        media_checked: u64,
        chain_head: String,
        manifest_sha256: String,
        location: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            ok: false,
            entries_checked,
            media_checked,
            chain_head,
            manifest_sha256,
            first_failure: Some(PackFailure {
                location: location.into(),
                reason: reason.into(),
            }),
        }
    }
}

pub fn pack_dir_name(export_date: &str) -> String {
    format!("evidence-pack-{export_date}")
}

fn vault_failure_reason(reason: &VerifyFailure) -> String {
    match reason {
        VerifyFailure::SeqGap { expected, found } => {
            format!("sequence gap: expected entry {expected}, found {found}")
        }
        VerifyFailure::PrevHashMismatch => "previous entry hash does not match".to_string(),
        VerifyFailure::PayloadNotCanonical => "payload is not canonical JSON".to_string(),
        VerifyFailure::UnsupportedSchema => "unsupported entry schema".to_string(),
        VerifyFailure::MalformedPayload => "payload is malformed".to_string(),
        VerifyFailure::HashMismatch => "entry hash does not match payload".to_string(),
        VerifyFailure::ColumnMismatch { field } => {
            format!("entry column does not match payload: {field}")
        }
        VerifyFailure::MalformedColumn { field } => {
            format!("entry column is malformed: {field}")
        }
        VerifyFailure::ChainHeadMismatch => "chain head does not match the last entry".to_string(),
        VerifyFailure::MediaMissing { sha256 } => {
            format!("media file is missing: {MEDIA_DIR}/{sha256}")
        }
        VerifyFailure::MediaLengthMismatch { sha256 } => {
            format!("media length mismatch: {sha256}")
        }
        VerifyFailure::MediaHashMismatch { sha256 } => format!("media hash mismatch: {sha256}"),
        VerifyFailure::VerificationError(message) => message.clone(),
    }
}

fn create_staging_dir(parent_dir: &Path, export_date: &str) -> Result<PathBuf, EvidenceError> {
    let base = pack_dir_name(export_date);
    let pid = std::process::id();
    for attempt in 0..1_000_u32 {
        let path = parent_dir.join(format!(".{base}.partial-{pid}-{attempt}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(EvidenceError::Io(err)),
        }
    }
    Err(EvidenceError::Io(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "could not create staging directory",
    )))
}

/// Write a full-vault evidence pack directory under `parent_dir`.
pub fn write_pack(
    vault: &Vault,
    export_date: &str,
    parent_dir: &Path,
) -> Result<PackSummary, EvidenceError> {
    validate_export_date(export_date)?;
    let report = vault.verify()?;
    if !report.ok {
        let (seq, reason) = match report.first_failure {
            Some(failure) => (failure.seq, vault_failure_reason(&failure.reason)),
            None => (0, "verification failed".to_string()),
        };
        return Err(EvidenceError::VerificationFailed { seq, reason });
    }
    if !parent_dir.is_dir() {
        return Err(EvidenceError::NotADirectory(
            parent_dir.display().to_string(),
        ));
    }
    let target = parent_dir.join(pack_dir_name(export_date));
    match fs::symlink_metadata(&target) {
        Ok(_) => return Err(EvidenceError::ExportExists(target.display().to_string())),
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(EvidenceError::Io(err)),
    }
    let staging = create_staging_dir(parent_dir, export_date)?;
    let result = (|| -> Result<PackSummary, EvidenceError> {
        let manifest = build_manifest(vault, export_date)?;
        let bytes = manifest_bytes(&manifest)?;
        let manifest_sha256 = sha256_hex(&bytes);
        let mut media: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for entry in &manifest.entries {
            for item in &entry.media {
                if media.contains_key(&item.sha256) {
                    continue;
                }
                let sha = from_hex_32(&item.sha256).ok_or_else(|| {
                    EvidenceError::InvalidManifest(format!("invalid media sha256: {}", item.sha256))
                })?;
                let media_bytes = vault.get_media(&sha)?;
                media.insert(item.sha256.clone(), media_bytes);
            }
        }
        let pdf = render_pack_pdf(&manifest, &manifest_sha256, &media)?;
        let media_dir = staging.join(MEDIA_DIR);
        fs::create_dir(&media_dir)?;
        fs::write(staging.join(MANIFEST_FILE), &bytes)?;
        fs::write(staging.join(PDF_FILE), &pdf)?;
        for (sha, data) in &media {
            fs::write(media_dir.join(sha), data)?;
        }
        let verified = verify_pack(&staging)?;
        if !verified.ok {
            let reason = verified
                .first_failure
                .map(|failure| failure.to_string())
                .unwrap_or_else(|| "pack verification failed".to_string());
            return Err(EvidenceError::PackSelfCheck(reason));
        }
        match fs::symlink_metadata(&target) {
            Ok(_) => return Err(EvidenceError::ExportExists(target.display().to_string())),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(EvidenceError::Io(err)),
        }
        fs::rename(&staging, &target)?;
        Ok(PackSummary {
            path: target.clone(),
            export_date: export_date.to_string(),
            entry_count: manifest.entry_count,
            media_count: media.len() as u64,
            chain_head: manifest.chain_head,
            manifest_sha256,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn media_matches_payload(entry: &PackEntry) -> bool {
    let Some(payload_media) = entry.payload.get("media").and_then(Value::as_array) else {
        return false;
    };
    if payload_media.len() != entry.media.len() {
        return false;
    }
    for (raw, item) in payload_media.iter().zip(&entry.media) {
        let sha = raw.get("sha256").and_then(Value::as_str);
        let mime = raw.get("mime").and_then(Value::as_str);
        let byte_len = raw.get("byte_len").and_then(Value::as_u64);
        if sha != Some(item.sha256.as_str())
            || mime != Some(item.mime.as_str())
            || byte_len != Some(item.byte_len)
        {
            return false;
        }
    }
    true
}

fn regular_file_meta(path: &Path) -> std::io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(meta)
}

fn read_regular_bounded(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    let meta = regular_file_meta(path)?;
    if meta.len() > max {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "file is too large",
        ));
    }
    let file = fs::File::open(path)?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    file.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "file is too large",
        ));
    }
    Ok(buf)
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || (haystack.len() >= needle.len()
            && haystack
                .windows(needle.len())
                .any(|window| window == needle))
}

fn file_contains_markers(file: &mut fs::File, markers: &[Vec<u8>]) -> std::io::Result<Vec<bool>> {
    let max_len = markers.iter().map(Vec::len).max().unwrap_or(0);
    let overlap = max_len.saturating_sub(1);
    let mut found = vec![false; markers.len()];
    let mut carry: Vec<u8> = Vec::new();
    let mut buf = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        carry.extend_from_slice(&buf[..read]);
        for (index, marker) in markers.iter().enumerate() {
            if !found[index] && contains_subslice(&carry, marker) {
                found[index] = true;
            }
        }
        if found.iter().all(|value| *value) {
            break;
        }
        if carry.len() > overlap {
            let drop = carry.len() - overlap;
            carry.drain(..drop);
        }
    }
    Ok(found)
}

fn verify_pdf(
    pack_dir: &Path,
    manifest: &crate::manifest::PackManifest,
    manifest_sha256: &str,
) -> Result<Option<PackFailure>, EvidenceError> {
    let pdf_path = pack_dir.join(PDF_FILE);
    let failed = |reason: String| {
        Ok(Some(PackFailure {
            location: PDF_FILE.to_string(),
            reason,
        }))
    };
    let meta = match fs::symlink_metadata(&pdf_path) {
        Ok(meta) if !meta.file_type().is_file() => {
            return failed(format!("{PDF_FILE} is not a regular file"));
        }
        Ok(meta) => meta,
        Err(_) => return failed(format!("{PDF_FILE} is missing")),
    };
    if meta.len() == 0 {
        return failed(format!("{PDF_FILE} is empty"));
    }
    let mut file = match fs::File::open(&pdf_path) {
        Ok(file) => file,
        Err(err) => return failed(format!("{PDF_FILE} is missing or unreadable: {err}")),
    };
    let mut header = Vec::with_capacity(8);
    (&mut file).take(8).read_to_end(&mut header)?;
    if header != b"%PDF-1.4" {
        return failed(format!("{PDF_FILE} does not start with a PDF header"));
    }
    if meta.len() < 6 {
        return failed(format!("{PDF_FILE} does not end with %%EOF"));
    }
    file.seek(SeekFrom::End(-6))?;
    let mut tail = [0_u8; 6];
    file.read_exact(&mut tail)?;
    if &tail != b"%%EOF\n" {
        return failed(format!("{PDF_FILE} does not end with %%EOF"));
    }
    let yyyymmdd = manifest.export_date.replace('-', "");
    let date_markers = [
        format!("/CreationDate (D:{yyyymmdd}000000Z)"),
        format!("/ModDate (D:{yyyymmdd}000000Z)"),
        format!("Export date: {}", manifest.export_date),
    ];
    let manifest_markers = [
        format!("Manifest SHA-256: {manifest_sha256}"),
        format!("/ID [<{manifest_sha256}><{manifest_sha256}>]"),
        format!("Chain head: {}", manifest.chain_head),
        format!("Entries: {}", manifest.entry_count),
        PDF_DISCLAIMER.to_string(),
    ];
    let mut markers: Vec<Vec<u8>> = Vec::new();
    markers.extend(date_markers.iter().map(|marker| marker.as_bytes().to_vec()));
    let date_count = markers.len();
    markers.extend(
        manifest_markers
            .iter()
            .map(|marker| marker.as_bytes().to_vec()),
    );
    file.seek(SeekFrom::Start(0))?;
    let found = file_contains_markers(&mut file, &markers)?;
    if !found[..date_count].iter().all(|value| *value) {
        return failed(format!(
            "{PDF_FILE} metadata does not match the export date"
        ));
    }
    if !found[date_count..].iter().all(|value| *value) {
        return failed(format!("{PDF_FILE} does not match the manifest"));
    }
    Ok(None)
}

/// Verify an evidence pack directory without trusting any vault.
pub fn verify_pack(pack_dir: &Path) -> Result<PackVerifyReport, EvidenceError> {
    if !pack_dir.is_dir() {
        return Err(EvidenceError::NotADirectory(pack_dir.display().to_string()));
    }
    let manifest_path = pack_dir.join(MANIFEST_FILE);
    let raw = match read_regular_bounded(&manifest_path, MAX_MANIFEST_BYTES) {
        Ok(raw) => raw,
        Err(err) => {
            return Ok(PackVerifyReport::failed(
                0,
                0,
                String::new(),
                String::new(),
                MANIFEST_FILE,
                format!("{MANIFEST_FILE} is missing or unreadable: {err}"),
            ));
        }
    };
    let manifest_sha256 = sha256_hex(&raw);
    let manifest = match parse_manifest(&raw) {
        Ok(manifest) => manifest,
        Err(err) => {
            return Ok(PackVerifyReport::failed(
                0,
                0,
                String::new(),
                manifest_sha256,
                MANIFEST_FILE,
                err.to_string(),
            ));
        }
    };

    let mut entries_checked: u64 = 0;
    let mut media_checked: u64 = 0;
    let mut expected_prev = GENESIS_PREV_HASH;

    for (index, entry) in manifest.entries.iter().enumerate() {
        let expected_seq = index as i64 + 1;
        let location = format!("entry {}", entry.seq);
        let failure = |entries_checked: u64, media_checked: u64, reason: String| {
            PackVerifyReport::failed(
                entries_checked,
                media_checked,
                manifest.chain_head.clone(),
                manifest_sha256.clone(),
                location.clone(),
                reason,
            )
        };
        if entry.seq != expected_seq {
            return Ok(failure(
                entries_checked,
                media_checked,
                format!(
                    "sequence gap: expected entry {expected_seq}, found {}",
                    entry.seq
                ),
            ));
        }
        let prev = match from_hex_32(&entry.prev_hash) {
            Some(prev) => prev,
            None => {
                return Ok(failure(
                    entries_checked,
                    media_checked,
                    "previous entry hash does not match".to_string(),
                ));
            }
        };
        if prev != expected_prev {
            return Ok(failure(
                entries_checked,
                media_checked,
                "previous entry hash does not match".to_string(),
            ));
        }
        let canonical_payload = match canonical_json(&entry.payload) {
            Ok(bytes) => bytes,
            Err(_) => {
                return Ok(failure(
                    entries_checked,
                    media_checked,
                    "payload is not canonical JSON".to_string(),
                ));
            }
        };
        if entry.payload.get("entry_id").and_then(Value::as_str) != Some(entry.id.as_str()) {
            return Ok(failure(
                entries_checked,
                media_checked,
                "entry id does not match payload".to_string(),
            ));
        }
        match validate_payload_shape(&entry.payload) {
            Ok(()) => {}
            Err(PayloadShapeError::UnsupportedSchema) => {
                return Ok(failure(
                    entries_checked,
                    media_checked,
                    "unsupported entry schema".to_string(),
                ));
            }
            Err(PayloadShapeError::Malformed) => {
                return Ok(failure(
                    entries_checked,
                    media_checked,
                    "payload is malformed".to_string(),
                ));
            }
        }
        if !media_matches_payload(entry) {
            return Ok(failure(
                entries_checked,
                media_checked,
                "media list does not match payload".to_string(),
            ));
        }
        let expected_hash = entry_hash(&expected_prev, &canonical_payload);
        if to_hex(&expected_hash) != entry.entry_hash {
            return Ok(failure(
                entries_checked,
                media_checked,
                "entry hash does not match payload".to_string(),
            ));
        }
        expected_prev = expected_hash;
        entries_checked += 1;
    }

    if to_hex(&expected_prev) != manifest.chain_head {
        return Ok(PackVerifyReport::failed(
            entries_checked,
            media_checked,
            manifest.chain_head.clone(),
            manifest_sha256,
            MANIFEST_FILE,
            "chain head does not match the last entry",
        ));
    }

    let mut media_lengths: BTreeMap<String, u64> = BTreeMap::new();
    for entry in &manifest.entries {
        for item in &entry.media {
            match media_lengths.get(&item.sha256) {
                Some(&existing) if existing != item.byte_len => {
                    return Ok(PackVerifyReport::failed(
                        entries_checked,
                        media_checked,
                        manifest.chain_head.clone(),
                        manifest_sha256,
                        format!("{MEDIA_DIR}/{}", item.sha256),
                        "conflicting media lengths",
                    ));
                }
                Some(_) => {}
                None => {
                    media_lengths.insert(item.sha256.clone(), item.byte_len);
                }
            }
        }
    }
    for (sha, byte_len) in &media_lengths {
        let location = format!("{MEDIA_DIR}/{sha}");
        let path = pack_dir.join(MEDIA_DIR).join(sha);
        let meta = match regular_file_meta(&path) {
            Ok(meta) => meta,
            Err(err) => {
                return Ok(PackVerifyReport::failed(
                    entries_checked,
                    media_checked,
                    manifest.chain_head.clone(),
                    manifest_sha256,
                    location,
                    format!("media file is missing or unreadable: {err}"),
                ));
            }
        };
        if meta.len() != *byte_len {
            return Ok(PackVerifyReport::failed(
                entries_checked,
                media_checked,
                manifest.chain_head.clone(),
                manifest_sha256,
                location,
                format!("media length mismatch: {sha}"),
            ));
        }
        let mut file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(err) => {
                return Ok(PackVerifyReport::failed(
                    entries_checked,
                    media_checked,
                    manifest.chain_head.clone(),
                    manifest_sha256,
                    location,
                    format!("media file is missing or unreadable: {err}"),
                ));
            }
        };
        let mut hasher = Sha256::new();
        let mut buf = [0_u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let read = match file.read(&mut buf) {
                Ok(read) => read,
                Err(err) => {
                    return Ok(PackVerifyReport::failed(
                        entries_checked,
                        media_checked,
                        manifest.chain_head.clone(),
                        manifest_sha256,
                        location,
                        format!("media file is missing or unreadable: {err}"),
                    ));
                }
            };
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > *byte_len {
                return Ok(PackVerifyReport::failed(
                    entries_checked,
                    media_checked,
                    manifest.chain_head.clone(),
                    manifest_sha256,
                    location,
                    format!("media length mismatch: {sha}"),
                ));
            }
            hasher.update(&buf[..read]);
        }
        if total != *byte_len {
            return Ok(PackVerifyReport::failed(
                entries_checked,
                media_checked,
                manifest.chain_head.clone(),
                manifest_sha256,
                location,
                format!("media length mismatch: {sha}"),
            ));
        }
        if to_hex(&hasher.finalize()) != *sha {
            return Ok(PackVerifyReport::failed(
                entries_checked,
                media_checked,
                manifest.chain_head.clone(),
                manifest_sha256,
                location,
                format!("media hash mismatch: {sha}"),
            ));
        }
        media_checked += 1;
    }

    if let Some(failure) = verify_pdf(pack_dir, &manifest, &manifest_sha256)? {
        return Ok(PackVerifyReport::failed(
            entries_checked,
            media_checked,
            manifest.chain_head.clone(),
            manifest_sha256,
            failure.location,
            failure.reason,
        ));
    }

    Ok(PackVerifyReport {
        ok: true,
        entries_checked,
        media_checked,
        chain_head: to_hex(&expected_prev),
        manifest_sha256,
        first_failure: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{
        build_manifest, manifest_bytes, parse_manifest, sha256_hex, PackManifest, MANIFEST_FILE,
        MEDIA_DIR, PDF_FILE,
    };
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Cursor;
    use tenant_evidence_core::{
        canonical_json, entry_hash, AddMedia, EntryKind, NewEntry, Vault, GENESIS_PREV_HASH,
    };

    fn png_2x2() -> Vec<u8> {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(2, 2, Rgb([0, 200, 50])));
        let mut cursor = Cursor::new(Vec::new());
        image.write_to(&mut cursor, ImageFormat::Png).unwrap();
        cursor.into_inner()
    }

    fn new_entry(
        title: &str,
        body: &str,
        room_id: Option<String>,
        media: Vec<AddMedia>,
    ) -> NewEntry {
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

    fn photo(bytes: Vec<u8>) -> AddMedia {
        AddMedia {
            bytes,
            filename: Some("tap.png".to_string()),
            exif_captured_at: None,
        }
    }

    fn make_vault_in(dir: &tempfile::TempDir) -> (PathBuf, Vault) {
        let path = dir.path().join("vault.sqlite3");
        let mut vault = Vault::create(&path, 1_000).unwrap();
        let kitchen = vault.add_room("Kitchen").unwrap();
        vault
            .append_entry(new_entry(
                "Leaking tap",
                "Kitchen tap drips",
                Some(kitchen.id),
                vec![photo(png_2x2())],
            ))
            .unwrap();
        vault
            .append_entry(new_entry("Second note", "No media", None, vec![]))
            .unwrap();
        (path, vault)
    }

    fn make_vault() -> (tempfile::TempDir, PathBuf, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let (path, vault) = make_vault_in(&dir);
        (dir, path, vault)
    }

    fn clean_pack() -> (tempfile::TempDir, tempfile::TempDir, Vault, PackSummary) {
        let (vault_dir, _path, vault) = make_vault();
        let export_dir = tempfile::tempdir().unwrap();
        let summary = write_pack(&vault, "2026-12-25", export_dir.path()).unwrap();
        (vault_dir, export_dir, vault, summary)
    }

    fn assert_fail(report: &PackVerifyReport, location: &str, reason_contains: &str) {
        assert!(!report.ok, "expected failure {location}: {reason_contains}");
        let failure = report.first_failure.as_ref().expect("failure details");
        assert_eq!(failure.location, location, "reason: {}", failure.reason);
        assert!(
            failure.reason.contains(reason_contains),
            "expected reason containing {reason_contains:?}, got {:?}",
            failure.reason
        );
    }

    fn rehash_vault_payload(path: &Path, mutate: impl Fn(&Value) -> Value) {
        let vault = Vault::open(path).unwrap();
        let entries = vault.entries().unwrap();
        drop(vault);
        let mut prev = GENESIS_PREV_HASH;
        let mut updates = Vec::new();
        for entry in &entries {
            let payload = mutate(&entry.payload);
            let bytes = canonical_json(&payload).unwrap();
            let hash = entry_hash(&prev, &bytes);
            let payload_json = String::from_utf8(bytes).unwrap();
            updates.push((entry.seq, payload_json, prev.to_vec(), hash.to_vec()));
            prev = hash;
        }
        let conn = rusqlite::Connection::open(path).unwrap();
        for (seq, payload_json, prev_bytes, hash_bytes) in &updates {
            conn.execute(
                "UPDATE entries SET payload_json=?1, prev_hash=?2, entry_hash=?3 WHERE seq=?4",
                rusqlite::params![payload_json, prev_bytes, hash_bytes, seq],
            )
            .unwrap();
        }
        conn.execute(
            "UPDATE meta SET value=?1 WHERE key='chain_head'",
            rusqlite::params![tenant_evidence_core::to_hex(&prev)],
        )
        .unwrap();
    }

    fn rewrite_manifest(pack: &Path, mutate: impl FnOnce(&mut Value)) {
        let path = pack.join(MANIFEST_FILE);
        let raw = fs::read(&path).unwrap();
        let mut value: Value = serde_json::from_slice(&raw).unwrap();
        mutate(&mut value);
        fs::write(&path, canonical_json(&value).unwrap()).unwrap();
    }

    #[test]
    fn write_pack_creates_layout_summary_and_verifies_clean() {
        let (_vd, _ed, vault, summary) = clean_pack();
        assert!(summary.path.ends_with("evidence-pack-2026-12-25"));
        assert_eq!(summary.export_date, "2026-12-25");
        assert_eq!(summary.entry_count, 2);
        assert_eq!(summary.media_count, 1);
        assert_eq!(summary.chain_head, vault.chain_head_hex().unwrap());

        let manifest_raw = fs::read(summary.path.join(MANIFEST_FILE)).unwrap();
        assert_eq!(summary.manifest_sha256, sha256_hex(&manifest_raw));
        let pdf = fs::read(summary.path.join(PDF_FILE)).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let png = png_2x2();
        let png_sha = sha256_hex(&png);
        let media_path = summary.path.join(MEDIA_DIR).join(&png_sha);
        assert_eq!(fs::read(&media_path).unwrap(), png);

        let report = verify_pack(&summary.path).unwrap();
        assert!(report.ok);
        assert_eq!(report.entries_checked, 2);
        assert_eq!(report.media_checked, 1);
        assert_eq!(report.chain_head, summary.chain_head);
        assert_eq!(report.manifest_sha256, summary.manifest_sha256);
        assert!(report.first_failure.is_none());

        let failure = PackFailure {
            location: "entry 1".to_string(),
            reason: "entry hash does not match payload".to_string(),
        };
        assert_eq!(
            failure.to_string(),
            "entry 1: entry hash does not match payload"
        );
        assert_eq!(pack_dir_name("2026-12-25"), "evidence-pack-2026-12-25");
    }

    #[test]
    fn write_pack_is_reproducible_and_handles_empty_vault() {
        let (_vd, _path, vault) = make_vault();
        let head_before = vault.chain_head_hex().unwrap();
        let parent_a = tempfile::tempdir().unwrap();
        let parent_b = tempfile::tempdir().unwrap();
        let parent_c = tempfile::tempdir().unwrap();
        let first = write_pack(&vault, "2026-12-25", parent_a.path()).unwrap();
        let second = write_pack(&vault, "2026-12-25", parent_b.path()).unwrap();
        let third = write_pack(&vault, "2026-12-26", parent_c.path()).unwrap();
        assert_eq!(
            fs::read(first.path.join(MANIFEST_FILE)).unwrap(),
            fs::read(second.path.join(MANIFEST_FILE)).unwrap()
        );
        assert_eq!(
            fs::read(first.path.join(PDF_FILE)).unwrap(),
            fs::read(second.path.join(PDF_FILE)).unwrap()
        );
        assert_ne!(
            fs::read(first.path.join(MANIFEST_FILE)).unwrap(),
            fs::read(third.path.join(MANIFEST_FILE)).unwrap()
        );
        assert_ne!(
            fs::read(first.path.join(PDF_FILE)).unwrap(),
            fs::read(third.path.join(PDF_FILE)).unwrap()
        );
        assert_eq!(vault.chain_head_hex().unwrap(), head_before);

        let empty_dir = tempfile::tempdir().unwrap();
        let empty_path = empty_dir.path().join("empty.sqlite3");
        let empty_vault = Vault::create(&empty_path, 1_000).unwrap();
        let export_dir = tempfile::tempdir().unwrap();
        let empty_summary = write_pack(&empty_vault, "2026-12-25", export_dir.path()).unwrap();
        assert_eq!(empty_summary.entry_count, 0);
        assert_eq!(empty_summary.media_count, 0);
        assert_eq!(empty_summary.chain_head, "0".repeat(64));
        let media_dir = empty_summary.path.join(MEDIA_DIR);
        assert!(media_dir.is_dir());
        assert_eq!(fs::read_dir(&media_dir).unwrap().count(), 0);
        let report = verify_pack(&empty_summary.path).unwrap();
        assert!(report.ok);
        assert_eq!(report.entries_checked, 0);
        assert_eq!(report.media_checked, 0);
        assert_eq!(report.chain_head, "0".repeat(64));
    }

    #[test]
    fn write_pack_refuses_verification_failure_existing_target_and_bad_inputs() {
        let (vault_dir, vault_path, vault) = make_vault();
        let conn = rusqlite::Connection::open(&vault_path).unwrap();
        conn.execute("UPDATE entries SET title='Tampered' WHERE seq=1", [])
            .unwrap();
        drop(conn);
        let parent = tempfile::tempdir().unwrap();
        let err = write_pack(&vault, "2026-12-25", parent.path()).unwrap_err();
        assert!(
            matches!(err, EvidenceError::VerificationFailed { seq: 1, .. }),
            "{err:?}"
        );
        assert!(!parent.path().join("evidence-pack-2026-12-25").exists());
        drop(vault_dir);

        let (_vd, _path, vault) = make_vault();
        let parent = tempfile::tempdir().unwrap();
        let target = parent.path().join("evidence-pack-2026-12-25");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("marker.txt"), b"keep").unwrap();
        let err = write_pack(&vault, "2026-12-25", parent.path()).unwrap_err();
        assert!(matches!(err, EvidenceError::ExportExists(_)), "{err:?}");
        assert_eq!(fs::read(target.join("marker.txt")).unwrap(), b"keep");

        let missing_parent = parent.path().join("does-not-exist");
        let err = write_pack(&vault, "2026-12-25", &missing_parent).unwrap_err();
        assert!(matches!(err, EvidenceError::NotADirectory(_)), "{err:?}");

        let file_parent = parent.path().join("not-a-dir.txt");
        fs::write(&file_parent, b"file").unwrap();
        let err = write_pack(&vault, "2026-12-25", &file_parent).unwrap_err();
        assert!(matches!(err, EvidenceError::NotADirectory(_)), "{err:?}");

        let clean_parent = tempfile::tempdir().unwrap();
        let err = write_pack(&vault, "2026-02-29", clean_parent.path()).unwrap_err();
        assert!(
            matches!(err, EvidenceError::InvalidExportDate(_)),
            "{err:?}"
        );
        assert_eq!(fs::read_dir(clean_parent.path()).unwrap().count(), 0);
    }

    #[test]
    fn verify_pack_detects_manifest_tampering() {
        // Edited payload without updated hash.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entries"][0]["payload"]["title"] = json!("Edited");
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "entry hash does not match payload",
        );

        // Edited entry hash.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entries"][0]["entry_hash"] = json!("0".repeat(64));
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "entry hash does not match payload",
        );

        // Broken linkage.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entries"][1]["prev_hash"] = json!("0".repeat(64));
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 2",
            "previous entry hash does not match",
        );

        // Sequence gap.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entries"][1]["seq"] = json!(3);
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 3",
            "sequence gap: expected entry 2, found 3",
        );

        // Reordered entries.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            let entries = v["entries"].as_array_mut().unwrap();
            entries.swap(0, 1);
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 2",
            "sequence gap: expected entry 1, found 2",
        );

        // Wrong chain head.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["chain_head"] = json!("0".repeat(64));
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "chain head does not match the last entry",
        );

        // Wrong entry count.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entry_count"] = json!(99);
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "invalid manifest",
        );

        // Broken canonical form (pretty-printed).
        let (_vd, _ed, _vault, summary) = clean_pack();
        let raw = fs::read(summary.path.join(MANIFEST_FILE)).unwrap();
        let value: Value = serde_json::from_slice(&raw).unwrap();
        fs::write(
            summary.path.join(MANIFEST_FILE),
            serde_json::to_vec_pretty(&value).unwrap(),
        )
        .unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "not canonical JSON",
        );

        // Reordered keys without whitespace.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let raw = fs::read(summary.path.join(MANIFEST_FILE)).unwrap();
        let text = std::str::from_utf8(&raw).unwrap();
        let value: Value = serde_json::from_slice(&raw).unwrap();
        let format = value["format"].as_str().unwrap();
        let reordered = format!("{{\"format\":\"{format}\",{}", &text[1..]);
        fs::write(summary.path.join(MANIFEST_FILE), reordered).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "not canonical JSON",
        );

        // Wrong format.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["format"] = json!("tenant-evidence-pack/v2");
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "unsupported format",
        );

        // Uppercase hash.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entries"][0]["entry_hash"] = json!("AB".repeat(32));
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "entry_hash is not lowercase",
        );

        // Manifest media length differs from payload.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let raw = fs::read(summary.path.join(MANIFEST_FILE)).unwrap();
        let original: PackManifest = parse_manifest(&raw).unwrap();
        let wrong_len = original.entries[0].media[0].byte_len + 1;
        rewrite_manifest(&summary.path, |v| {
            v["entries"][0]["media"][0]["byte_len"] = json!(wrong_len);
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "media list does not match payload",
        );

        // Path traversal in media file field.
        let (_vd, _ed, _vault, summary) = clean_pack();
        rewrite_manifest(&summary.path, |v| {
            v["entries"][0]["media"][0]["file"] = json!("media/../evil");
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "invalid manifest",
        );

        // Missing manifest.
        let (_vd, _ed, _vault, summary) = clean_pack();
        fs::remove_file(summary.path.join(MANIFEST_FILE)).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "manifest.json is missing or unreadable",
        );
    }

    #[test]
    fn verify_pack_detects_media_pdf_and_duplicate_media() {
        let png = png_2x2();
        let png_sha = sha256_hex(&png);

        // Hash mismatch (same length).
        let (_vd, _ed, _vault, summary) = clean_pack();
        let media_path = summary.path.join(MEDIA_DIR).join(&png_sha);
        let mut bytes = fs::read(&media_path).unwrap();
        bytes[0] ^= 0xFF;
        fs::write(&media_path, bytes).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            &format!("media/{png_sha}"),
            "media hash mismatch",
        );

        // Length mismatch.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let media_path = summary.path.join(MEDIA_DIR).join(&png_sha);
        let mut bytes = fs::read(&media_path).unwrap();
        bytes.pop();
        fs::write(&media_path, bytes).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            &format!("media/{png_sha}"),
            "media length mismatch",
        );

        // Missing media.
        let (_vd, _ed, _vault, summary) = clean_pack();
        fs::remove_file(summary.path.join(MEDIA_DIR).join(&png_sha)).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            &format!("media/{png_sha}"),
            "media file is missing or unreadable",
        );

        // Missing PDF.
        let (_vd, _ed, _vault, summary) = clean_pack();
        fs::remove_file(summary.path.join(PDF_FILE)).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "evidence-pack.pdf is missing",
        );

        // Empty PDF.
        let (_vd, _ed, _vault, summary) = clean_pack();
        fs::write(summary.path.join(PDF_FILE), b"").unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "evidence-pack.pdf is empty",
        );

        // Duplicate media across entries is stored and verified once.
        let vault_dir = tempfile::tempdir().unwrap();
        let vault_path = vault_dir.path().join("vault.sqlite3");
        let mut vault = Vault::create(&vault_path, 1_000).unwrap();
        vault
            .append_entry(new_entry(
                "First photo",
                "Same photo",
                None,
                vec![photo(png.clone())],
            ))
            .unwrap();
        vault
            .append_entry(new_entry(
                "Second photo",
                "Same photo again",
                None,
                vec![photo(png.clone())],
            ))
            .unwrap();
        let parent = tempfile::tempdir().unwrap();
        let summary = write_pack(&vault, "2026-12-25", parent.path()).unwrap();
        assert_eq!(summary.entry_count, 2);
        assert_eq!(summary.media_count, 1);
        let media_entries: Vec<_> = fs::read_dir(summary.path.join(MEDIA_DIR))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(media_entries.len(), 1);
        assert_eq!(media_entries[0].file_name(), std::ffi::OsStr::new(&png_sha));
        let report = verify_pack(&summary.path).unwrap();
        assert!(report.ok);
        assert_eq!(report.entries_checked, 2);
        assert_eq!(report.media_checked, 1);

        // Missing pack dir and regular file path are errors.
        let missing = parent.path().join("no-such-pack");
        assert!(matches!(
            verify_pack(&missing),
            Err(EvidenceError::NotADirectory(_))
        ));
        let file = parent.path().join("pack-file");
        fs::write(&file, b"x").unwrap();
        assert!(matches!(
            verify_pack(&file),
            Err(EvidenceError::NotADirectory(_))
        ));
    }

    #[test]
    fn verify_pack_detects_payload_structural_tampering() {
        let rebuild = |pack: &Path, mutate: &dyn Fn(&mut Value)| {
            let manifest_path = pack.join(MANIFEST_FILE);
            let raw = fs::read(&manifest_path).unwrap();
            let mut manifest = parse_manifest(&raw).unwrap();
            mutate(&mut manifest.entries[0].payload);
            let mut prev = GENESIS_PREV_HASH;
            for entry in &mut manifest.entries {
                let payload_bytes = canonical_json(&entry.payload).unwrap();
                let hash = entry_hash(&prev, &payload_bytes);
                entry.prev_hash = tenant_evidence_core::to_hex(&prev);
                entry.entry_hash = tenant_evidence_core::to_hex(&hash);
                prev = hash;
            }
            manifest.chain_head = tenant_evidence_core::to_hex(&prev);
            fs::write(&manifest_path, manifest_bytes(&manifest).unwrap()).unwrap();
        };

        let (_vd, _ed, _vault, summary) = clean_pack();
        rebuild(&summary.path, &|payload| {
            payload["schema"] = json!("tenant-evidence/entry/v2");
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "unsupported entry schema",
        );

        let (_vd, _ed, _vault, summary) = clean_pack();
        rebuild(&summary.path, &|payload| {
            payload["kind"] = json!("bogus_kind");
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "payload is malformed",
        );

        let (_vd, _ed, _vault, summary) = clean_pack();
        rebuild(&summary.path, &|payload| {
            payload["media"] = json!([]);
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "media list does not match payload",
        );

        let (_vd, _ed, _vault, summary) = clean_pack();
        rebuild(&summary.path, &|payload| {
            payload["entry_id"] = json!("some-other-id");
        });
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "entry 1",
            "entry id does not match payload",
        );
    }

    #[test]
    fn write_pack_refuses_malformed_rehashed_vault_payload() {
        for (name, mutate) in [
            (
                "unsupported schema",
                &(|payload: &Value| {
                    let mut payload = payload.clone();
                    payload["schema"] = json!("tenant-evidence/entry/v2");
                    payload
                }) as &dyn Fn(&Value) -> Value,
            ),
            (
                "malformed media",
                &(|payload: &Value| {
                    let mut payload = payload.clone();
                    payload["media"] = json!("not an array");
                    payload
                }) as &dyn Fn(&Value) -> Value,
            ),
        ] {
            let vault_dir = tempfile::tempdir().unwrap();
            let path = vault_dir.path().join("vault.sqlite3");
            let mut vault = Vault::create(&path, 1_000).unwrap();
            vault
                .append_entry(new_entry(
                    "Leaking tap",
                    "Kitchen tap drips",
                    None,
                    vec![photo(png_2x2())],
                ))
                .unwrap();
            drop(vault);
            rehash_vault_payload(&path, mutate);
            let vault = Vault::open(&path).unwrap();
            let report = vault.verify().unwrap();
            assert!(!report.ok, "{name}");
            let parent = tempfile::tempdir().unwrap();
            let err = write_pack(&vault, "2026-12-25", parent.path()).unwrap_err();
            assert!(
                matches!(err, EvidenceError::VerificationFailed { seq: 1, .. }),
                "{name}: {err:?}"
            );
            assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0, "{name}");
            assert!(
                matches!(
                    build_manifest(&vault, "2026-12-25"),
                    Err(EvidenceError::InvalidManifest(_))
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn verify_pack_rejects_tampered_or_replaced_pdf() {
        // Arbitrary non-empty replacement is not a valid PDF.
        let (_vd, _ed, _vault, summary) = clean_pack();
        fs::write(summary.path.join(PDF_FILE), b"not a pdf at all").unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "does not start with a PDF header",
        );

        // Truncated PDF without EOF.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let pdf_path = summary.path.join(PDF_FILE);
        let bytes = fs::read(&pdf_path).unwrap();
        fs::write(&pdf_path, &bytes[..bytes.len() - 4]).unwrap();
        let report = verify_pack(&summary.path).unwrap();
        assert_fail(&report, "evidence-pack.pdf", "does not end with %%EOF");

        // PDF date metadata differs from the manifest export date.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let pdf_path = summary.path.join(PDF_FILE);
        let mut bytes = fs::read(&pdf_path).unwrap();
        let old = b"D:20261225000000Z";
        let new = b"D:20261224000000Z";
        let mut pos = 0;
        let mut replaced = 0;
        while let Some(index) = bytes[pos..].windows(old.len()).position(|w| w == old) {
            let start = pos + index;
            bytes[start..start + old.len()].copy_from_slice(new);
            pos = start + new.len();
            replaced += 1;
        }
        assert!(replaced > 0);
        fs::write(&pdf_path, bytes).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "metadata does not match the export date",
        );

        // PDF cover text no longer matches the manifest hash or disclaimer.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let pdf_path = summary.path.join(PDF_FILE);
        let mut bytes = fs::read(&pdf_path).unwrap();
        let needle = format!("Manifest SHA-256: {}", summary.manifest_sha256);
        let pos = bytes
            .windows(needle.len())
            .position(|w| w == needle.as_bytes())
            .unwrap();
        let fake = format!("Manifest SHA-256: {}", "0".repeat(64));
        bytes[pos..pos + needle.len()].copy_from_slice(fake.as_bytes());
        fs::write(&pdf_path, bytes).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "does not match the manifest",
        );

        let (_vd, _ed, _vault, summary) = clean_pack();
        let pdf_path = summary.path.join(PDF_FILE);
        let bytes = fs::read(&pdf_path).unwrap();
        let disclaimer = b"This is a tamper-evident evidence record and not legal advice.";
        let pos = bytes
            .windows(disclaimer.len())
            .position(|w| w == disclaimer)
            .unwrap();
        let mut bytes = bytes;
        bytes[pos..pos + disclaimer.len()].fill(b'X');
        fs::write(&pdf_path, bytes).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "does not match the manifest",
        );
    }

    #[cfg(unix)]
    #[test]
    fn verify_pack_rejects_symlinked_and_oversized_inputs() {
        use std::os::unix::fs::symlink;

        // Symlinked media pointing at identical bytes outside the pack.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let outside = tempfile::tempdir().unwrap();
        let outside_media = outside.path().join("photo.png");
        let png = png_2x2();
        fs::write(&outside_media, &png).unwrap();
        let png_sha = sha256_hex(&png);
        let media_path = summary.path.join(MEDIA_DIR).join(&png_sha);
        fs::remove_file(&media_path).unwrap();
        symlink(&outside_media, &media_path).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            &format!("media/{png_sha}"),
            "not a regular file",
        );

        // Symlinked manifest pointing at a valid manifest outside the pack.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let outside = tempfile::tempdir().unwrap();
        let outside_manifest = outside.path().join("manifest.json");
        fs::copy(summary.path.join(MANIFEST_FILE), &outside_manifest).unwrap();
        fs::remove_file(summary.path.join(MANIFEST_FILE)).unwrap();
        symlink(&outside_manifest, summary.path.join(MANIFEST_FILE)).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "not a regular file",
        );

        // Symlinked PDF pointing at a valid PDF outside the pack.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let outside = tempfile::tempdir().unwrap();
        let outside_pdf = outside.path().join("pack.pdf");
        fs::copy(summary.path.join(PDF_FILE), &outside_pdf).unwrap();
        fs::remove_file(summary.path.join(PDF_FILE)).unwrap();
        symlink(&outside_pdf, summary.path.join(PDF_FILE)).unwrap();
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "evidence-pack.pdf",
            "not a regular file",
        );

        // Oversized manifest is rejected before unbounded read.
        let (_vd, _ed, _vault, summary) = clean_pack();
        let manifest_path = summary.path.join(MANIFEST_FILE);
        let file = fs::File::create(&manifest_path).unwrap();
        file.set_len(MAX_MANIFEST_BYTES + 1).unwrap();
        drop(file);
        assert_fail(
            &verify_pack(&summary.path).unwrap(),
            "manifest.json",
            "too large",
        );
    }

    #[test]
    fn write_pack_refuses_existing_empty_target_and_leaves_no_staging_dirs() {
        let (_vd, _path, vault) = make_vault();
        let parent = tempfile::tempdir().unwrap();
        let target = parent.path().join("evidence-pack-2026-12-25");
        fs::create_dir(&target).unwrap();
        let err = write_pack(&vault, "2026-12-25", parent.path()).unwrap_err();
        assert!(matches!(err, EvidenceError::ExportExists(_)), "{err:?}");
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);

        let clean = tempfile::tempdir().unwrap();
        let summary = write_pack(&vault, "2026-12-25", clean.path()).unwrap();
        let siblings: Vec<_> = fs::read_dir(clean.path())
            .unwrap()
            .map(Result::unwrap)
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(
            siblings,
            vec![std::ffi::OsString::from("evidence-pack-2026-12-25")]
        );
        assert_eq!(summary.path, clean.path().join("evidence-pack-2026-12-25"));
    }

    #[test]
    fn build_manifest_api_is_reachable_from_pack() {
        let (_vd, _path, vault) = make_vault();
        let manifest = build_manifest(&vault, "2026-12-25").unwrap();
        let bytes = manifest_bytes(&manifest).unwrap();
        assert_eq!(parse_manifest(&bytes).unwrap(), manifest);
        let _: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    }
}
