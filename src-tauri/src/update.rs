// Modified for Tenkai (2026): in-app updater disabled. Original: LOKA by Aufa Nirsad.
//! Tenkai's in-app updater is off. The upstream `latest.json` endpoint and signing key would install the
//! original app over this fork, so the commands below never offer or install anything. Releases, when the
//! fork has them, are installed by hand.

use serde::Serialize;

#[derive(Serialize)]
pub struct Available {
    version: String,
    notes: Option<String>,
}

/// Always `None`: there is no Tenkai update feed yet.
#[tauri::command]
pub async fn check_update() -> Result<Option<Available>, String> {
    Ok(None)
}

/// Nothing to install: Tenkai does not update itself.
#[tauri::command]
pub async fn install_update() -> Result<(), String> {
    Err("Tenkai does not update itself yet".into())
}
