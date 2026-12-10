// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Tauri commands for this computer, its peers and discovery; the logic lives in `tenkai_core`
//! (`api::device`). The two free helpers stay here until the modules that call them move (C2c/C2d).

use crate::{
    kvm,
    network::secure,
    platform::Rect,
    transfers::received_dir,
};
use std::{
    net::IpAddr,
    sync::Arc,
};
use tauri::{AppHandle, Manager, State};
use tenkai_core::{api::device::Device, Core};

pub(crate) use tenkai_core::alias;

/// A stream to paired device `fingerprint`'s `service` (it must share it). Err = user-readable message.
pub(crate) async fn open_service(app: &AppHandle, fingerprint: &str, service: kvm::Service) -> Result<secure::Stream, String> {
    let core = app.state::<Arc<Core>>().inner().clone();
    core.open_service(fingerprint, service).await
}

/// `e` from talking to device `fp`, as a message the user can act on (`kvm::explain`).
pub(crate) fn explain(app: &AppHandle, fp: &str, e: &std::io::Error) -> String {
    app.state::<Arc<Core>>().inner().explain(fp, e)
}

#[tauri::command]
pub fn get_device(app: AppHandle, core: State<'_, Arc<Core>>) -> Device {
    core.device(received_dir(&app))
}

/// Applies from the next crossing on.
#[tauri::command]
pub fn set_cursor_prefs(core: State<'_, Arc<Core>>, prefs: tenkai_core::settings::CursorPrefs) {
    core.set_cursor_prefs(prefs)
}

#[tauri::command]
pub fn peers(core: State<'_, Arc<Core>>) -> Vec<tenkai_core::network::discovery::Peer> {
    core.peers()
}

#[tauri::command]
pub async fn add_host(core: State<'_, Arc<Core>>, ip: String) -> Result<(), String> {
    core.inner().clone().add_host(ip).await
}

#[tauri::command]
pub fn remove_host(core: State<'_, Arc<Core>>, ip: IpAddr) {
    core.remove_host(ip)
}

#[tauri::command]
pub async fn wake(core: State<'_, Arc<Core>>, fingerprint: String) -> Result<(), String> {
    core.inner().clone().wake(fingerprint).await
}

/// This computer's screens, in the canonical space.
pub(crate) fn screens(app: &AppHandle) -> Vec<Rect> {
    let monitors = app.available_monitors().unwrap_or_default();
    monitors.iter().map(|m| Rect { x: m.position().x as f64, y: m.position().y as f64, w: m.size().width as f64, h: m.size().height as f64 }).collect()
}
