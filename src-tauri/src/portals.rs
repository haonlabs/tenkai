// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Portal placement: `tenkai_core` (`api::portals`) owns the settings and the decisions; this is the
//! Tauri window side (the command and the overlay positioning it needs).

use crate::{
    overlay::set_click_through,
    platform::Portal,
};
use std::sync::Arc;
use tauri::{Manager, State};
use tenkai_core::Core;

/// Store (or with `None`, remove) the portal to paired device `fingerprint` and put its overlay there.
/// Resolves with why the other side didn't follow, if it couldn't.
#[tauri::command]
pub async fn set_portal(core: State<'_, Arc<Core>>, fingerprint: String, portal: Option<Portal>, sync: bool) -> Result<Option<String>, String> {
    core.inner().clone().set_portal(fingerprint, portal, sync).await
}

/// Move overlay `label` onto `portal`'s band and show it, click-through.
pub(crate) fn place_overlay(app: &tauri::AppHandle, label: &str, portal: &Portal) -> tauri::Result<()> {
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
