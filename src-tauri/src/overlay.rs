// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Overlay windows: building them and their click-through.

use crate::{
    network::{
        telemetry::{self, PacketType, PayloadKind, SpatialPacket},
        transfer,
    },
    platform::{Edge, SpatialPlatformEngine},
    AppState,
};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tenkai_core::{api::transfers::send_files, journal, Core};

/// The overlay window `label`, created if needed. `to`: the paired device a drop on it goes to
/// (`None`: the band, whose drops go back to whoever drives us).
#[cfg(desktop)]
pub(crate) fn open_overlay(app: &AppHandle, label: &str, to: Option<String>, edge: Edge) -> tauri::Result<tauri::WebviewWindow> {
    use tauri::{DragDropEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
    if let Some(w) = app.get_webview_window(label) {
        return Ok(w);
    }
    let edge = serde_json::to_value(edge).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("index.html?edge={edge}").into()))
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        // WebView2 makes its input child window only once shown, so a hidden build leaves wry's file drop target off
        // it (drags got ⊘); built shown off-screen, then hidden until place_overlay shows it (the child stays)
        .visible(cfg!(target_os = "windows"))
        .position(-32000.0, -32000.0)
        .build()?;
    w.hide()?; // the band is only placed when a session starts
    let engine = app.state::<Arc<dyn SpatialPlatformEngine>>().inner().clone();
    let window = w.clone();
    // AppKit window setup belongs on the main thread
    app.run_on_main_thread(move || {
        if let Err(e) = engine.prepare_overlay(&Overlay(window)) {
            journal!("overlay: {e}");
        }
    })?;

    let (h, own, label) = (app.clone(), app.path().app_cache_dir()?.join("clipboard"), label.to_string());
    w.on_window_event(move |e| {
        let WindowEvent::DragDrop(e) = e else { return };
        let s = h.state::<AppState>();
        let paths = match e {
            DragDropEvent::Enter { paths, .. } => {
                s.lock().unwrap().hover = Some(paths.clone());
                return;
            }
            DragDropEvent::Leave => {
                s.lock().unwrap().hover = None;
                return;
            }
            DragDropEvent::Drop { paths, .. } => paths.clone(),
            _ => return,
        };
        let (target, tele, y) = {
            let mut st = s.lock().unwrap();
            st.hover = None;
            // our own hand-off, or a drag that just came over from the other device let go at the edge
            if std::mem::take(&mut st.handoff) || paths.iter().any(|p| p.starts_with(&own)) {
                return;
            }
            let Some(fp) = to.clone().or_else(|| st.session.as_ref().map(|(fp, _)| fp.clone())) else { return };
            let tele = to.as_ref().and_then(|_| st.addr(&fp, |i| i.telemetry_port)); // the driver has no glow for its band
            (st.addr(&fp, |i| i.transfer_port).map(|a| (a, fp)), tele, st.last_y)
        };
        let Some((addr, fp)) = target else { return };
        let (h, label) = (h.clone(), label.clone());
        tauri::async_runtime::spawn(async move {
            let packet = SpatialPacket { kind: PacketType::Drop, normalized_y: y, proximity: 1.0, payload: PayloadKind::File };
            if let (Ok(sock), Some(tele)) = (telemetry::sender().await, tele) {
                telemetry::send(&sock, tele, &packet).await;
            }
            let _ = h.emit_to(&label, "spatial", packet);
            let files = tokio::task::spawn_blocking(move || transfer::expand(&paths)).await.unwrap_or_default();
            let core = h.state::<Arc<Core>>().inner().clone();
            send_files(&core, addr, fp, files, None).await;
        });
    });
    Ok(w)
}

/// Toggle `window`'s click-through without waiting on the main thread. The tracker, session teardown and
/// drag setup run on tokio; a blocked main thread must not stall them.
pub(crate) fn set_click_through(app: &AppHandle, label: &str, ignore: bool) {
    let Some(w) = app.get_webview_window(label) else { return };
    let Some(engine) = app.try_state::<Arc<dyn SpatialPlatformEngine>>() else { return };
    let engine = engine.inner().clone();
    let _ = app.run_on_main_thread(move || {
        let _ = engine.set_click_through(&Overlay(w), ignore);
    });
}

/// Tauri's window as `tenkai_core::platform` sees it: keeps every Tauri type out of the core crate.
pub(crate) struct Overlay(pub(crate) tauri::WebviewWindow);

impl tenkai_core::platform::OverlayWindow for Overlay {
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), String> {
        self.0.set_ignore_cursor_events(ignore).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    fn ns_window(&self) -> Result<*mut std::ffi::c_void, String> {
        self.0.ns_window().map(|p| p.cast()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    fn ns_view(&self) -> Result<*mut std::ffi::c_void, String> {
        self.0.ns_view().map(|p| p.cast()).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "windows")]
    fn hwnd(&self) -> Result<*mut std::ffi::c_void, String> {
        self.0.hwnd().map(|h| h.0 as *mut std::ffi::c_void).map_err(|e| e.to_string())
    }
}

