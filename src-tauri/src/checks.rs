// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Tauri command names for connection checks, diagnostics, troubleshoot, firewall, lock screen and
//! `open_url`. The logic lives in `tenkai_core::api::checks` (piece C2d); these are thin wrappers so the
//! React UI's `invoke` names and payloads stay exactly as they were.

use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tenkai_core::{
    api::checks::{Check, Step},
    Core,
};

/// The support report a paired device asks for over the Diagnostics service (`remote::on_service`).
pub(crate) fn report(app: &AppHandle) -> String {
    app.state::<Arc<Core>>().inner().report()
}

#[tauri::command]
pub async fn check_device(core: State<'_, Arc<Core>>, fingerprint: String) -> Result<Check, String> {
    core.inner().check_device(fingerprint).await
}

#[tauri::command]
pub async fn diagnostics(core: State<'_, Arc<Core>>) -> Result<String, String> {
    Ok(core.inner().diagnostics().await)
}

#[cfg(desktop)]
#[tauri::command]
pub async fn troubleshoot(core: State<'_, Arc<Core>>, fingerprint: String) -> Result<Vec<Step>, String> {
    Ok(core.inner().troubleshoot(fingerprint).await)
}

#[tauri::command]
pub async fn allow_firewall(core: State<'_, Arc<Core>>) -> Result<(), String> {
    core.inner().allow_firewall().await
}

#[tauri::command]
pub async fn firewall_status(core: State<'_, Arc<Core>>) -> Result<String, String> {
    core.inner().firewall_status().await
}

#[tauri::command]
pub async fn lock_screen(core: State<'_, Arc<Core>>, on: Option<bool>) -> Result<bool, String> {
    core.inner().lock_screen(on).await
}

/// Let Tenkai send input: macOS Accessibility (prompt + its pane).
#[tauri::command]
pub async fn allow_input() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return tauri::async_runtime::spawn_blocking(crate::platform::allow_input).await.map_err(|e| e.to_string())?;
    #[allow(unreachable_code)]
    Err("Only needed on macOS".into())
}

/// Open a web page in the default browser.
#[tauri::command]
pub fn open_url(core: State<'_, Arc<Core>>, url: String) -> Result<(), String> {
    core.inner().open_url(url)
}
