use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_tenant-evidence");

fn make_vault_with_one_entry(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("vault.sqlite3");
    let mut vault = tenant_evidence_core::Vault::create(&path, 1000).unwrap();
    vault
        .append_entry(tenant_evidence_core::NewEntry {
            kind: tenant_evidence_core::EntryKind::Note,
            room_id: None,
            title: "Leaking tap".to_string(),
            body: "Kitchen tap drips".to_string(),
            occurred_at: None,
            recorded_at: 1798038043000,
            supersedes_id: None,
            media: vec![],
        })
        .unwrap();
    path
}

#[test]
fn verify_vault_ok() {
    let dir = tempfile::tempdir().unwrap();
    let path = make_vault_with_one_entry(dir.path());
    let out = Command::new(BIN)
        .arg("verify-vault")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("OK: 1 entries, 0 media checked, chain head"),
        "stdout: {stdout}"
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn verify_vault_reports_tamper() {
    let dir = tempfile::tempdir().unwrap();
    let path = make_vault_with_one_entry(dir.path());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute("UPDATE entries SET title='x' WHERE seq=1", [])
        .unwrap();
    drop(conn);
    let out = Command::new(BIN)
        .arg("verify-vault")
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("FAIL at entry 1:") && stdout.contains("title"),
        "stdout: {stdout}"
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn verify_vault_missing_path_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("does-not-exist.sqlite3");
    let out = Command::new(BIN)
        .arg("verify-vault")
        .arg(&missing)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("error:"), "stderr: {stderr}");
    assert!(
        !missing.exists(),
        "missing path must not be created as a side effect"
    );
}
