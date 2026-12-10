// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! What `Core` still needs from its host UI: windows, the tray, native notifications' neighbours and the
//! domains not yet moved into `tenkai-core` (pairing prompts, portals, transfers, remote services).
//!
//! Every method here is a seam a later piece (C2b–C2d, C3) deletes by moving that domain into `Core`.
//! The Tauri app implements it today; the GPUI app will implement it later, unchanged.

use crate::{
    kvm,
    network::{
        discovery::Peer,
        secure::Stream,
    },
    platform::{Edge, Portal, Rect},
};
use std::{future::Future, net::SocketAddr, pin::Pin};

/// A pairing prompt's answer, awaited by the KVM receiver.
pub type Prompt = Pin<Box<dyn Future<Output = kvm::PairAnswer> + Send>>;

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

    /// Ask this computer's user to pair `from`, showing `code`; resolves with their answer.
    fn ask_pair(&self, from: Peer, code: String) -> Prompt;
    /// Put `fp` on `edge` here (`None`: off this computer's screens). `false`: not paired, or no room.
    fn mirror_portal(&self, fp: &str, edge: Option<Edge>) -> bool;
    /// Drop `fp`: pairing, portal and its overlay.
    fn forget(&self, fp: &str);

    fn allows_service(&self, service: kvm::Service, fp: &str) -> bool;
    fn on_service(&self, service: kvm::Service, fp: String, stream: Stream);

    /// Hand this computer's clipboard picture or files to `fp` beside the crossing.
    fn sync_clipboard(&self, to: SocketAddr, fp: String);
    /// A file drag hovering the edge goes to `fp`; returns the batch the cursor carries along.
    fn hand_off_drag(&self, to: SocketAddr, fp: String) -> Option<u64>;
    /// The cursor arrived with drag `batch`, its button still held: hold it on this OS too.
    fn hold_drag(&self, label: &str, batch: u64);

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
    fn ask_pair(&self, from: Peer, code: String) -> Prompt {
        (**self).ask_pair(from, code)
    }
    fn mirror_portal(&self, fp: &str, edge: Option<Edge>) -> bool {
        (**self).mirror_portal(fp, edge)
    }
    fn forget(&self, fp: &str) {
        (**self).forget(fp)
    }
    fn allows_service(&self, service: kvm::Service, fp: &str) -> bool {
        (**self).allows_service(service, fp)
    }
    fn on_service(&self, service: kvm::Service, fp: String, stream: Stream) {
        (**self).on_service(service, fp, stream)
    }
    fn sync_clipboard(&self, to: SocketAddr, fp: String) {
        (**self).sync_clipboard(to, fp)
    }
    fn hand_off_drag(&self, to: SocketAddr, fp: String) -> Option<u64> {
        (**self).hand_off_drag(to, fp)
    }
    fn hold_drag(&self, label: &str, batch: u64) {
        (**self).hold_drag(label, batch)
    }
    fn window_geometry(&self, label: &str) -> Option<(i32, i32, u32, u32)> {
        (**self).window_geometry(label)
    }
}
