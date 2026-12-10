// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! What `tenkai_core::Core` still needs from Tauri: windows, the tray and the domains not yet moved
//! (C2b–C2d). Each method is a one-line call into the module that will itself move into Core later.

use crate::{
    device::screens,
    network::discovery::Peer,
    platform::{Edge, Portal, Rect},
    AppState, MAIN_WINDOW,
};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

pub(crate) struct TauriHost(pub(crate) AppHandle);

macro_rules! state {
    ($app:expr) => {
        $app.state::<AppState>().inner().clone()
    };
}

impl tenkai_core::Host for TauriHost {
    fn screens(&self) -> Vec<Rect> {
        screens(&self.0)
    }

    fn open_overlay(&self, label: &str, to: Option<String>, edge: Edge) -> Result<(), String> {
        crate::overlay::open_overlay(&self.0, label, to, edge).map(|_| ()).map_err(|e| e.to_string())
    }

    fn place_overlay(&self, label: &str, portal: &Portal) -> Result<(), String> {
        crate::portals::place_overlay(&self.0, label, portal).map_err(|e| e.to_string())
    }

    fn set_click_through(&self, label: &str, ignore: bool) {
        crate::overlay::set_click_through(&self.0, label, ignore)
    }

    fn hide_window(&self, label: &str) {
        // hiding a window is answered by the main thread: post it rather than block a session teardown
        let app = self.0.clone();
        let label = label.to_string();
        let _ = self.0.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(&label) {
                let _ = w.hide();
            }
        });
    }

    fn show_main(&self) {
        crate::tray::show_main(&self.0)
    }

    fn refresh_tray(&self) {
        crate::tray::refresh_tray(&self.0)
    }

    fn ask_pair(&self, from: Peer, code: String) -> tenkai_core::Prompt {
        let app = self.0.clone();
        Box::pin(async move {
            let state = state!(app);
            crate::pairing::ask_user(&app, &state, MAIN_WINDOW, &from, code).await
        })
    }

    fn mirror_portal(&self, fp: &str, edge: Option<Edge>) -> bool {
        crate::portals::mirror_portal(&self.0, fp, edge)
    }

    fn forget(&self, fp: &str) {
        crate::pairing::forget(&self.0, fp)
    }

    fn cache_dir(&self) -> PathBuf {
        self.0.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir())
    }

    fn download_dir(&self) -> PathBuf {
        self.0.path().download_dir().or_else(|_| self.0.path().app_data_dir()).unwrap_or_else(|_| std::env::temp_dir())
    }

    fn diagnostics(&self) -> String {
        crate::checks::report(&self.0)
    }
}
