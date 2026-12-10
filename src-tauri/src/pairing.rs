// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Pairing prompts, answers, and forgetting a device.

use crate::{
    device::explain,
    kvm,
    network::{discovery::Peer, secure::Tls},
    portal_label,
    settings::PairedDevice,
    tray::refresh_tray,
    AppState, MAIN_WINDOW,
};
use std::net::SocketAddr;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

/// Ask a nearby device's user to pair. Emits `pair-code` `{fingerprint, code}` once the code both
/// screens show is known; resolves with their answer (`accepted`, `declined`, `noAnswer`, `unknown`).
#[tauri::command]
pub async fn pair(app: AppHandle, state: State<'_, AppState>, tls: State<'_, Arc<Tls>>, fingerprint: String) -> Result<kvm::PairAnswer, String> {
    let peer = state.lock().unwrap().live_peers().find(|p| p.info.fingerprint == fingerprint).cloned().ok_or("device is no longer on the network")?;
    // the connection only goes through if the device there holds the certificate discovery announced
    let show = |code: String| {
        let _ = app.emit_to(MAIN_WINDOW, "pair-code", serde_json::json!({ "fingerprint": fingerprint, "code": code }));
    };
    let answer = kvm::request_pair(&tls, SocketAddr::new(peer.addr, peer.info.kvm_port), &fingerprint, show).await.map_err(|e| explain(&app, &fingerprint, &e))?;
    if answer == kvm::PairAnswer::Accepted {
        state.lock().unwrap().settings.pair(PairedDevice { fingerprint, alias: peer.info.alias });
        let _ = app.emit("paired", ());
        refresh_tray(&app);
    }
    Ok(answer)
}

#[tauri::command]
pub fn answer_pair(state: State<AppState>, id: u64, accept: bool) {
    if let Some(tx) = state.lock().unwrap().pending.remove(&id) {
        let _ = tx.send(accept);
    }
}

#[tauri::command]
pub fn unpair(app: AppHandle, state: State<AppState>, tls: State<Arc<Tls>>, fingerprint: String) {
    // tell it first (its address goes with the pairing), so it drops this one and its glow too
    if let Some(to) = state.lock().unwrap().addr(&fingerprint, |i| i.kvm_port) {
        let (tls, fp) = (tls.inner().clone(), fingerprint.clone());
        tauri::async_runtime::spawn(async move { kvm::unpair(&tls, to, &fp).await });
    }
    forget(&app, &fingerprint);
}

/// Drop a paired device here: pairing, portal and its overlay.
pub(crate) fn forget(app: &AppHandle, fingerprint: &str) {
    app.state::<AppState>().lock().unwrap().settings.unpair(fingerprint);
    if let Some(w) = app.get_webview_window(&portal_label(fingerprint)) {
        let _ = w.close();
    }
    let _ = app.emit("paired", ());
    refresh_tray(app);
}

/// Show a pairing prompt (with the `code` both screens show) in `window` and wait for the user
/// (or time out → no answer).
pub(crate) async fn ask_user(app: &AppHandle, state: &AppState, window: &str, from: &Peer, code: String) -> kvm::PairAnswer {
    let (tx, rx) = oneshot::channel();
    let id = {
        let mut s = state.lock().unwrap();
        s.next_request += 1;
        let id = s.next_request;
        s.pending.insert(id, tx);
        id
    };
    let _ = app.emit_to(window, "pair-request", serde_json::json!({ "id": id, "peer": from, "code": code }));
    let answer = match tokio::time::timeout(kvm::PAIR_TIMEOUT, rx).await {
        Ok(Ok(true)) => kvm::PairAnswer::Accepted,
        Ok(Ok(false)) => kvm::PairAnswer::Declined,
        _ => kvm::PairAnswer::NoAnswer,
    };
    state.lock().unwrap().pending.remove(&id);
    let _ = app.emit_to(window, "pair-request-closed", id);
    answer
}

