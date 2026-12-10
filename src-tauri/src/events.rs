// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! Turns `tenkai_core::Event`s into the `app.emit` names and payloads the React UI already listens to,
//! so the frontend needs no change until the GPUI app replaces the fan-out.

use tenkai_core::{Event, MAIN_WINDOW};
use tauri::{AppHandle, Emitter};

/// One task drains Core's channel and fans it out; order is the order Core emitted it in.
pub(crate) fn spawn(app: AppHandle, core: &tenkai_core::Core) {
    let Some(mut events) = core.take_events() else { return };
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            forward(&app, event);
        }
    });
}

fn forward(app: &AppHandle, event: Event) {
    match event {
        Event::Device => drop(app.emit("device", ())),
        Event::Peer(peer) => drop(app.emit("peer", peer)),
        Event::Paired => drop(app.emit("paired", ())),
        Event::KvmStarted { y, device } => {
            drop(app.emit("kvm", serde_json::json!({ "active": true, "y": y, "device": device })))
        }
        Event::KvmEnded { error } => drop(app.emit("kvm", serde_json::json!({ "active": false, "error": error }))),
        Event::Lock(locked) => drop(app.emit("lock", locked)),
        Event::PortalEdge { window, edge } => drop(app.emit_to(window, "portal", edge)),
        Event::Hover { window, y, proximity } => drop(app.emit_to(window, "hover", (y, proximity))),
        Event::Spatial { window, packet } => drop(app.emit_to(window, "spatial", packet)),
        Event::Notify { title, body } => {
            use tauri_plugin_notification::NotificationExt;
            let _ = app.notification().builder().title(title).body(body).show();
        }
        Event::Transfer(e) => drop(app.emit("transfer", e)),
        Event::Update { done, total } => drop(app.emit("update", serde_json::json!({ "done": done, "total": total }))),
        Event::Outbox => drop(app.emit_to("main", "outbox", ())),
        Event::ClipHistory => drop(app.emit_to("main", "clip-history", ())),
        Event::AudioStopped { mic, device, error } => {
            let name = if mic { "mic" } else { "sound" };
            drop(app.emit(name, serde_json::json!({ "device": device, "on": false, "error": error })))
        }
        Event::MirrorStopped { device, error } => drop(app.emit("mirror", serde_json::json!({ "device": device, "on": false, "error": error }))),
        Event::Drag { window, step } => crate::drag::start(app, &window, step),
        Event::HoldDrag { window, step } => crate::drag::hold(app, &window, step),
        Event::PairRequest { id, peer, code } => drop(app.emit_to(MAIN_WINDOW, "pair-request", serde_json::json!({ "id": id, "peer": peer, "code": code }))),
        Event::PairRequestClosed(id) => drop(app.emit_to(MAIN_WINDOW, "pair-request-closed", id)),
        Event::PairCode { fingerprint, code } => drop(app.emit_to(MAIN_WINDOW, "pair-code", serde_json::json!({ "fingerprint": fingerprint, "code": code }))),
    }
}
