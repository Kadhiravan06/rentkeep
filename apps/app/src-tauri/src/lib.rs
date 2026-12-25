//! Tauri shell for tenant-evidence (desktop M2; Android shell in M4).

pub mod archive;
pub mod error;
pub mod media;
pub mod session;
pub mod views;

use crate::session::{now_ms, Session};
use crate::views::{
    EntryView, ExportSummaryView, MediaData, MediaDraft, NewEntryInput, VaultSnapshot,
};
use std::sync::{Mutex, MutexGuard};
use tauri::State;

fn lock_session<'a>(
    state: &'a State<'_, Mutex<Session>>,
) -> Result<MutexGuard<'a, Session>, String> {
    state
        .lock()
        .map_err(|_| "session lock poisoned".to_string())
}

#[tauri::command(async)]
fn create_vault(state: State<'_, Mutex<Session>>, path: String) -> Result<VaultSnapshot, String> {
    let mut session = lock_session(&state)?;
    session
        .create_vault(&path, now_ms())
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn open_vault(state: State<'_, Mutex<Session>>, path: String) -> Result<VaultSnapshot, String> {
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
    input: NewEntryInput,
) -> Result<VaultSnapshot, String> {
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
fn inspect_media(paths: Vec<String>) -> Result<Vec<MediaDraft>, String> {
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
    let mut session = lock_session(&state)?;
    session
        .export_evidence_pack(&export_date, &parent_dir)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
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
            export_evidence_pack
        ])
        .run(tauri::generate_context!())
        .expect("error while running tenant-evidence");
}
