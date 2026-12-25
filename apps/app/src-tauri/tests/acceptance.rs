//! Backend acceptance flow for the M2 desktop app (public Session API only).

use base64::Engine as _;
use tenant_evidence_app_lib::error::AppError;
use tenant_evidence_app_lib::session::Session;
use tenant_evidence_app_lib::views::NewEntryInput;

const JPEG_BYTES: [u8; 7] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

fn decode_data_url(url: &str) -> (String, Vec<u8>) {
    let rest = url.strip_prefix("data:").unwrap();
    let (meta, payload) = rest.split_once(',').unwrap();
    let mime = meta.strip_suffix(";base64").unwrap().to_string();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .unwrap();
    (mime, bytes)
}

fn input(
    kind: &str,
    room_id: Option<String>,
    title: &str,
    body: &str,
    supersedes_id: Option<String>,
    media_paths: Vec<String>,
) -> NewEntryInput {
    NewEntryInput {
        kind: kind.to_string(),
        room_id,
        title: title.to_string(),
        body: body.to_string(),
        occurred_at: None,
        supersedes_id,
        media_paths,
    }
}

#[test]
fn desktop_backend_acceptance_flow() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.sqlite3");
    let path_str = path.to_string_lossy().into_owned();
    let photo_path = dir.path().join("photo.jpg");
    std::fs::write(&photo_path, JPEG_BYTES).unwrap();
    let photo_str = photo_path.to_string_lossy().into_owned();

    let mut session = Session::new();
    let snapshot = session.create_vault(&path_str, 1_000).unwrap();
    assert!(!snapshot.info.read_only);
    assert!(snapshot.info.verification.ok);

    session.add_room("Kitchen").unwrap();
    let snapshot = session.add_room("Bathroom").unwrap();
    assert_eq!(snapshot.rooms.len(), 2);
    let kitchen_id = snapshot.rooms[0].id.clone();

    let snapshot = session
        .append_entry(
            input(
                "condition",
                Some(kitchen_id.clone()),
                "Move-in condition",
                "wall scuffed",
                None,
                vec![photo_str],
            ),
            2_000,
        )
        .unwrap();
    assert_eq!(snapshot.entries.len(), 1);
    let first_entry_id = snapshot.entries[0].id.clone();
    let photo_sha = snapshot.entries[0].media[0].sha256.clone();

    let snapshot = session
        .append_entry(
            input(
                "repair_request",
                Some(kitchen_id.clone()),
                "Fix wall",
                "repair requested",
                Some(first_entry_id.clone()),
                Vec::new(),
            ),
            3_000,
        )
        .unwrap();
    assert_eq!(snapshot.entries.len(), 2);
    assert_eq!(
        snapshot.entries[1].supersedes_id.as_deref(),
        Some(first_entry_id.as_str())
    );

    drop(session);
    let mut session = Session::new();
    let snapshot = session.open_vault(&path_str).unwrap();
    assert_eq!(snapshot.info.entry_count, 2);
    assert_eq!(snapshot.rooms.len(), 2);
    assert_eq!(snapshot.entries.len(), 2);
    assert_eq!(snapshot.entries[0].media.len(), 1);
    assert!(snapshot.info.verification.ok);
    assert!(!snapshot.info.read_only);

    let media = session.get_media(&photo_sha).unwrap();
    assert_eq!(media.sha256, photo_sha);
    assert_eq!(media.mime, "image/jpeg");
    assert_eq!(media.byte_len, 7);
    let (mime, decoded) = decode_data_url(&media.data_url);
    assert_eq!(mime, "image/jpeg");
    assert_eq!(decoded, JPEG_BYTES);

    let snapshot = session
        .create_reminder("Call landlord about wall", 999_999, Some(&first_entry_id))
        .unwrap();
    assert_eq!(snapshot.reminders.len(), 1);
    assert_eq!(
        snapshot.reminders[0].entry_id.as_deref(),
        Some(first_entry_id.as_str())
    );
    let reminder_id = snapshot.reminders[0].id.clone();

    let found = session.search_entries("Kitchen").unwrap();
    assert_eq!(found.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2]);

    let head_before_tamper = snapshot.info.chain_head.clone();

    let export_parent_a = tempfile::tempdir().unwrap();
    let export_parent_b = tempfile::tempdir().unwrap();
    let pack_a = session
        .export_evidence_pack("2026-12-25", &export_parent_a.path().to_string_lossy())
        .unwrap();
    let pack_b = session
        .export_evidence_pack("2026-12-25", &export_parent_b.path().to_string_lossy())
        .unwrap();
    assert!(pack_a.path.ends_with("evidence-pack-2026-12-25"));
    assert_eq!(pack_a.export_date, "2026-12-25");
    assert_eq!(pack_a.entry_count, 2);
    assert_eq!(pack_a.media_count, 1);
    assert_eq!(pack_a.chain_head, head_before_tamper);
    assert_eq!(pack_a.manifest_sha256.len(), 64);
    for pack in [&pack_a, &pack_b] {
        let pack_path = std::path::Path::new(&pack.path);
        assert!(pack_path.join("manifest.json").is_file());
        assert!(pack_path.join("evidence-pack.pdf").is_file());
        assert_eq!(
            std::fs::read(pack_path.join("media").join(&photo_sha)).unwrap(),
            JPEG_BYTES
        );
        assert!(tenant_evidence_evidence::verify_pack(pack_path).unwrap().ok);
    }
    let pack_a_path = std::path::Path::new(&pack_a.path);
    let pack_b_path = std::path::Path::new(&pack_b.path);
    assert_eq!(
        std::fs::read(pack_a_path.join("manifest.json")).unwrap(),
        std::fs::read(pack_b_path.join("manifest.json")).unwrap()
    );
    assert_eq!(
        std::fs::read(pack_a_path.join("evidence-pack.pdf")).unwrap(),
        std::fs::read(pack_b_path.join("evidence-pack.pdf")).unwrap()
    );
    assert_eq!(pack_a.manifest_sha256, pack_b.manifest_sha256);

    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute("UPDATE entries SET body='changed' WHERE seq=1", [])
            .unwrap();
    }

    let snapshot = session.verify_vault().unwrap();
    assert!(snapshot.info.read_only);
    assert!(!snapshot.info.verification.ok);
    assert_eq!(snapshot.info.verification.failure_seq, Some(1));
    assert!(snapshot
        .info
        .verification
        .failure_reason
        .as_deref()
        .unwrap()
        .contains("body"));
    assert_eq!(snapshot.info.chain_head, head_before_tamper);
    assert!(snapshot.entries_error.is_none());
    assert_eq!(snapshot.entries.len(), 2);
    assert_eq!(snapshot.entries[0].body, "wall scuffed");

    assert!(matches!(
        session.append_entry(
            input("note", None, "Blocked", "no", None, Vec::new()),
            4_000
        ),
        Err(AppError::ReadOnly { seq: 1, .. })
    ));
    assert!(matches!(
        session.create_reminder("Blocked", 10, None),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.update_reminder(&reminder_id, "Blocked", 10, None),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.complete_reminder(&reminder_id, 10),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.delete_reminder(&reminder_id),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.add_room("Hall"),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.rename_room(&kitchen_id, "Kitchenette"),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.delete_room(&kitchen_id),
        Err(AppError::ReadOnly { .. })
    ));
    assert!(matches!(
        session.ensure_export_allowed(),
        Err(AppError::ReadOnly { seq: 1, .. })
    ));
    let blocked_parent = tempfile::tempdir().unwrap();
    assert!(matches!(
        session.export_evidence_pack("2026-12-25", &blocked_parent.path().to_string_lossy()),
        Err(AppError::ReadOnly { seq: 1, .. })
    ));
    assert!(!blocked_parent
        .path()
        .join("evidence-pack-2026-12-25")
        .exists());

    let snapshot = session.snapshot().unwrap();
    assert_eq!(snapshot.info.entry_count, 2);
    assert_eq!(snapshot.rooms.len(), 2);
    assert_eq!(snapshot.reminders.len(), 1);
    assert_eq!(snapshot.info.chain_head, head_before_tamper);

    let found = session.search_entries("Kitchen").unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].body, "wall scuffed");
    let media = session.get_media(&photo_sha).unwrap();
    assert_eq!(decode_data_url(&media.data_url).1, JPEG_BYTES);

    let snapshot = session.verify_vault().unwrap();
    assert!(snapshot.info.read_only);
    assert_eq!(snapshot.info.verification.failure_seq, Some(1));
    assert_eq!(snapshot.info.chain_head, head_before_tamper);
    let stored: (String, String) = {
        let conn = rusqlite::Connection::open(&path).unwrap();
        let body: String = conn
            .query_row("SELECT body FROM entries WHERE seq=1", [], |row| row.get(0))
            .unwrap();
        let head: String = conn
            .query_row("SELECT value FROM meta WHERE key='chain_head'", [], |row| {
                row.get(0)
            })
            .unwrap();
        (body, head)
    };
    assert_eq!(stored.0, "changed");
    assert_eq!(stored.1, head_before_tamper);
}
