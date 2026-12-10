// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Tauri commands whose logic moved into `tenkai_core`: thin wrappers keep every command name and payload
//! the React frontend already uses.

use std::{path::PathBuf, sync::Arc};
use tauri::{
    ipc::{Channel, InvokeResponseBody},
    State,
};
use tenkai_core::{api::transfers, audio, clip, notify, settings::Sharing, share, shell, Core};

#[tauri::command]
pub fn set_sharing(core: State<'_, Arc<Core>>, sharing: Sharing) {
    core.set_sharing(sharing);
}

#[tauri::command]
pub fn set_received(core: State<'_, Arc<Core>>, folder: Option<PathBuf>) {
    core.set_received(folder);
}

#[tauri::command]
pub async fn send_paths(core: State<'_, Arc<Core>>, fingerprint: String, paths: Vec<PathBuf>) -> Result<(), String> {
    core.inner().clone().send_paths(fingerprint, paths).await
}

#[tauri::command]
pub fn take_outbox(core: State<'_, Arc<Core>>) -> Vec<PathBuf> {
    core.take_outbox()
}

#[tauri::command]
pub fn cancel_transfer(id: u64) {
    transfers::cancel(id);
}

#[tauri::command]
pub fn reveal(path: PathBuf) -> Result<(), String> {
    transfers::reveal(&path)
}

#[tauri::command]
pub fn clip_history() -> Vec<clip::Entry> {
    clip::history()
}

#[tauri::command]
pub fn clip_restore(core: State<'_, Arc<Core>>, id: u64) -> Result<(), String> {
    clip::restore(&core, id)
}

/// The React terminal passes a Tauri Channel: Core hands out one receiver per session and this task
/// forwards its raw bytes to that same channel (an empty chunk means the shell ended).
#[tauri::command]
pub async fn term_open(core: State<'_, Arc<Core>>, fingerprint: String, cols: u16, rows: u16, on_data: Channel<InvokeResponseBody>) -> Result<u64, String> {
    let (id, mut output) = shell::open(&core.inner().clone(), fingerprint, cols, rows).await?;
    tauri::async_runtime::spawn(async move {
        while let Some(data) = output.recv().await {
            let ended = data.is_empty();
            if on_data.send(InvokeResponseBody::Raw(data)).is_err() || ended {
                break;
            }
        }
    });
    Ok(id)
}

#[tauri::command]
pub fn term_write(id: u64, data: String) {
    shell::write(id, data);
}

#[tauri::command]
pub fn term_resize(id: u64, cols: u16, rows: u16) {
    shell::resize(id, cols, rows);
}

#[tauri::command]
pub fn term_close(id: u64) {
    shell::close(id);
}

#[tauri::command]
pub async fn open_share(core: State<'_, Arc<Core>>, fingerprint: String) -> Result<String, String> {
    share::open(&core.inner().clone(), fingerprint).await
}

#[tauri::command]
pub async fn set_listening(core: State<'_, Arc<Core>>, fingerprint: String, on: bool) -> Result<(), String> {
    audio::set_listening(&core.inner().clone(), fingerprint, on).await
}

#[tauri::command]
pub async fn set_mic(core: State<'_, Arc<Core>>, fingerprint: String, on: bool) -> Result<(), String> {
    audio::set_mic(&core.inner().clone(), fingerprint, on).await
}

#[tauri::command]
pub async fn set_mirroring(core: State<'_, Arc<Core>>, fingerprint: String, on: bool) -> Result<(), String> {
    notify::set_mirroring(&core.inner().clone(), fingerprint, on).await
}
