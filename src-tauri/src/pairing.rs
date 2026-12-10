// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Tauri commands for pairing; the logic lives in `tenkai_core` (`api::pairing`).

use std::sync::Arc;
use tauri::State;
use tenkai_core::{kvm, Core};

/// Ask a nearby device's user to pair; the code both screens show arrives as `pair-code`.
#[tauri::command]
pub async fn pair(core: State<'_, Arc<Core>>, fingerprint: String) -> Result<kvm::PairAnswer, String> {
    core.inner().clone().pair(fingerprint).await
}

/// The main window's answer to a `pair-request`.
#[tauri::command]
pub fn answer_pair(core: State<'_, Arc<Core>>, id: u64, accept: bool) {
    core.answer_pair(id, accept)
}

#[tauri::command]
pub fn unpair(core: State<'_, Arc<Core>>, fingerprint: String) {
    core.unpair(fingerprint)
}
