// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! Tauri commands for driving another device; the logic lives in `tenkai_core` (`Core`).

use std::sync::Arc;
use tauri::State;
use tenkai_core::Core;

/// Hand mouse & keyboard to a paired device now (the tray's "Control …").
#[tauri::command]
pub async fn control(core: State<'_, Arc<Core>>, fingerprint: String) -> Result<(), String> {
    core.inner().clone().control(fingerprint).await
}

/// End whatever session runs.
#[tauri::command]
pub fn disconnect(core: State<'_, Arc<Core>>) {
    core.disconnect()
}
