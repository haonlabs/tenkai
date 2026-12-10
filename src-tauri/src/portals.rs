// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Saved portals: placement, fitting them to the screens, and their overlays.

use crate::{
    device::{explain, screens},
    kvm,
    network::secure::Tls,
    overlay::{open_overlay, set_click_through},
    platform::{self, Edge, Portal},
    portal_label,
    tray::refresh_tray,
    AppState,
};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// Store (or with `None`, remove) the portal to paired device `fingerprint` and put its overlay there.
/// `sync`: the side changed, so that device puts this one on its opposite edge (or takes it off); resolves
/// with why it didn't, if it couldn't.
// async: building a window inside a sync command deadlocks WebView2 on Windows
#[tauri::command]
pub async fn set_portal(app: AppHandle, state: State<'_, AppState>, tls: State<'_, Arc<Tls>>, fingerprint: String, portal: Option<Portal>, sync: bool) -> Result<Option<String>, String> {
    let (to, alias, phone) = {
        let mut s = state.lock().unwrap();
        if !s.settings.is_paired(&fingerprint) {
            return Err("not paired".into());
        }
        match portal {
            Some(p) => s.settings.portals.insert(fingerprint.clone(), p),
            None => s.settings.portals.remove(&fingerprint),
        };
        s.settings.save();
        let alias = s.settings.paired.iter().find(|d| d.fingerprint == fingerprint).map(|d| d.alias.clone()).unwrap_or_default();
        let phone = s.peers.get(&fingerprint).is_some_and(|p| p.info.os == "android");
        (s.addr(&fingerprint, |i| i.kvm_port), alias, phone)
    };
    show_portal(&app, &fingerprint, portal)?;
    if !sync {
        return Ok(None);
    }
    let Some(to) = to else { return Ok(Some(format!("{alias} is offline: place this computer on its screens there"))) };
    let edge = portal.map(|p| p.edge);
    let placed = tokio::time::timeout(Duration::from_secs(5), kvm::place(&tls, to, &fingerprint, edge)).await;
    Ok(match placed.unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into())) {
        Ok(true) => None,
        // phones before 0.9.3 refused every Place; newer ones always accept
        Ok(false) if phone => Some(format!("{alias} runs an older Tenkai: update it, or set its side on the phone")),
        Ok(false) => Some(format!("{alias} has no free room on that side: place this computer on its screens there")),
        Err(e) => Some(explain(&app, &fingerprint, &e)),
    })
}

/// Tray, overlay window and its placement for the portal to `fingerprint` (already in settings).
fn show_portal(app: &AppHandle, fingerprint: &str, portal: Option<Portal>) -> Result<(), String> {
    refresh_tray(app);
    let label = portal_label(fingerprint);
    let Some(portal) = portal else {
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.close();
        }
        return Ok(());
    };
    open_overlay(app, &label, Some(fingerprint.to_string()), portal.edge).map_err(|e| e.to_string())?;
    let _ = app.emit_to(&label, "portal", portal.edge); // redraw for a new edge without a restart
    place_overlay(app, &label, &portal).map_err(|e| e.to_string())
}

/// Move overlay `label` onto `portal`'s band and show it, click-through.
pub(crate) fn place_overlay(app: &AppHandle, label: &str, portal: &Portal) -> tauri::Result<()> {
    let Some(w) = app.get_webview_window(label) else { return Ok(()) };
    let b = portal.hit_box();
    // twice: landing on a monitor with another scale makes Windows rescale the window (WM_DPICHANGED)
    for _ in 0..2 {
        w.set_position(tauri::PhysicalPosition::new(b.x as i32, b.y as i32))?;
        w.set_size(tauri::PhysicalSize::new(b.w as u32, b.h as u32))?;
    }
    w.show()?;
    // show() rewrites window styles on Windows; restore the overlay ones
    set_click_through(app, label, true);
    Ok(())
}

/// Put paired device `fp` on `edge` here (`None`: off this computer's screens), where that edge still has
/// room; one already on that edge stays where it is. `false`: not paired, or no room.
#[cfg(desktop)]
pub(crate) fn mirror_portal(app: &AppHandle, fp: &str, edge: Option<Edge>) -> bool {
    let screens = screens(app);
    let portal = {
        let state = app.state::<AppState>();
        let mut s = state.lock().unwrap();
        if !s.settings.is_paired(fp) {
            return false;
        }
        let portal = match edge {
            Some(e) if s.settings.portals.get(fp).is_some_and(|p| p.edge == e) => return true,
            Some(e) => {
                let taken: Vec<Portal> = s.settings.portals.iter().filter(|(f, _)| *f != fp).map(|(_, p)| *p).collect();
                let Some(p) = platform::fit(&screens, e, &taken) else { return false };
                s.settings.portals.insert(fp.to_string(), p);
                Some(p)
            }
            None => {
                s.settings.portals.remove(fp);
                None
            }
        };
        s.settings.save();
        portal
    };
    let (app, fp) = (app.clone(), fp.to_string());
    tauri::async_runtime::spawn(async move {
        drop(show_portal(&app, &fp, portal));
        let _ = app.emit("device", ()); // the layout map follows
    });
    true
}

