//! The GPUI side of `tenkai_core::Host`: the Core tasks run on tokio threads and cannot touch windows,
//! so every window request is posted to the app's main loop, which owns the windows and the tray.
//!
//! Monitors and window geometry are answered from caches the main loop refreshes, because Core asks
//! for them from background tasks (`watchdog`, diagnostics).

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
};

use tenkai_core::{
    Host,
    platform::{Edge, Portal, Rect},
};

/// One thing Core wants the main loop to do. All of them are cheap: no reply, no waiting, so a
/// session teardown on a tokio thread never blocks on a busy UI thread.
#[derive(Clone, Debug)]
pub enum HostRequest {
    OpenOverlay {
        label: String,
        to: Option<String>,
        edge: Edge,
    },
    PlaceOverlay {
        label: String,
        portal: Portal,
    },
    SetClickThrough {
        label: String,
        ignore: bool,
    },
    HideWindow(String),
    CloseWindow(String),
    ShowMain,
}

/// Outer frame of a window in physical px: `(x, y, width, height)`.
pub type WindowGeometry = (i32, i32, u32, u32);
/// Overlay label → frame, for `Host::window_geometry` (diagnostics).
pub type GeometryMap = HashMap<String, WindowGeometry>;

/// Set when Core wants the tray rebuilt. The menu touches AppKit/Cocoa, so the main loop does it.
static TRAY_DIRTY: AtomicBool = AtomicBool::new(false);

/// Take the pending tray refresh, if any.
pub fn take_tray_dirty() -> bool {
    TRAY_DIRTY.swap(false, Ordering::SeqCst)
}

/// The receiving end of [`GpuiHost`], held by the main loop.
pub struct HostLink {
    pub requests: Receiver<HostRequest>,
    /// every monitor in global physical px, as the last refresh saw them
    pub screens: Arc<Mutex<Vec<Rect>>>,
    /// overlay label → outer frame in physical px, for `diagnostics`
    pub geometry: Arc<Mutex<GeometryMap>>,
}

/// The GPUI app as Core sees it.
pub struct GpuiHost {
    requests: Sender<HostRequest>,
    screens: Arc<Mutex<Vec<Rect>>>,
    geometry: Arc<Mutex<GeometryMap>>,
    cache: PathBuf,
    downloads: PathBuf,
}

/// Build the host plus the main loop's link to it.
pub fn new(cache: PathBuf, downloads: PathBuf) -> (GpuiHost, HostLink) {
    let (requests, receiver) = channel();
    let screens = Arc::new(Mutex::new(Vec::new()));
    let geometry = Arc::new(Mutex::new(HashMap::new()));
    let host = GpuiHost {
        requests,
        screens: screens.clone(),
        geometry: geometry.clone(),
        cache,
        downloads,
    };
    (
        host,
        HostLink {
            requests: receiver,
            screens,
            geometry,
        },
    )
}

impl GpuiHost {
    fn post(&self, request: HostRequest) {
        // a closed loop means the app is going away: losing a window request then is fine
        let _ = self.requests.send(request);
    }
}

impl Host for GpuiHost {
    fn screens(&self) -> Vec<Rect> {
        self.screens.lock().unwrap().clone()
    }

    fn open_overlay(&self, label: &str, to: Option<String>, edge: Edge) -> Result<(), String> {
        self.post(HostRequest::OpenOverlay {
            label: label.into(),
            to,
            edge,
        });
        Ok(())
    }

    fn place_overlay(&self, label: &str, portal: &Portal) -> Result<(), String> {
        self.post(HostRequest::PlaceOverlay {
            label: label.into(),
            portal: *portal,
        });
        Ok(())
    }

    fn set_click_through(&self, label: &str, ignore: bool) {
        self.post(HostRequest::SetClickThrough {
            label: label.into(),
            ignore,
        });
    }

    fn hide_window(&self, label: &str) {
        self.post(HostRequest::HideWindow(label.into()));
    }

    fn show_main(&self) {
        self.post(HostRequest::ShowMain);
    }

    fn refresh_tray(&self) {
        TRAY_DIRTY.store(true, Ordering::SeqCst);
    }

    fn cache_dir(&self) -> PathBuf {
        self.cache.clone()
    }

    fn download_dir(&self) -> PathBuf {
        self.downloads.clone()
    }

    fn close_window(&self, label: &str) {
        self.post(HostRequest::CloseWindow(label.into()));
    }

    fn window_geometry(&self, label: &str) -> Option<WindowGeometry> {
        self.geometry.lock().unwrap().get(label).copied()
    }
}
