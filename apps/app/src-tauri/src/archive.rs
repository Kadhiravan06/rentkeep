//! Deterministic stored ZIP writer for sharing exported packs on Android.
//! No compression and fixed timestamps keep output stable and dependency-free.

use crate::error::AppError;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const CENTRAL_HEADER_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const METHOD_STORED: u16 = 0;
const FLAG_UTF8: u16 = 0x0800;
const VERSION_NEEDED: u16 = 20;
const DOS_TIME: u16 = 0;
// 1980-01-01: fixed timestamp so repeated exports have identical archive bytes.
const DOS_DATE: u16 = 0x0021;
const MAX_ENTRIES: usize = u16::MAX as usize;

fn archive_err(message: impl Into<String>) -> AppError {
    AppError::Archive(message.into())
}

/// Standard IEEE CRC-32 (`0xEDB88320` reflected polynomial).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = if crc & 1 == 1 { 0xEDB8_8320 } else { 0 };
            crc = (crc >> 1) ^ mask;
        }
    }
    !crc
}

fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0xEDB8_8320
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    table
}

fn crc32_reader(reader: &mut impl Read) -> io::Result<(u32, u64)> {
    // Compute CRC in one streaming pass without keeping the file in memory.
    let table = crc_table();
    let mut crc = 0xFFFF_FFFFu32;
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        for &byte in &buffer[..read] {
            crc = table[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8);
        }
    }
    Ok((!crc, total))
}

/// Copy `reader` into `writer` exactly once while computing the size and CRC of the
/// bytes actually written, closing the read/compute/copy race for stored entries.
fn copy_with_crc(reader: &mut impl Read, writer: &mut impl Write) -> io::Result<(u32, u64)> {
    let table = crc_table();
    let mut crc = 0xFFFF_FFFFu32;
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read])?;
        total += read as u64;
        for &byte in &buffer[..read] {
            crc = table[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8);
        }
    }
    Ok((!crc, total))
}

fn collect_files(
    dir: &Path,
    prefix: &str,
    out: &mut BTreeMap<String, PathBuf>,
) -> Result<(), AppError> {
    let entries = fs::read_dir(dir)
        .map_err(|err| archive_err(format!("could not read directory {}: {err}", dir.display())))?;
    for entry in entries {
        let entry =
            entry.map_err(|err| archive_err(format!("could not read directory entry: {err}")))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(archive_err(format!(
                "refusing to archive symlink: {}",
                path.display()
            )));
        }
        let raw_name = entry.file_name();
        let name = raw_name.to_str().ok_or_else(|| {
            archive_err(format!(
                "refusing to archive non-UTF-8 file name in {}",
                dir.display()
            ))
        })?;
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains('/')
            || name.contains('\\')
            || name.contains('\0')
        {
            return Err(archive_err(format!("unsafe archive entry name: {name:?}")));
        }
        let relative = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        };
        if file_type.is_dir() {
            collect_files(&path, &relative, out)?;
        } else if file_type.is_file() {
            out.insert(relative, path);
        } else {
            return Err(archive_err(format!(
                "refusing to archive unsupported file type: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

struct CentralRecord {
    name: Vec<u8>,
    crc: u32,
    size: u32,
    offset: u32,
}

fn write_u16(writer: &mut impl Write, value: u16) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn write_u32(writer: &mut impl Write, value: u32) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn create_temp_file(target: &Path) -> Result<(PathBuf, File), AppError> {
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| archive_err("archive target has no UTF-8 file name"))?;
    let pid = std::process::id();
    for attempt in 0..1_000u32 {
        let candidate = parent.join(format!(".{file_name}.partial-{pid}-{attempt}"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Err(archive_err("could not create temporary archive file"))
}

fn write_archive(target: &Path, entries: &BTreeMap<String, PathBuf>) -> Result<(), AppError> {
    if entries.len() > MAX_ENTRIES {
        return Err(archive_err("too many archive entries for ZIP"));
    }
    let (temp_path, file) = create_temp_file(target)?;
    let result = (|| -> Result<(), AppError> {
        let mut writer = BufWriter::new(file);
        let mut central = Vec::with_capacity(entries.len());
        let mut offset = 0u64;
        for (name, path) in entries {
            let name_bytes = name.as_bytes().to_vec();
            if name_bytes.len() > u16::MAX as usize {
                return Err(archive_err("archive entry name is too long"));
            }
            if offset > u32::MAX as u64 {
                return Err(archive_err("archive is too large for ZIP"));
            }
            let header_offset = writer.stream_position().map_err(AppError::Io)?;
            if header_offset != offset {
                return Err(archive_err("archive offset tracking error"));
            }
            write_u32(&mut writer, LOCAL_HEADER_SIG)?;
            write_u16(&mut writer, VERSION_NEEDED)?;
            write_u16(&mut writer, FLAG_UTF8)?;
            write_u16(&mut writer, METHOD_STORED)?;
            write_u16(&mut writer, DOS_TIME)?;
            write_u16(&mut writer, DOS_DATE)?;
            // Placeholder CRC/size fields are patched after the single copy pass.
            write_u32(&mut writer, 0)?;
            write_u32(&mut writer, 0)?;
            write_u32(&mut writer, 0)?;
            write_u16(&mut writer, name_bytes.len() as u16)?;
            write_u16(&mut writer, 0)?;
            writer.write_all(&name_bytes)?;
            let mut source = File::open(path)?;
            let (crc, size) = copy_with_crc(&mut source, &mut writer)?;
            if size > u32::MAX as u64 {
                return Err(archive_err(format!("archive entry is too large: {name}")));
            }
            writer.flush()?;
            let end_offset = writer.stream_position().map_err(AppError::Io)?;
            writer.seek(SeekFrom::Start(header_offset + 14))?;
            write_u32(&mut writer, crc)?;
            write_u32(&mut writer, size as u32)?;
            write_u32(&mut writer, size as u32)?;
            writer.seek(SeekFrom::Start(end_offset))?;
            let record = CentralRecord {
                name: name_bytes,
                crc,
                size: size as u32,
                offset: offset as u32,
            };
            offset = offset
                .checked_add(30 + record.name.len() as u64 + size)
                .ok_or_else(|| archive_err("archive size overflow"))?;
            central.push(record);
        }
        let central_offset = offset;
        for record in &central {
            write_u32(&mut writer, CENTRAL_HEADER_SIG)?;
            write_u16(&mut writer, VERSION_NEEDED)?;
            write_u16(&mut writer, VERSION_NEEDED)?;
            write_u16(&mut writer, FLAG_UTF8)?;
            write_u16(&mut writer, METHOD_STORED)?;
            write_u16(&mut writer, DOS_TIME)?;
            write_u16(&mut writer, DOS_DATE)?;
            write_u32(&mut writer, record.crc)?;
            write_u32(&mut writer, record.size)?;
            write_u32(&mut writer, record.size)?;
            write_u16(&mut writer, record.name.len() as u16)?;
            write_u16(&mut writer, 0)?;
            write_u16(&mut writer, 0)?;
            write_u16(&mut writer, 0)?;
            write_u16(&mut writer, 0)?;
            write_u32(&mut writer, 0)?;
            write_u32(&mut writer, record.offset)?;
            writer.write_all(&record.name)?;
        }
        let central_size = writer
            .stream_position()
            .map_err(AppError::Io)?
            .checked_sub(central_offset)
            .ok_or_else(|| archive_err("archive central directory offset error"))?;
        if central_offset > u32::MAX as u64 || central_size > u32::MAX as u64 {
            return Err(archive_err("archive is too large for ZIP"));
        }
        write_u32(&mut writer, EOCD_SIG)?;
        write_u16(&mut writer, 0)?;
        write_u16(&mut writer, 0)?;
        write_u16(&mut writer, central.len() as u16)?;
        write_u16(&mut writer, central.len() as u16)?;
        write_u32(&mut writer, central_size as u32)?;
        write_u32(&mut writer, central_offset as u32)?;
        write_u16(&mut writer, 0)?;
        let file = writer
            .into_inner()
            .map_err(|err| AppError::Io(err.into_error()))?;
        file.sync_all()?;
        verify_archive_file(&temp_path, entries)?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temp_path, target) {
        let _ = fs::remove_file(&temp_path);
        return Err(err.into());
    }
    sync_parent_dir(target)?;
    Ok(())
}

#[cfg(unix)]
fn sync_parent_dir(path: &Path) -> Result<(), AppError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_dir(_path: &Path) -> Result<(), AppError> {
    Ok(())
}

/// Re-open a just-written archive and check that every expected entry is present
/// exactly once, stored uncompressed, with local/central headers and CRC consistent
/// with the bytes on disk. Fails closed before the archive is moved into place.
fn verify_archive_file(path: &Path, expected: &BTreeMap<String, PathBuf>) -> Result<(), AppError> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if length < 22 {
        return Err(archive_err("archive verification failed: file too short"));
    }
    file.seek(SeekFrom::End(-22))?;
    let mut eocd = [0u8; 22];
    file.read_exact(&mut eocd)?;
    if u32::from_le_bytes(eocd[0..4].try_into().unwrap()) != EOCD_SIG {
        return Err(archive_err("archive verification failed: missing EOCD"));
    }
    if u16::from_le_bytes(eocd[20..22].try_into().unwrap()) != 0 {
        return Err(archive_err(
            "archive verification failed: unexpected comment",
        ));
    }
    let total = u16::from_le_bytes(eocd[10..12].try_into().unwrap()) as usize;
    let central_size = u32::from_le_bytes(eocd[12..16].try_into().unwrap()) as u64;
    let central_offset = u32::from_le_bytes(eocd[16..20].try_into().unwrap()) as u64;
    if total != expected.len()
        || central_offset + central_size != length - 22
        || u16::from_le_bytes(eocd[8..10].try_into().unwrap()) as usize != total
    {
        return Err(archive_err(
            "archive verification failed: central directory summary mismatch",
        ));
    }
    file.seek(SeekFrom::Start(central_offset))?;
    let mut seen = BTreeSet::new();
    for index in 0..total {
        let mut fixed = [0u8; 46];
        file.read_exact(&mut fixed)?;
        if u32::from_le_bytes(fixed[0..4].try_into().unwrap()) != CENTRAL_HEADER_SIG {
            return Err(archive_err(format!(
                "archive verification failed: bad central record {index}"
            )));
        }
        let flags = u16::from_le_bytes(fixed[8..10].try_into().unwrap());
        let method = u16::from_le_bytes(fixed[10..12].try_into().unwrap());
        let crc = u32::from_le_bytes(fixed[16..20].try_into().unwrap());
        let size = u32::from_le_bytes(fixed[20..24].try_into().unwrap());
        if method != METHOD_STORED || flags != FLAG_UTF8 {
            return Err(archive_err(format!(
                "archive verification failed: unsupported entry format at {index}"
            )));
        }
        let name_len = u16::from_le_bytes(fixed[28..30].try_into().unwrap()) as usize;
        let extra_len = u16::from_le_bytes(fixed[30..32].try_into().unwrap()) as usize;
        let comment_len = u16::from_le_bytes(fixed[32..34].try_into().unwrap()) as usize;
        let local_offset = u32::from_le_bytes(fixed[42..46].try_into().unwrap()) as u64;
        let mut name_bytes = vec![0u8; name_len];
        file.read_exact(&mut name_bytes)?;
        let name = String::from_utf8(name_bytes)
            .map_err(|_| archive_err("archive verification failed: non-UTF-8 name"))?;
        if !expected.contains_key(&name) || !seen.insert(name.clone()) {
            return Err(archive_err(format!(
                "archive verification failed: unexpected entry {name}"
            )));
        }
        let resume = file
            .stream_position()
            .map_err(AppError::Io)?
            .checked_add((extra_len + comment_len) as u64)
            .ok_or_else(|| archive_err("archive verification failed: offset overflow"))?;
        if local_offset + 30 > length {
            return Err(archive_err(format!(
                "archive verification failed: entry offset out of range for {name}"
            )));
        }
        file.seek(SeekFrom::Start(local_offset))?;
        let mut local = [0u8; 30];
        file.read_exact(&mut local)?;
        if u32::from_le_bytes(local[0..4].try_into().unwrap()) != LOCAL_HEADER_SIG {
            return Err(archive_err(format!(
                "archive verification failed: bad local header for {name}"
            )));
        }
        let local_flags = u16::from_le_bytes(local[6..8].try_into().unwrap());
        let local_method = u16::from_le_bytes(local[8..10].try_into().unwrap());
        let local_crc = u32::from_le_bytes(local[14..18].try_into().unwrap());
        let local_size = u32::from_le_bytes(local[22..26].try_into().unwrap());
        let local_name_len = u16::from_le_bytes(local[26..28].try_into().unwrap()) as usize;
        let local_extra_len = u16::from_le_bytes(local[28..30].try_into().unwrap()) as usize;
        if local_flags != flags || local_method != method || local_crc != crc || local_size != size
        {
            return Err(archive_err(format!(
                "archive verification failed: header mismatch for {name}"
            )));
        }
        let mut local_name = vec![0u8; local_name_len];
        file.read_exact(&mut local_name)?;
        if local_name != name.as_bytes() {
            return Err(archive_err(format!(
                "archive verification failed: name mismatch for {name}"
            )));
        }
        let data_start = local_offset + 30 + local_name_len as u64 + local_extra_len as u64;
        if data_start + size as u64 > length {
            return Err(archive_err(format!(
                "archive verification failed: data out of range for {name}"
            )));
        }
        file.seek(SeekFrom::Start(data_start))?;
        let mut limited = (&mut file).take(size as u64);
        let (computed, read) = crc32_reader(&mut limited)?;
        if read != size as u64 || computed != crc {
            return Err(archive_err(format!(
                "archive verification failed: CRC mismatch for {name}"
            )));
        }
        file.seek(SeekFrom::Start(resume))?;
    }
    if seen.len() != expected.len() {
        return Err(archive_err(
            "archive verification failed: missing expected entries",
        ));
    }
    Ok(())
}

/// Zip every regular file under `dir` (nested paths preserved, `/` separators) into
/// `zip_path` using stored entries and a fixed timestamp. Rejects symlinks, special files,
/// non-UTF-8 names and traversal-unsafe names. The target is replaced atomically.
pub fn zip_directory(dir: &Path, zip_path: &Path) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(dir)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        return Err(archive_err(format!(
            "archive source is not a regular directory: {}",
            dir.display()
        )));
    }
    let mut entries = BTreeMap::new();
    collect_files(dir, "", &mut entries)?;
    write_archive(zip_path, &entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tenant_evidence_core::{EntryKind, NewEntry, Vault};
    use tenant_evidence_evidence::{pack_dir_name, verify_pack, write_pack};

    struct ParsedEntry {
        name: String,
        data: Vec<u8>,
        flags: u16,
        method: u16,
        crc: u32,
    }

    fn parse_zip(bytes: &[u8]) -> Vec<ParsedEntry> {
        assert!(bytes.len() >= 22, "zip too short");
        let eocd_pos = (0..=bytes.len() - 22)
            .rev()
            .find(|&pos| u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) == EOCD_SIG)
            .expect("EOCD signature");
        assert_eq!(
            u16::from_le_bytes(bytes[eocd_pos + 20..eocd_pos + 22].try_into().unwrap()),
            0
        );
        let total =
            u16::from_le_bytes(bytes[eocd_pos + 10..eocd_pos + 12].try_into().unwrap()) as usize;
        let cd_size =
            u32::from_le_bytes(bytes[eocd_pos + 12..eocd_pos + 16].try_into().unwrap()) as usize;
        let cd_offset =
            u32::from_le_bytes(bytes[eocd_pos + 16..eocd_pos + 20].try_into().unwrap()) as usize;
        assert_eq!(cd_offset + cd_size, eocd_pos);
        let mut cursor = Cursor::new(&bytes[cd_offset..eocd_pos]);
        let mut entries = Vec::new();
        for _ in 0..total {
            let mut fixed = [0u8; 46];
            cursor.read_exact(&mut fixed).unwrap();
            assert_eq!(
                u32::from_le_bytes(fixed[0..4].try_into().unwrap()),
                CENTRAL_HEADER_SIG
            );
            let flags = u16::from_le_bytes(fixed[8..10].try_into().unwrap());
            let method = u16::from_le_bytes(fixed[10..12].try_into().unwrap());
            let crc = u32::from_le_bytes(fixed[16..20].try_into().unwrap());
            let size = u32::from_le_bytes(fixed[20..24].try_into().unwrap()) as usize;
            let name_len = u16::from_le_bytes(fixed[28..30].try_into().unwrap()) as usize;
            let local_offset = u32::from_le_bytes(fixed[42..46].try_into().unwrap()) as usize;
            let mut name_bytes = vec![0u8; name_len];
            cursor.read_exact(&mut name_bytes).unwrap();
            let name = String::from_utf8(name_bytes).unwrap();
            let local = &bytes[local_offset..];
            assert_eq!(
                u32::from_le_bytes(local[0..4].try_into().unwrap()),
                LOCAL_HEADER_SIG
            );
            let local_flags = u16::from_le_bytes(local[6..8].try_into().unwrap());
            let local_method = u16::from_le_bytes(local[8..10].try_into().unwrap());
            let local_crc = u32::from_le_bytes(local[14..18].try_into().unwrap());
            let local_size = u32::from_le_bytes(local[22..26].try_into().unwrap()) as usize;
            let local_name_len = u16::from_le_bytes(local[26..28].try_into().unwrap()) as usize;
            let local_extra_len = u16::from_le_bytes(local[28..30].try_into().unwrap()) as usize;
            assert_eq!(&local[30..30 + local_name_len], name.as_bytes());
            assert_eq!(local_flags, flags);
            assert_eq!(local_method, method);
            assert_eq!(local_crc, crc);
            assert_eq!(local_size, size);
            let data_start = 30 + local_name_len + local_extra_len;
            let data = local[data_start..data_start + size].to_vec();
            entries.push(ParsedEntry {
                name,
                data,
                flags,
                method,
                crc,
            });
        }
        assert_eq!(cursor.position(), cd_size as u64);
        entries
    }

    fn write_file(dir: &Path, relative: &str, bytes: &[u8]) {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn extract_zip(bytes: &[u8], out: &Path) {
        for entry in parse_zip(bytes) {
            let path = out.join(&entry.name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, &entry.data).unwrap();
        }
    }

    #[test]
    fn crc32_matches_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"hello"), 0x3610_A686);
    }

    #[test]
    fn zips_nested_directory_deterministically_with_stored_entries() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::create_dir_all(src.join("empty")).unwrap();
        write_file(&src, "a.txt", b"world");
        write_file(&src, "nested/b.bin", b"hello");
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let first = out.join("first.zip");
        let second = out.join("second.zip");
        zip_directory(&src, &first).unwrap();
        zip_directory(&src, &second).unwrap();
        let first_bytes = fs::read(&first).unwrap();
        let second_bytes = fs::read(&second).unwrap();
        assert_eq!(first_bytes, second_bytes);

        let entries = parse_zip(&first_bytes);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            vec!["a.txt", "nested/b.bin"]
        );
        for entry in &entries {
            assert_eq!(entry.method, METHOD_STORED);
            assert_eq!(entry.flags, FLAG_UTF8);
            assert_eq!(entry.crc, crc32(&entry.data));
        }
        assert_eq!(entries[0].data, b"world");
        assert_eq!(entries[1].data, b"hello");
        let extracted = dir.path().join("extracted");
        extract_zip(&first_bytes, &extracted);
        assert_eq!(fs::read(extracted.join("a.txt")).unwrap(), b"world");
        assert_eq!(fs::read(extracted.join("nested/b.bin")).unwrap(), b"hello");
        assert!(!extracted.join("empty").exists());

        let leftovers: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
    }

    #[test]
    fn empty_directory_produces_valid_empty_zip() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("empty-src");
        fs::create_dir(&src).unwrap();
        let zip = dir.path().join("empty.zip");
        zip_directory(&src, &zip).unwrap();
        let bytes = fs::read(&zip).unwrap();
        assert_eq!(bytes.len(), 22);
        assert!(parse_zip(&bytes).is_empty());
    }

    #[test]
    fn replaces_existing_target_and_cleans_temp_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(&src).unwrap();
        write_file(&src, "a.txt", b"one");
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let zip = out.join("pack.zip");
        fs::write(&zip, b"old").unwrap();
        zip_directory(&src, &zip).unwrap();
        assert_eq!(parse_zip(&fs::read(&zip).unwrap())[0].data, b"one");
        write_file(&src, "a.txt", b"two");
        zip_directory(&src, &zip).unwrap();
        assert_eq!(parse_zip(&fs::read(&zip).unwrap())[0].data, b"two");

        let directory_target = out.join("directory.zip");
        fs::create_dir(&directory_target).unwrap();
        assert!(zip_directory(&src, &directory_target).is_err());
        let leftovers: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
        assert!(!fs::read_dir(&directory_target).unwrap().any(|_| true));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_special_names_and_non_utf8_paths() {
        use std::os::unix::ffi::OsStringExt;
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(&src).unwrap();
        write_file(&src, "real.txt", b"data");
        symlink(src.join("real.txt"), src.join("link.txt")).unwrap();
        let zip = dir.path().join("out.zip");
        assert!(matches!(
            zip_directory(&src, &zip),
            Err(AppError::Archive(msg)) if msg.contains("symlink")
        ));
        assert!(!zip.exists());

        fs::remove_file(src.join("link.txt")).unwrap();
        fs::create_dir(src.join("sub")).unwrap();
        write_file(&src, "sub/file.txt", b"x");
        symlink(src.join("sub"), src.join("dirlink")).unwrap();
        assert!(matches!(
            zip_directory(&src, &zip),
            Err(AppError::Archive(_))
        ));
        fs::remove_file(src.join("dirlink")).unwrap();

        let non_utf8 = std::ffi::OsString::from_vec(vec![b'b', b'a', b'd', 0xFF]);
        fs::write(src.join(&non_utf8), b"x").unwrap();
        assert!(matches!(
            zip_directory(&src, &zip),
            Err(AppError::Archive(_))
        ));
        fs::remove_file(src.join(&non_utf8)).unwrap();

        let target_dir = dir.path().join("not-a-dir");
        fs::write(&target_dir, b"file").unwrap();
        assert!(matches!(
            zip_directory(&target_dir, &zip),
            Err(AppError::Archive(_))
        ));
    }

    #[test]
    fn verifies_written_archive_and_rejects_corrupted_crc() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(&src).unwrap();
        write_file(&src, "a.txt", b"world");
        write_file(&src, "nested/b.bin", b"hello");
        let zip = dir.path().join("out.zip");
        zip_directory(&src, &zip).unwrap();
        let mut expected = BTreeMap::new();
        for name in ["a.txt", "nested/b.bin"] {
            expected.insert(name.to_string(), src.join(name));
        }
        verify_archive_file(&zip, &expected).unwrap();

        // Flip one data byte without changing lengths: CRC verification must fail.
        let mut bytes = fs::read(&zip).unwrap();
        let pos = bytes
            .windows(5)
            .position(|window| window == b"world")
            .expect("entry data in archive");
        bytes[pos] ^= 0xFF;
        let corrupt = dir.path().join("corrupt.zip");
        fs::write(&corrupt, bytes).unwrap();
        match verify_archive_file(&corrupt, &expected) {
            Err(AppError::Archive(msg)) => assert!(msg.contains("CRC mismatch"), "msg: {msg}"),
            other => panic!("expected CRC mismatch, got {other:?}"),
        }
    }

    #[test]
    fn zips_exported_pack_that_extracts_and_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let vault_path = dir.path().join("vault.sqlite3");
        let mut vault = Vault::create(&vault_path, 1_000).unwrap();
        let snapshot = vault.add_room("Kitchen").unwrap();
        let kitchen = snapshot.id;
        let photo = dir.path().join("photo.jpg");
        fs::write(&photo, [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]).unwrap();
        vault
            .append_entry(NewEntry {
                kind: EntryKind::Condition,
                room_id: Some(kitchen),
                title: "Leaking tap".into(),
                body: "Kitchen tap drips".into(),
                occurred_at: None,
                recorded_at: 2_000,
                supersedes_id: None,
                media: vec![tenant_evidence_core::AddMedia {
                    bytes: fs::read(&photo).unwrap(),
                    filename: Some("photo.jpg".into()),
                    exif_captured_at: None,
                }],
            })
            .unwrap();
        let export_parent = dir.path().join("exports");
        fs::create_dir_all(&export_parent).unwrap();
        let summary = write_pack(&vault, "2026-12-25", &export_parent).unwrap();
        let pack_dir = export_parent.join(pack_dir_name("2026-12-25"));
        let zip = dir.path().join("evidence-pack-2026-12-25.zip");
        zip_directory(&pack_dir, &zip).unwrap();
        let bytes = fs::read(&zip).unwrap();
        let entries = parse_zip(&bytes);
        let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
        assert!(names.contains(&"manifest.json".to_string()));
        assert!(names.contains(&"evidence-pack.pdf".to_string()));
        assert!(names
            .iter()
            .any(|name| name.starts_with("media/") && name.len() == "media/".len() + 64));
        for entry in &entries {
            assert_eq!(
                entry.data,
                fs::read(pack_dir.join(&entry.name)).unwrap(),
                "zip content mismatch for {}",
                entry.name
            );
        }
        let extracted = dir
            .path()
            .join("extracted")
            .join(pack_dir_name("2026-12-25"));
        extract_zip(&bytes, &extracted);
        let report = verify_pack(&extracted).unwrap();
        assert!(
            report.ok,
            "pack verification failed: {:?}",
            report.first_failure
        );
        assert_eq!(report.entries_checked, 1);
        assert_eq!(report.manifest_sha256, summary.manifest_sha256);
    }
}
