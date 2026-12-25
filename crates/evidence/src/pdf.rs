//! Deterministic PDF rendering for evidence packs.

use crate::error::EvidenceError;
use crate::manifest::{
    is_lower_hex_32, validate_export_date, PackManifest, MANIFEST_FILE, MEDIA_DIR, PACK_FORMAT,
    PDF_FILE,
};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::BTreeMap;
use std::io::Write;

const PAGE_WIDTH: f64 = 595.0;
const PAGE_HEIGHT: f64 = 842.0;
const MARGIN: f64 = 48.0;
const CONTENT_BOTTOM: f64 = 64.0;
const FOOTER_Y: f64 = 30.0;

/// Format Unix milliseconds as a UTC civil timestamp.
pub fn format_utc_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

fn winansi_byte(ch: char) -> u8 {
    match ch {
        ' '..='~' => ch as u8,
        '\u{00A0}'..='\u{00FF}' => ch as u32 as u8,
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        _ => b'?',
    }
}

fn escape_pdf_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        let byte = winansi_byte(ch);
        match byte {
            b'\\' => out.push_str("\\\\"),
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            0x20..=0x7E => out.push(byte as char),
            _ => out.push_str(&format!("\\{byte:03o}")),
        }
    }
    out
}

fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut out = Vec::new();
    let normalized = text.replace('\r', "");
    for raw_line in normalized.split('\n') {
        let cleaned: String = raw_line
            .chars()
            .map(|ch| if ch == '\t' { ' ' } else { ch })
            .collect();
        if cleaned.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_len = 0usize;
        for word in cleaned.split_whitespace() {
            let word_len = word.chars().count();
            if word_len > max_chars {
                if current_len > 0 {
                    out.push(std::mem::take(&mut current));
                }
                let mut chunk = String::new();
                let mut chunk_len = 0usize;
                for ch in word.chars() {
                    if chunk_len == max_chars {
                        out.push(std::mem::take(&mut chunk));
                        chunk_len = 0;
                    }
                    chunk.push(ch);
                    chunk_len += 1;
                }
                current = chunk;
                current_len = chunk_len;
                continue;
            }
            if current_len == 0 {
                current.push_str(word);
                current_len = word_len;
            } else if current_len + 1 + word_len <= max_chars {
                current.push(' ');
                current.push_str(word);
                current_len += 1 + word_len;
            } else {
                out.push(std::mem::take(&mut current));
                current.push_str(word);
                current_len = word_len;
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

struct EmbeddedImage {
    name: String,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

#[derive(Default)]
struct ImageRegistry {
    images: Vec<EmbeddedImage>,
    by_sha: BTreeMap<String, usize>,
}

impl ImageRegistry {
    fn ensure_image(
        &mut self,
        sha: &str,
        media: &BTreeMap<String, Vec<u8>>,
    ) -> Option<(String, f64, f64)> {
        if let Some(&idx) = self.by_sha.get(sha) {
            let image = &self.images[idx];
            return Some((
                image.name.clone(),
                f64::from(image.width),
                f64::from(image.height),
            ));
        }
        let bytes = media.get(sha)?;
        let (width, height, data) = decode_preview(bytes)?;
        let idx = self.images.len();
        let name = format!("Im{}", idx + 1);
        self.images.push(EmbeddedImage {
            name: name.clone(),
            width,
            height,
            data,
        });
        self.by_sha.insert(sha.to_string(), idx);
        Some((name, f64::from(width), f64::from(height)))
    }
}

fn decode_preview(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let decoded = if decoded.width() > 640 || decoded.height() > 640 {
        decoded.thumbnail(640, 640)
    } else {
        decoded
    };
    let rgb = decoded.to_rgb8();
    let width = rgb.width();
    let height = rgb.height();
    if width == 0 || height == 0 {
        return None;
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
    encoder.write_all(rgb.as_raw()).ok()?;
    let data = encoder.finish().ok()?;
    Some((width, height, data))
}

struct Layout {
    pages: Vec<String>,
    y: f64,
    images: ImageRegistry,
}

impl Layout {
    fn new() -> Self {
        Self {
            pages: vec![String::new()],
            y: PAGE_HEIGHT - MARGIN,
            images: ImageRegistry::default(),
        }
    }

    fn new_page(&mut self) {
        self.pages.push(String::new());
        self.y = PAGE_HEIGHT - MARGIN;
    }

    fn ensure_space(&mut self, needed: f64) {
        if self.y - needed < CONTENT_BOTTOM {
            self.new_page();
        }
    }

    fn push(&mut self, command: &str) {
        if let Some(page) = self.pages.last_mut() {
            page.push_str(command);
        }
    }

    fn text_block(&mut self, text: &str, bold: bool, size: u32, gap_after: f64) {
        let size_f = f64::from(size);
        let line_height = if size == 9 { 12.0 } else { size_f * 1.4 };
        let max_chars = (((PAGE_WIDTH - 2.0 * MARGIN) / (size_f * 0.6)).floor() as usize).min(88);
        let font = if bold { "F2" } else { "F1" };
        for line in wrap_text(text, max_chars) {
            self.ensure_space(line_height);
            self.y -= line_height;
            if !line.is_empty() {
                let baseline = self.y + 2.0;
                let command = format!(
                    "BT /{font} {size} Tf {MARGIN} {baseline:.2} Td ({}) Tj ET\n",
                    escape_pdf_text(&line)
                );
                self.push(&command);
            }
        }
        if gap_after > 0.0 {
            self.y -= gap_after;
        }
    }

    fn image(&mut self, name: &str, display_w: f64, display_h: f64) {
        self.y -= 4.0;
        self.ensure_space(display_h + 8.0);
        let bottom = self.y - display_h;
        let command =
            format!("q {display_w:.2} 0 0 {display_h:.2} {MARGIN} {bottom:.2} cm /{name} Do Q\n");
        self.push(&command);
        self.y = bottom - 8.0;
    }

    fn append_footers(&mut self) {
        let total = self.pages.len();
        for (index, page) in self.pages.iter_mut().enumerate() {
            page.push_str(&format!(
                "BT /F1 9 Tf {MARGIN} {FOOTER_Y} Td (tenant-evidence - page {} of {total}) Tj ET\n",
                index + 1
            ));
        }
    }
}

fn payload_str<'a>(payload: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(serde_json::Value::as_str)
}

/// Render a deterministic evidence-pack PDF for the manifest and media bytes.
pub fn render_pack_pdf(
    manifest: &PackManifest,
    manifest_sha256: &str,
    media: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, EvidenceError> {
    validate_export_date(&manifest.export_date)?;
    if !is_lower_hex_32(manifest_sha256) {
        return Err(EvidenceError::Pdf(
            "manifest SHA-256 is not lowercase 64-char hex".to_string(),
        ));
    }
    if manifest.format != PACK_FORMAT {
        return Err(EvidenceError::Pdf(format!(
            "unsupported pack format: {}",
            manifest.format
        )));
    }

    let mut layout = Layout::new();
    layout.text_block("tenant-evidence", true, 18, 6.0);
    layout.text_block("Tamper-evident evidence pack", true, 15, 12.0);
    layout.text_block(&format!("Vault id: {}", manifest.vault_id), false, 9, 0.0);
    layout.text_block(
        &format!("Export date: {}", manifest.export_date),
        false,
        9,
        0.0,
    );
    layout.text_block(&format!("Entries: {}", manifest.entry_count), false, 9, 0.0);
    layout.text_block(
        &format!("Chain head: {}", manifest.chain_head),
        false,
        9,
        0.0,
    );
    layout.text_block(
        &format!("Manifest SHA-256: {manifest_sha256}"),
        false,
        9,
        12.0,
    );
    layout.text_block(
        "This is a tamper-evident evidence record and not legal advice.",
        false,
        9,
        0.0,
    );
    layout.text_block(
        "Verification can show integrity since recording; it does not prove that timestamps or content are true.",
        false,
        9,
        0.0,
    );
    layout.text_block(
        "No external anchoring: someone with write access to the original vault could rewrite the entire chain from genesis. Without an external checkpoint this cannot be detected.",
        false,
        9,
        0.0,
    );
    layout.text_block("Run: tenant-evidence verify-pack <pack-dir>", false, 9, 0.0);
    layout.text_block(
        &format!(
            "The verifier checks {MANIFEST_FILE}, recomputes every entry hash and the chain head, verifies each file under {MEDIA_DIR}/<sha256> by SHA-256 and byte length, and confirms {PDF_FILE} exists."
        ),
        false,
        9,
        0.0,
    );
    layout.text_block(
        &format!("Compare the SHA-256 of {MANIFEST_FILE} with the Manifest SHA-256 printed above."),
        false,
        9,
        16.0,
    );

    for entry in &manifest.entries {
        let kind = payload_str(&entry.payload, "kind").unwrap_or("unknown");
        layout.ensure_space(72.0);
        layout.text_block(&format!("Entry #{} - {kind}", entry.seq), true, 12, 4.0);
        let title = payload_str(&entry.payload, "title").unwrap_or("");
        layout.text_block(&format!("Title: {title}"), false, 9, 0.0);
        let room = payload_str(&entry.payload, "room").unwrap_or("not set");
        layout.text_block(&format!("Room: {room}"), false, 9, 0.0);
        if let Some(recorded) = entry
            .payload
            .get("recorded_at")
            .and_then(serde_json::Value::as_i64)
        {
            layout.text_block(
                &format!("Recorded at: {} ({recorded} ms)", format_utc_ms(recorded)),
                false,
                9,
                0.0,
            );
        }
        match entry
            .payload
            .get("occurred_at")
            .and_then(serde_json::Value::as_i64)
        {
            Some(ms) => layout.text_block(
                &format!("Occurred at: {} ({ms} ms)", format_utc_ms(ms)),
                false,
                9,
                0.0,
            ),
            None => layout.text_block("Occurred at: not set", false, 9, 0.0),
        }
        if let Some(supersedes) = payload_str(&entry.payload, "supersedes_id") {
            layout.text_block(&format!("Supersedes: {supersedes}"), false, 9, 0.0);
        }
        let body = payload_str(&entry.payload, "body").unwrap_or("");
        layout.text_block("Body:", false, 9, 0.0);
        layout.text_block(body, false, 9, 6.0);

        for item in &entry.media {
            layout.text_block(
                &format!(
                    "Photo: {} ({}, {} bytes)",
                    item.file, item.mime, item.byte_len
                ),
                false,
                9,
                0.0,
            );
            match layout.images.ensure_image(&item.sha256, media) {
                Some((name, width, height)) => {
                    let scale = (240.0 / width).min(200.0 / height).min(1.0);
                    layout.image(&name, width * scale, height * scale);
                }
                None => {
                    layout.text_block("Photo preview unavailable for this file.", false, 9, 6.0)
                }
            }
        }

        layout.text_block(&format!("Entry id: {}", entry.id), false, 9, 0.0);
        layout.text_block(
            &format!("Previous hash: {}", entry.prev_hash),
            false,
            9,
            0.0,
        );
        layout.text_block(&format!("Entry hash: {}", entry.entry_hash), false, 9, 12.0);
    }

    layout.append_footers();

    let content_ids: Vec<usize> = (0..layout.pages.len()).map(|i| 3 + i).collect();
    let page_ids: Vec<usize> = (0..layout.pages.len())
        .map(|i| 3 + layout.pages.len() + i)
        .collect();
    let f1_id = 3 + 2 * layout.pages.len();
    let f2_id = f1_id + 1;
    let image_base_id = f2_id + 1;
    let resources_id = image_base_id + layout.images.images.len();
    let info_id = resources_id + 1;

    let mut objects: Vec<Vec<u8>> = Vec::new();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids = page_ids
        .iter()
        .map(std::string::ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            page_ids.len()
        )
        .into_bytes(),
    );
    for page in &layout.pages {
        objects
            .push(format!("<< /Length {} >>\nstream\n{page}\nendstream", page.len()).into_bytes());
    }
    for content_id in &content_ids {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources {resources_id} 0 R /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
    }
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    for image in &layout.images.images {
        objects.push(
            format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                image.width,
                image.height,
                image.data.len()
            )
            .into_bytes()
            .into_iter()
            .chain(image.data.iter().copied())
            .chain(b"\nendstream".iter().copied())
            .collect(),
        );
    }
    let mut xobjects = String::new();
    for (index, image) in layout.images.images.iter().enumerate() {
        if !xobjects.is_empty() {
            xobjects.push(' ');
        }
        xobjects.push_str(&format!("/{} {} 0 R", image.name, image_base_id + index));
    }
    objects.push(
        format!(
            "<< /ProcSet [/PDF /Text /ImageC] /Font << /F1 {f1_id} 0 R /F2 {f2_id} 0 R >> /XObject << {xobjects} >> >>"
        )
        .into_bytes(),
    );
    let yyyymmdd = manifest.export_date.replace('-', "");
    objects.push(
        format!(
            "<< /Title (tenant-evidence evidence pack) /Author (tenant-evidence) /Creator (tenant-evidence) /Producer (tenant-evidence) /CreationDate (D:{yyyymmdd}000000Z) /ModDate (D:{yyyymmdd}000000Z) >>"
        )
        .into_bytes(),
    );

    debug_assert_eq!(objects.len(), info_id);

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = pdf.len();
    let size = objects.len() + 1;
    pdf.extend_from_slice(format!("xref\n0 {size}\n").as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    let trailer = format!(
        "trailer\n<< /Size {size} /Root 1 0 R /Info {info_id} 0 R /ID [<{manifest_sha256}><{manifest_sha256}>] >>\nstartxref\n{xref_offset}\n%%EOF\n"
    );
    pdf.extend_from_slice(trailer.as_bytes());
    Ok(pdf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{PackEntry, PackMedia};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use serde_json::json;
    use std::collections::BTreeMap;
    use std::io::Cursor;
    use tenant_evidence_core::canonical_json;

    fn png_2x2() -> Vec<u8> {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(2, 2, Rgb([255, 0, 0])));
        let mut cursor = Cursor::new(Vec::new());
        image.write_to(&mut cursor, ImageFormat::Png).unwrap();
        cursor.into_inner()
    }

    fn test_manifest(export_date: &str) -> PackManifest {
        let png = png_2x2();
        let png_sha = crate::manifest::sha256_hex(&png);
        let h1 = "11".repeat(32);
        let h2 = "22".repeat(32);
        let zero = "0".repeat(64);
        PackManifest {
            format: PACK_FORMAT.to_string(),
            export_date: export_date.to_string(),
            vault_id: "vault-test-1".to_string(),
            chain_head: h2.clone(),
            entry_count: 2,
            entries: vec![
                PackEntry {
                    seq: 1,
                    id: "entry-1".to_string(),
                    entry_hash: h1.clone(),
                    prev_hash: zero.clone(),
                    payload: json!({
                        "schema": "tenant-evidence/entry/v1",
                        "entry_id": "entry-1",
                        "kind": "condition",
                        "title": "Leaking tap",
                        "body": "Kitchen tap drips",
                        "room": "Kitchen",
                        "recorded_at": 1_798_038_100_000i64,
                        "occurred_at": 1_798_038_043_000i64,
                        "supersedes_id": null,
                        "media": [{
                            "sha256": png_sha,
                            "mime": "image/png",
                            "byte_len": png.len()
                        }]
                    }),
                    media: vec![PackMedia {
                        sha256: png_sha.clone(),
                        file: format!("media/{png_sha}"),
                        mime: "image/png".to_string(),
                        byte_len: png.len() as u64,
                    }],
                },
                PackEntry {
                    seq: 2,
                    id: "entry-2".to_string(),
                    entry_hash: h2.clone(),
                    prev_hash: h1.clone(),
                    payload: json!({
                        "schema": "tenant-evidence/entry/v1",
                        "entry_id": "entry-2",
                        "kind": "note",
                        "title": "Second note",
                        "body": "No media here",
                        "room": null,
                        "recorded_at": 1_798_103_130_000i64,
                        "occurred_at": null,
                        "supersedes_id": null,
                        "media": []
                    }),
                    media: vec![],
                },
            ],
        }
    }

    fn media_map_for(
        manifest: &PackManifest,
        bytes: Vec<u8>,
        sha: &str,
    ) -> BTreeMap<String, Vec<u8>> {
        let mut map = BTreeMap::new();
        map.insert(sha.to_string(), bytes);
        let _ = manifest;
        map
    }

    #[test]
    fn format_utc_ms_cases() {
        assert_eq!(format_utc_ms(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc_ms(1_798_038_043_000), "2026-12-23 15:00:43 UTC");
        assert_eq!(format_utc_ms(1_798_103_130_000), "2026-12-24 09:05:30 UTC");
        assert_eq!(format_utc_ms(-1), "1969-12-31 23:59:59 UTC");
    }

    #[test]
    fn pdf_contains_required_wording_metadata_hashes_and_timestamps() {
        let payload = png_2x2();
        let png_sha = crate::manifest::sha256_hex(&payload);
        let manifest = test_manifest("2026-12-25");
        let manifest_bytes = canonical_json(&serde_json::to_value(&manifest).unwrap()).unwrap();
        let manifest_sha = crate::manifest::sha256_hex(&manifest_bytes);
        let media = media_map_for(&manifest, payload, &png_sha);

        let pdf = render_pack_pdf(&manifest, &manifest_sha, &media).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf);
        for needle in [
            "xref",
            "startxref",
            "Tamper-evident evidence pack",
            "tamper-evident evidence record and not legal advice",
            "No external anchoring",
            "tenant-evidence verify-pack",
            "manifest.json",
            "media/<sha256>",
            "evidence-pack.pdf",
            "Manifest SHA-256",
            &manifest.chain_head,
            "Previous hash:",
            "Entry hash:",
            "Leaking tap",
            "Kitchen tap drips",
            "Kitchen",
            "Entry #1 - condition",
            "Second note",
            "2026-12-23 15:00:43 UTC",
            "2026-12-24 09:05:30 UTC",
            "/CreationDate (D:20261225000000Z)",
            "/ModDate (D:20261225000000Z)",
            "/Producer (tenant-evidence)",
            &format!("/ID [<{manifest_sha}><{manifest_sha}>]"),
        ] {
            assert!(text.contains(needle), "missing {needle}");
        }
        assert!(!text.to_lowercase().contains("court-admissible"));

        let marker = b"startxref\n";
        let marker_pos = pdf
            .windows(marker.len())
            .rposition(|window| window == marker)
            .unwrap();
        let digits: String = pdf[marker_pos + marker.len()..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .map(|byte| *byte as char)
            .collect();
        let offset: usize = digits.parse().unwrap();
        assert!(pdf[offset..].starts_with(b"xref\n"));
        let xref_text = String::from_utf8_lossy(&pdf[offset..]);
        let size_line = xref_text.lines().nth(1).unwrap();
        let size: usize = size_line.strip_prefix("0 ").unwrap().parse().unwrap();
        let object_count = pdf
            .windows(b" 0 obj".len())
            .filter(|window| *window == b" 0 obj")
            .count();
        assert_eq!(size, object_count + 1);
    }

    #[test]
    fn pdf_is_deterministic_and_date_dependent() {
        let payload = png_2x2();
        let png_sha = crate::manifest::sha256_hex(&payload);
        let manifest = test_manifest("2026-12-25");
        let manifest_sha = "ab".repeat(32);
        let media = media_map_for(&manifest, payload, &png_sha);

        let first = render_pack_pdf(&manifest, &manifest_sha, &media).unwrap();
        let second = render_pack_pdf(&manifest, &manifest_sha, &media).unwrap();
        assert_eq!(first, second);

        let mut other = manifest.clone();
        other.export_date = "2026-12-26".to_string();
        let other_pdf = render_pack_pdf(&other, &manifest_sha, &media).unwrap();
        assert_ne!(first, other_pdf);
        let other_text = String::from_utf8_lossy(&other_pdf);
        assert!(other_text.contains("D:20261226000000Z"));
    }

    #[test]
    fn pdf_embeds_decodable_images_and_placeholders_invalid_ones() {
        let payload = png_2x2();
        let png_sha = crate::manifest::sha256_hex(&payload);
        let manifest = test_manifest("2026-12-25");
        let manifest_sha = "cd".repeat(32);
        let media = media_map_for(&manifest, payload.clone(), &png_sha);
        let pdf = render_pack_pdf(&manifest, &manifest_sha, &media).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        for needle in [
            "/Subtype /Image",
            "/ColorSpace /DeviceRGB",
            "/Filter /FlateDecode",
            "/Width 2",
            "/Height 2",
        ] {
            assert!(text.contains(needle), "missing {needle}");
        }

        let invalid = vec![0xFFu8, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        let invalid_sha = crate::manifest::sha256_hex(&invalid);
        let mut invalid_manifest = test_manifest("2026-12-25");
        invalid_manifest.entries[0].media[0].sha256 = invalid_sha.clone();
        invalid_manifest.entries[0].media[0].file = format!("media/{invalid_sha}");
        invalid_manifest.entries[0].media[0].mime = "image/jpeg".to_string();
        invalid_manifest.entries[0].media[0].byte_len = 7;
        let mut bad_media = BTreeMap::new();
        bad_media.insert(invalid_sha.clone(), invalid);
        let bad_pdf = render_pack_pdf(&invalid_manifest, &manifest_sha, &bad_media).unwrap();
        let bad_text = String::from_utf8_lossy(&bad_pdf);
        assert!(bad_text.contains("Photo preview unavailable for this file."));
        assert!(bad_text.contains(&format!("media/{invalid_sha}")));

        let missing_pdf = render_pack_pdf(&manifest, &manifest_sha, &BTreeMap::new()).unwrap();
        let missing_text = String::from_utf8_lossy(&missing_pdf);
        assert!(missing_text.contains("Photo preview unavailable for this file."));
    }

    #[test]
    fn pdf_wraps_long_text_multiple_pages_and_unicode() {
        let manifest = test_manifest("2026-12-25");
        let mut manifest = manifest;
        let long_body = format!(
            "line one \"quotes\" (parens) \\backslash\\\n{}\n😀 管理 \u{1}",
            "word ".repeat(700)
        );
        manifest.entries[1].payload["body"] = json!(long_body);
        let manifest_sha = "ef".repeat(32);
        let pdf = render_pack_pdf(&manifest, &manifest_sha, &BTreeMap::new()).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("page 1 of"));
        let page_count = text.matches("/Type /Page ").count();
        assert!(page_count >= 2, "page count {page_count}");
        assert_eq!(text.matches("/Type /Pages").count(), 1);
        assert!(text.contains('?'));
        assert!(!pdf.windows("😀".len()).any(|w| w == "😀".as_bytes()));
        let again = render_pack_pdf(&manifest, &manifest_sha, &BTreeMap::new()).unwrap();
        assert_eq!(pdf, again);
    }
}
