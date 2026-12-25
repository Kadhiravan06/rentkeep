use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_tenant-evidence");
const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

fn make_pack() -> (
    tempfile::TempDir,
    tempfile::TempDir,
    PathBuf,
    tenant_evidence_evidence::PackSummary,
) {
    let vault_dir = tempfile::tempdir().unwrap();
    let vault_path = vault_dir.path().join("vault.sqlite3");
    let mut vault = tenant_evidence_core::Vault::create(&vault_path, 1_000).unwrap();
    vault
        .append_entry(tenant_evidence_core::NewEntry {
            kind: tenant_evidence_core::EntryKind::Condition,
            room_id: None,
            title: "Leaking tap".to_string(),
            body: "Kitchen tap drips".to_string(),
            occurred_at: None,
            recorded_at: 1_798_038_043_000,
            supersedes_id: None,
            media: vec![tenant_evidence_core::AddMedia {
                bytes: JPEG_BYTES.to_vec(),
                filename: Some("tap.jpg".to_string()),
                exif_captured_at: None,
            }],
        })
        .unwrap();
    let export_dir = tempfile::tempdir().unwrap();
    let summary =
        tenant_evidence_evidence::write_pack(&vault, "2026-12-25", export_dir.path()).unwrap();
    let pack = summary.path.clone();
    (vault_dir, export_dir, pack, summary)
}

fn media_sha(pack: &Path) -> String {
    let mut entries: Vec<_> = fs::read_dir(pack.join("media"))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(entries.len(), 1);
    entries.remove(0).file_name().to_string_lossy().into_owned()
}

#[test]
fn verify_pack_cli_ok() {
    let (_vault_dir, _export_dir, pack, summary) = make_pack();
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&pack)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let expected = format!(
        "OK: 1 entries, 1 media checked, chain head {}, manifest {}",
        summary.chain_head, summary.manifest_sha256
    );
    assert!(stdout.contains(&expected), "stdout: {stdout}");
    assert!(out.stderr.is_empty());
}

#[test]
fn verify_pack_cli_reports_tamper() {
    // Media byte flipped: same length, hash mismatch.
    let (_vault_dir, _export_dir, pack, _summary) = make_pack();
    let sha = media_sha(&pack);
    let media_path = pack.join("media").join(&sha);
    let mut bytes = fs::read(&media_path).unwrap();
    bytes[0] ^= 0xFF;
    fs::write(&media_path, bytes).unwrap();
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&pack)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(&format!("FAIL at media/{sha}:")) && stdout.contains("hash mismatch"),
        "stdout: {stdout}"
    );
    assert!(out.stderr.is_empty());

    // Manifest payload edited without updating the hash.
    let (_vault_dir, _export_dir, pack, _summary) = make_pack();
    let manifest_path = pack.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path).unwrap();
    let edited = raw.replace("\"Leaking tap\"", "\"Edited tap\"");
    assert_ne!(raw, edited);
    fs::write(&manifest_path, edited).unwrap();
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&pack)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("FAIL at entry 1:"), "stdout: {stdout}");
    assert!(out.stderr.is_empty());

    // Missing manifest.
    let (_vault_dir, _export_dir, pack, _summary) = make_pack();
    fs::remove_file(pack.join("manifest.json")).unwrap();
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&pack)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("FAIL at manifest.json:")
            && stdout.contains("manifest.json is missing or unreadable"),
        "stdout: {stdout}"
    );
    assert!(out.stderr.is_empty());

    // Missing PDF.
    let (_vault_dir, _export_dir, pack, _summary) = make_pack();
    fs::remove_file(pack.join("evidence-pack.pdf")).unwrap();
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&pack)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("FAIL at evidence-pack.pdf:"),
        "stdout: {stdout}"
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn verify_pack_cli_missing_directory_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("does-not-exist");
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&missing)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("error:"), "stderr: {stderr}");
    assert!(out.stdout.is_empty());

    let file = dir.path().join("not-a-directory.txt");
    fs::write(&file, b"x").unwrap();
    let out = Command::new(BIN)
        .arg("verify-pack")
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("error:"), "stderr: {stderr}");
    assert!(out.stdout.is_empty());
}
