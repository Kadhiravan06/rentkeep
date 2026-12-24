//! EXIF capture-time hint extraction (reads only `DateTimeOriginal`).

use exif::{In, Reader, Tag, Value};
use std::io::Cursor;

pub fn read_exif_captured_at(bytes: &[u8]) -> Option<i64> {
    let exif = Reader::new()
        .read_from_container(&mut Cursor::new(bytes))
        .ok()?;
    let field = exif.get_field(Tag::DateTimeOriginal, In::PRIMARY)?;
    let raw = match &field.value {
        Value::Ascii(parts) => parts.first()?,
        _ => return None,
    };
    let text = std::str::from_utf8(raw).ok()?.trim_end_matches('\0');
    parse_exif_datetime(text)
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> Option<i64> {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
        4 | 6 | 9 | 11 => Some(30),
        2 => Some(if is_leap_year(year) { 29 } else { 28 }),
        _ => None,
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_exif_datetime(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 19 {
        return None;
    }
    if bytes[4] != b':'
        || bytes[7] != b':'
        || bytes[10] != b' '
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let slice = &bytes[range];
        if !slice.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut value = 0i64;
        for &b in slice {
            value = value * 10 + i64::from(b - b'0');
        }
        Some(value)
    };
    let year = digits(0..4)?;
    let month = digits(5..7)?;
    let day = digits(8..10)?;
    let hour = digits(11..13)?;
    let minute = digits(14..16)?;
    let second = digits(17..19)?;
    if !(1..=9999).contains(&year) {
        return None;
    }
    let max_day = days_in_month(year, month)?;
    if day < 1 || day > max_day || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?;
    seconds.checked_mul(1000)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn exif_with_datetime(dt: &str) -> Vec<u8> {
        tiff_with_tag(0x9003, dt)
    }

    fn exif_with_date_digitized_only(dt: &str) -> Vec<u8> {
        tiff_with_tag(0x9004, dt)
    }

    fn exif_with_gps_only() -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"II*\0");
        data.extend_from_slice(&8u32.to_le_bytes());
        // IFD0: GPSInfo pointer to offset 26.
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&0x8825u16.to_le_bytes());
        data.extend_from_slice(&4u16.to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&26u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        // GPS IFD at 26: GPSLatitudeRef "N\0" at offset 44.
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&0x0001u16.to_le_bytes());
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(&44u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(b"N\0");
        data
    }

    #[test]
    fn reads_datetime_original_as_utc_ms() {
        assert_eq!(
            read_exif_captured_at(&exif_with_datetime("2026:12:24 09:05:30")),
            Some(1_798_103_130_000)
        );
        assert_eq!(
            read_exif_captured_at(&exif_with_datetime("2024:02:29 23:59:59")),
            Some(1_709_251_199_000)
        );
    }

    #[test]
    fn ignores_non_datetime_original_and_gps_only_exif() {
        assert_eq!(
            read_exif_captured_at(&exif_with_date_digitized_only("2026:12:24 09:05:30")),
            None
        );
        assert_eq!(read_exif_captured_at(&exif_with_gps_only()), None);
        assert_eq!(read_exif_captured_at(b"not an image"), None);
    }

    #[test]
    fn rejects_invalid_or_malformed_exif_dates() {
        for bad in [
            "2026:13:01 00:00:00",
            "2026:02:29 00:00:00",
            "2026:12:24 24:00:00",
            "2026-12-24 09:05:30",
            "garbage",
        ] {
            assert_eq!(
                read_exif_captured_at(&exif_with_datetime(bad)),
                None,
                "{bad}"
            );
        }
        assert_eq!(
            read_exif_captured_at(&exif_with_datetime("2026:12:24 09:05:30")[..20]),
            None
        );
    }
}
