//! Tauri shell for tenant-evidence (desktop M2; Android shell in M4).

pub mod archive;
pub mod error;
pub mod media;
pub mod mobile;
pub mod session;
pub mod views;

use crate::mobile::{AndroidMobile, AppPaths, PlatformInfo};
use crate::session::{now_ms, Session};
use crate::views::{
    EntryView, ExportSummaryView, MediaData, MediaDraft, NewEntryInput, ShareExportView,
    VaultCopyView, VaultSnapshot,
};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{Manager, State};

fn lock_session<'a>(
    state: &'a State<'_, Mutex<Session>>,
) -> Result<MutexGuard<'a, Session>, String> {
    state
        .lock()
        .map_err(|_| "session lock poisoned".to_string())
}

#[tauri::command(async)]
fn create_vault(state: State<'_, Mutex<Session>>, path: String) -> Result<VaultSnapshot, String> {
    mobile::ensure_desktop().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .create_vault(&path, now_ms())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn open_vault(state: State<'_, Mutex<Session>>, path: String) -> Result<VaultSnapshot, String> {
    mobile::ensure_desktop().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session.open_vault(&path).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn close_vault(state: State<'_, Mutex<Session>>) -> Result<(), String> {
    let mut session = lock_session(&state)?;
    session.close_vault();
    Ok(())
}

#[tauri::command(async)]
fn verify_vault(state: State<'_, Mutex<Session>>) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session.verify_vault().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn add_room(state: State<'_, Mutex<Session>>, name: String) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session.add_room(&name).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn rename_room(
    state: State<'_, Mutex<Session>>,
    room_id: String,
    new_name: String,
) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session
        .rename_room(&room_id, &new_name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn delete_room(state: State<'_, Mutex<Session>>, room_id: String) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session.delete_room(&room_id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn append_entry(
    state: State<'_, Mutex<Session>>,
    paths: State<'_, AppPaths>,
    input: NewEntryInput,
) -> Result<VaultSnapshot, String> {
    mobile::validate_media_paths(&paths, &input.media_paths).map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .append_entry(input, now_ms())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_media(state: State<'_, Mutex<Session>>, sha256: String) -> Result<MediaData, String> {
    let session = lock_session(&state)?;
    session.get_media(&sha256).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn inspect_media(
    app_paths: State<'_, AppPaths>,
    paths: Vec<String>,
) -> Result<Vec<MediaDraft>, String> {
    mobile::validate_media_paths(&app_paths, &paths).map_err(|e| e.to_string())?;
    Session::new()
        .inspect_media(&paths)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn search_entries(
    state: State<'_, Mutex<Session>>,
    query: String,
) -> Result<Vec<EntryView>, String> {
    let session = lock_session(&state)?;
    session.search_entries(&query).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn create_reminder(
    state: State<'_, Mutex<Session>>,
    title: String,
    due_at: i64,
    entry_id: Option<String>,
) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session
        .create_reminder(&title, due_at, entry_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn update_reminder(
    state: State<'_, Mutex<Session>>,
    id: String,
    title: String,
    due_at: i64,
    entry_id: Option<String>,
) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session
        .update_reminder(&id, &title, due_at, entry_id.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn complete_reminder(
    state: State<'_, Mutex<Session>>,
    id: String,
    completed_at: i64,
) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session
        .complete_reminder(&id, completed_at)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn delete_reminder(state: State<'_, Mutex<Session>>, id: String) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session.delete_reminder(&id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn export_evidence_pack(
    state: State<'_, Mutex<Session>>,
    export_date: String,
    parent_dir: String,
) -> Result<ExportSummaryView, String> {
    mobile::ensure_desktop().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .export_evidence_pack(&export_date, &parent_dir)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn platform_info(paths: State<'_, AppPaths>) -> PlatformInfo {
    mobile::platform_info_for(cfg!(target_os = "android"), Some(&paths.data_dir))
}

#[tauri::command(async)]
fn create_live_vault(
    state: State<'_, Mutex<Session>>,
    paths: State<'_, AppPaths>,
) -> Result<VaultSnapshot, String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .create_live_vault(&paths.data_dir, now_ms())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn open_live_vault(
    state: State<'_, Mutex<Session>>,
    paths: State<'_, AppPaths>,
) -> Result<VaultSnapshot, String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .open_live_vault(&paths.data_dir)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn import_live_vault(
    state: State<'_, Mutex<Session>>,
    paths: State<'_, AppPaths>,
    mobile: State<'_, AndroidMobile>,
) -> Result<Option<VaultSnapshot>, String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    let candidate = match mobile::pick_vault_file(&paths, &mobile).map_err(|e| e.to_string())? {
        Some(path) => path,
        None => return Ok(None),
    };
    let candidate_path = PathBuf::from(&candidate);
    let result = match lock_session(&state) {
        Ok(mut session) => session.import_live_vault(&paths.data_dir, &candidate_path),
        Err(message) => {
            mobile::cleanup_incoming_file(&paths, &candidate_path);
            return Err(message);
        }
    };
    mobile::cleanup_incoming_file(&paths, &candidate_path);
    result.map(Some).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn pick_media_source(
    paths: State<'_, AppPaths>,
    mobile: State<'_, AndroidMobile>,
    source: String,
) -> Result<Vec<String>, String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    mobile::pick_media(&paths, &mobile, &source).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn discard_incoming_file(paths: State<'_, AppPaths>, path: String) -> Result<(), String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    mobile::discard_incoming(&paths, &path).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn export_vault_copy(
    state: State<'_, Mutex<Session>>,
    paths: State<'_, AppPaths>,
) -> Result<VaultCopyView, String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .export_live_vault_copy(&paths.data_dir, &paths.share_dir())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn export_evidence_pack_share(
    state: State<'_, Mutex<Session>>,
    paths: State<'_, AppPaths>,
    export_date: String,
) -> Result<ShareExportView, String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    let mut session = lock_session(&state)?;
    session
        .export_evidence_pack_share(
            &export_date,
            &paths.export_work_root(),
            &paths.share_dir(),
            now_ms(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn share_file(
    paths: State<'_, AppPaths>,
    mobile: State<'_, AndroidMobile>,
    path: String,
    mime: String,
    title: Option<String>,
) -> Result<(), String> {
    mobile::ensure_android().map_err(|e| e.to_string())?;
    mobile::share_file(&paths, &mobile, &path, &mime, title.as_deref()).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(mobile::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let cache_dir = app.path().app_cache_dir()?;
            let paths = AppPaths::from_roots(data_dir, cache_dir);
            mobile::sweep_stale_cache(&paths);
            app.manage(paths);
            Ok(())
        })
        .manage(Mutex::new(Session::new()))
        .invoke_handler(tauri::generate_handler![
            create_vault,
            open_vault,
            close_vault,
            verify_vault,
            add_room,
            rename_room,
            delete_room,
            append_entry,
            get_media,
            inspect_media,
            search_entries,
            create_reminder,
            update_reminder,
            complete_reminder,
            delete_reminder,
            export_evidence_pack,
            platform_info,
            create_live_vault,
            open_live_vault,
            import_live_vault,
            pick_media_source,
            discard_incoming_file,
            export_vault_copy,
            export_evidence_pack_share,
            share_file
        ])
        .run(tauri::generate_context!())
        .expect("error while running tenant-evidence");
}
