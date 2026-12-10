// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! What `Core` still needs from its host UI: windows, the tray and the domains not yet moved into
//! `tenkai-core` (checks, C2d).
//!
//! Every method here is a seam a later piece (C2d, C3) deletes by moving that domain into `Core`.
//! The Tauri app implements it today; the GPUI app will implement it later, unchanged.

use crate::platform::{Edge, Portal, Rect};
use std::path::PathBuf;

pub trait Host: Send + Sync + 'static {
    /// Every monitor of this computer, global physical px (the host knows its own windows/monitors).
    fn screens(&self) -> Vec<Rect>;

    /// Overlay window `label`, created if needed; `to` is the paired device a drop on it goes to.
    fn open_overlay(&self, label: &str, to: Option<String>, edge: Edge) -> Result<(), String>;
    /// Move overlay `label` onto `portal`'s band and show it.
    fn place_overlay(&self, label: &str, portal: &Portal) -> Result<(), String>;
    /// Toggle `label`'s click-through.
    fn set_click_through(&self, label: &str, ignore: bool);
    fn hide_window(&self, label: &str);
    /// Bring the main window up (a pairing prompt hidden in the tray would just time out).
    fn show_main(&self);
    /// Pairings or portals changed: the tray's device list follows.
    fn refresh_tray(&self);

    /// Cache files (clipboard history, transfer staging). Defaults to the OS temp folder.
    fn cache_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    /// Where received files go when the user hasn't picked a folder.
    fn download_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    /// Close window `label` for good (a portal whose device went away).
    fn close_window(&self, label: &str);

    /// Window `label`'s outer position and size in physical px, for diagnostics. `None`: no such window.
    fn window_geometry(&self, _label: &str) -> Option<(i32, i32, u32, u32)> {
        None
    }
}

impl<T: Host + ?Sized> Host for std::sync::Arc<T> {
    fn screens(&self) -> Vec<Rect> {
        (**self).screens()
    }
    fn open_overlay(&self, label: &str, to: Option<String>, edge: Edge) -> Result<(), String> {
        (**self).open_overlay(label, to, edge)
    }
    fn place_overlay(&self, label: &str, portal: &Portal) -> Result<(), String> {
        (**self).place_overlay(label, portal)
    }
    fn set_click_through(&self, label: &str, ignore: bool) {
        (**self).set_click_through(label, ignore)
    }
    fn hide_window(&self, label: &str) {
        (**self).hide_window(label)
    }
    fn show_main(&self) {
        (**self).show_main()
    }
    fn refresh_tray(&self) {
        (**self).refresh_tray()
    }
    fn cache_dir(&self) -> PathBuf {
        (**self).cache_dir()
    }
    fn download_dir(&self) -> PathBuf {
        (**self).download_dir()
    }
    fn close_window(&self, label: &str) {
        (**self).close_window(label)
    }
    fn window_geometry(&self, label: &str) -> Option<(i32, i32, u32, u32)> {
        (**self).window_geometry(label)
    }
}
