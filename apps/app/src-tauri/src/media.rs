//! Local media file inspection and `data:` URL builders.

use crate::error::AppError;
use crate::views::MediaDraft;
use base64::Engine as _;
use std::path::Path;
use tenant_evidence_core::{detect_image_mime, read_exif_captured_at, AddMedia};

pub const MAX_MEDIA_BYTES: u64 = 25 * 1024 * 1024;
pub const MAX_MEDIA_PATHS: usize = 20;

pub fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn too_large(path: &str) -> AppError {
    AppError::InvalidMedia(format!(
        "{path}: file is too large (limit {} MB)",
        MAX_MEDIA_BYTES / (1024 * 1024)
    ))
}

fn read_checked(path: &str) -> Result<(Vec<u8>, &'static str), AppError> {
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_MEDIA_BYTES {
        return Err(too_large(path));
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 > MAX_MEDIA_BYTES {
        return Err(too_large(path));
    }
    let mime = detect_image_mime(&bytes).ok_or_else(|| {
        AppError::InvalidMedia(format!(
            "{path}: unsupported media type (only JPEG, PNG and WebP photos are accepted)"
        ))
    })?;
    Ok((bytes, mime))
}

fn filename(path: &str) -> Option<String> {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

pub fn read_media_file(path: &str) -> Result<AddMedia, AppError> {
    let (bytes, _mime) = read_checked(path)?;
    let exif_captured_at = read_exif_captured_at(&bytes);
    Ok(AddMedia {
        bytes,
        filename: filename(path),
        exif_captured_at,
    })
}

pub fn inspect_media_file(path: &str) -> Result<MediaDraft, AppError> {
    let (bytes, mime) = read_checked(path)?;
    let exif_captured_at = read_exif_captured_at(&bytes);
    let preview_data_url = data_url(mime, &bytes);
    Ok(MediaDraft {
        path: path.to_string(),
        filename: filename(path),
        mime: mime.to_string(),
        byte_len: bytes.len() as u64,
        exif_captured_at,
        preview_data_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

    fn write_file(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> String {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn decode_data_url(url: &str) -> (String, Vec<u8>) {
        let rest = url.strip_prefix("data:").unwrap();
        let (meta, payload) = rest.split_once(',').unwrap();
        let mime = meta.strip_suffix(";base64").unwrap().to_string();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload)
            .unwrap();
        (mime, bytes)
    }

    fn tiff_with_tag(tag: u16, ascii: &str) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"II*\0");
        data.extend_from_slice(&8u32.to_le_bytes());
        // IFD0: one ExifIFDPointer entry pointing at offset 26.
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&0x8769u16.to_le_bytes());
        data.extend_from_slice(&4u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&26u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        // Exif IFD at 26: one ASCII entry whose data starts at offset 44.
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&tag.to_le_bytes());
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&(ascii.len() as u32 + 1).to_le_bytes());
        data.extend_from_slice(&44u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(ascii.as_bytes());
        data.push(0);
        data
    }

    fn jpeg_with_exif_datetime(dt: &str) -> Vec<u8> {
        let tiff = tiff_with_tag(0x9003, dt);
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let len = 2 + 6 + tiff.len();
        jpeg.extend_from_slice(&(len as u16).to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn inspect_returns_preview_and_metadata_for_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(&dir, "Photo \"A\".JPG", &JPEG_BYTES);
        let draft = inspect_media_file(&path).unwrap();
        assert_eq!(draft.path, path);
        assert_eq!(draft.filename.as_deref(), Some("Photo \"A\".JPG"));
        assert_eq!(draft.mime, "image/jpeg");
        assert_eq!(draft.byte_len, 7);
        assert_eq!(draft.exif_captured_at, None);
        assert!(draft
            .preview_data_url
            .starts_with("data:image/jpeg;base64,"));
        let (mime, decoded) = decode_data_url(&draft.preview_data_url);
        assert_eq!(mime, "image/jpeg");
        assert_eq!(decoded, JPEG_BYTES);
    }

    #[test]
    fn inspect_reads_exif_datetime_original_hint_without_changing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = jpeg_with_exif_datetime("2026:12:24 09:05:30");
        let path = write_file(&dir, "camera.jpg", &fixture);
        let draft = inspect_media_file(&path).unwrap();
        assert_eq!(draft.exif_captured_at, Some(1_798_103_130_000));
        let read = read_media_file(&path).unwrap();
        assert_eq!(read.bytes, fixture);
        assert_eq!(read.exif_captured_at, Some(1_798_103_130_000));
        assert_eq!(read.filename.as_deref(), Some("camera.jpg"));
        let on_disk = std::fs::read(&path).unwrap();
        assert_eq!(on_disk, fixture);
    }

    #[test]
    fn rejects_oversize_files_without_changing_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.jpg");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_MEDIA_BYTES + 1).unwrap();
        drop(file);
        let path_str = path.to_string_lossy().into_owned();
        match inspect_media_file(&path_str) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains("too large"), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }
        match read_media_file(&path_str) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains("too large"), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }
        assert_eq!(std::fs::metadata(&path).unwrap().len(), MAX_MEDIA_BYTES + 1);
    }

    #[test]
    fn inspect_rejects_non_image_empty_and_truncated_files() {
        let dir = tempfile::tempdir().unwrap();
        let text = write_file(&dir, "notes.jpg", b"hello");
        match inspect_media_file(&text) {
            Err(AppError::InvalidMedia(msg)) => assert!(msg.contains(&text), "msg: {msg}"),
            other => panic!("expected InvalidMedia, got {other:?}"),
        }
        let empty = write_file(&dir, "empty.jpg", b"");
        assert!(matches!(
            inspect_media_file(&empty),
            Err(AppError::InvalidMedia(_))
        ));
        let truncated = write_file(&dir, "short.jpg", &[0xFF, 0xD8]);
        assert!(matches!(
            inspect_media_file(&truncated),
            Err(AppError::InvalidMedia(_))
        ));
        let missing = dir.path().join("missing.jpg");
        let missing_str = missing.to_string_lossy().into_owned();
        match inspect_media_file(&missing_str) {
            Err(AppError::Io(err)) => assert_eq!(err.kind(), std::io::ErrorKind::NotFound),
            other => panic!("expected Io error, got {other:?}"),
        }
    }
}
