// Modified for Tenkai (2026): rebrand, plus the Retina right-edge fix (PR #3 by albarmuzaqi).
//! OS abstraction for the Bezel Portal. All coordinates are global physical pixels,
//! top-left origin of the primary display, in the same space as the monitor list.

#[cfg(any(target_os = "macos", target_os = "windows"))]
use raw_window_handle::{RawWindowHandle, WindowHandle};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use tokio::sync::mpsc::UnboundedSender;

mod game_detect;
mod growing;
#[cfg(target_os = "windows")]
pub mod lockscreen;
#[cfg(target_os = "macos")]
mod macos;
mod permissions;
#[cfg(target_os = "macos")]
mod vdrag_macos;
#[cfg(target_os = "windows")]
mod vdrag_windows;
#[cfg(target_os = "windows")]
mod windows;

pub use game_detect::fullscreen_game_active;
pub use growing::Growing;

#[cfg(target_os = "macos")]
pub use vdrag_macos::start as drag_start;
#[cfg(target_os = "windows")]
pub use vdrag_windows::{start as drag_start, start_files as drag_start_files};
#[cfg(target_os = "windows")]
pub use windows::{hide_idle_cursor, show_idle_cursor_if_moved};

/// Control left this computer: hide the cursor left behind (Windows only; nothing to hide elsewhere).
#[cfg(not(target_os = "windows"))]
pub fn hide_idle_cursor() {}

/// The local mouse moved while idle: draw the cursor again (Windows only).
#[cfg(not(target_os = "windows"))]
pub fn show_idle_cursor_if_moved() {}

/// The overlay window as tenkai-core sees it, so the platform layer needs no UI toolkit. The host app
/// implements it for its own window type (GPUI's windows do).
pub trait OverlayWindow {
    /// Click-through on (`ignore`) or off; the window keeps receiving events when off.
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), String>;
    /// The native window as a raw-window-handle 0.6 handle. Hosts with a `HasWindowHandle` implement this
    /// (GPUI's window does); the default below serves hosts that still report their window
    /// through the legacy getters.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn window_handle(&self) -> Result<WindowHandle<'_>, String> {
        #[cfg(target_os = "macos")]
        {
            let view = std::ptr::NonNull::new(self.ns_view()?).ok_or("the window has no NSView")?;
            // SAFETY: the host owns the view and keeps it alive while the window is up.
            Ok(unsafe {
                WindowHandle::borrow_raw(RawWindowHandle::AppKit(
                    raw_window_handle::AppKitWindowHandle::new(view),
                ))
            })
        }
        #[cfg(target_os = "windows")]
        {
            let hwnd = std::num::NonZeroIsize::new(self.hwnd()? as isize)
                .ok_or("the window has no HWND")?;
            // SAFETY: the host owns the window and keeps it alive while it is up.
            Ok(unsafe {
                WindowHandle::borrow_raw(RawWindowHandle::Win32(
                    raw_window_handle::Win32WindowHandle::new(hwnd),
                ))
            })
        }
    }

    // Legacy host-side pointers, only for hosts that do not speak raw-window-handle yet (A0's
    // `crates/tenkai-app`). `ponytail:` delete these and the default `window_handle` above once that
    // spike implements `HasWindowHandle`.
    #[cfg(target_os = "macos")]
    fn ns_window(&self) -> Result<*mut c_void, String> {
        Err("this host reports no NSWindow".into())
    }
    #[cfg(target_os = "macos")]
    fn ns_view(&self) -> Result<*mut c_void, String> {
        Err("this host reports no NSView".into())
    }
    #[cfg(target_os = "windows")]
    fn hwnd(&self) -> Result<*mut c_void, String> {
        Err("this host reports no HWND".into())
    }
}

/// The AppKit `NSView` behind a raw handle (macOS).
#[cfg(target_os = "macos")]
fn ns_view(handle: &WindowHandle<'_>) -> Result<*mut c_void, String> {
    match handle.as_raw() {
        RawWindowHandle::AppKit(h) => Ok(h.ns_view.as_ptr()),
        other => Err(format!("not an AppKit window: {other:?}")),
    }
}

/// The Win32 `HWND` behind a raw handle (Windows).
#[cfg(target_os = "windows")]
fn hwnd(handle: &WindowHandle<'_>) -> Result<*mut c_void, String> {
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as *mut c_void),
        other => Err(format!("not a Win32 window: {other:?}")),
    }
}

#[cfg(target_os = "macos")]
pub use macos::{
    allow_input, app_is_bundled, app_version_identity, ask_input_access, reset_input_access,
};
#[cfg(target_os = "macos")]
pub use macos::{cursor_hidden, cursor_visible, ensure_cursor_visible};
pub use permissions::{
    attention, feature_permission, find, missing_count, open_settings as open_permission_settings,
    request as request_permission, required_missing_count, Feature, Permission, PermissionId,
    PermissionStatus, Scope,
};
#[cfg(target_os = "windows")]
pub(crate) use windows::firewall_status as windows_firewall_status;
#[cfg(target_os = "windows")]
pub use windows::{
    drag_finished, drag_started, emergency_restore, end_session_drag_cleanup, main_thread,
};

#[cfg(target_os = "macos")]
pub(crate) use macos::{mute_capture_tap, mute_local_output, restore_local_output, OutputMute};
#[cfg(target_os = "windows")]
pub(crate) use windows::{mute_local_output, restore_local_output, OutputMute};
#[cfg(not(target_os = "macos"))]
pub(crate) fn mute_capture_tap() -> bool {
    false
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) struct OutputMute;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn mute_local_output() -> Result<OutputMute, String> {
    Ok(OutputMute)
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) fn restore_local_output(_: OutputMute) -> Result<(), String> {
    Ok(())
}

/// The permissions this OS needs, with the status each one offers.
pub fn permissions() -> Vec<Permission> {
    permissions::current()
}

/// Open a `x-apple.systempreferences:` or `ms-settings:` deep link with the OS handler.
fn open_settings_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .status()
            .map(drop)
            .map_err(|e| format!("Couldn't open System Settings: {e}"))
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/c", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(drop)
            .map_err(|e| format!("Couldn't open Settings: {e}"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = url;
        Err("Opening system settings is not supported here".into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorSample {
    pub x: f64,
    pub y: f64,
    pub button_down: bool,
}

/// Platform-neutral input. Keys are PC/AT set-1 scancodes; extended keys are `0xE0xx`.
/// Buttons: 1 left, 2 right, 3 middle, 4 back, 5 forward. Wheel: 120 per notch.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InputEvent {
    Move {
        dx: i32,
        dy: i32,
    },
    Button {
        button: u8,
        down: bool,
    },
    Wheel {
        dx: i32,
        dy: i32,
    },
    Key {
        scan: u16,
        down: bool,
    },
    /// a Mac trackpad's system gesture, replayed as the receiving OS's shortcut
    Gesture {
        gesture: Gesture,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    /// the desktop (Space) to the left / right
    SpaceLeft = 1,
    SpaceRight = 2,
    /// Mission Control / Task View
    Overview = 3,
    /// the front app's windows (App Exposé)
    AppWindows = 4,
    ShowDesktop = 5,
    ZoomIn = 6,
    ZoomOut = 7,
    /// the previous page in browser history (two-finger trackpad swipe with the fingers moving right)
    HistoryBack = 8,
    /// the next page in browser history (two-finger trackpad swipe with the fingers moving left)
    HistoryForward = 9,
}

impl Gesture {
    pub fn from_u8(b: u8) -> Option<Self> {
        use Gesture::*;
        [
            SpaceLeft,
            SpaceRight,
            Overview,
            AppWindows,
            ShowDesktop,
            ZoomIn,
            ZoomOut,
            HistoryBack,
            HistoryForward,
        ]
        .into_iter()
        .find(|g| *g as u8 == b)
    }
}

/// Scroll Lock (set-1), the cursor-lock key as in Synergy; a Mac's F14 maps to it.
pub const LOCK_SCAN: u16 = 0x46;

/// What the local capture hook produced.
#[derive(Clone, Debug, PartialEq)]
pub enum Captured {
    Input(InputEvent),
    /// Ctrl+Alt+Esc: always hands control back to this machine.
    Escape,
}

/// What a key-down types on this computer's active keyboard layout (driver side, see `kvm::Tune::typed`).
#[derive(Debug, PartialEq)]
pub enum Typed {
    #[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
    // no layout lookup there
    Text(String),
    /// a dead key (it composes with the next one), or the up of a key that went as text
    Nothing,
    /// not a character (Enter, arrows, F-keys…): goes as its scancode
    Key,
}

/// `(scan, shift, alt, caps) → Typed` on the active layout; `alt` = AltGr on Windows, Option on a Mac.
pub type KeyText = fn(u16, bool, bool, bool) -> Typed;

/// The driver's layout lookup, if this OS has one.
pub fn key_text() -> Option<KeyText> {
    #[cfg(target_os = "windows")]
    return Some(windows::key_text);
    #[cfg(target_os = "macos")]
    return Some(macos::key_text);
    #[allow(unreachable_code)]
    None
}

static ORIGIN: std::sync::LazyLock<std::time::Instant> =
    std::sync::LazyLock::new(std::time::Instant::now);
static FED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_ms() -> u64 {
    ORIGIN.elapsed().as_millis() as u64
}

/// Dead-man switch: the session task calls this while it is alive and draining captured input.
pub fn feed() {
    FED.store(now_ms(), std::sync::atomic::Ordering::Relaxed);
}

/// No `feed` for 1.5 s: the session task panicked or hangs, so capture must give input back on its own.
pub fn starved() -> bool {
    now_ms().saturating_sub(FED.load(std::sync::atomic::Ordering::Relaxed)) > 1500
}

/// Input leaked past the capture hooks in the last session: the known input apps running ("" = none known). Windows only.
pub static LEAKED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The lock screen or a UAC prompt has the input (Windows' secure desktop): no app can inject or capture there.
pub fn secure_desktop() -> bool {
    #[cfg(target_os = "windows")]
    return windows::secure_desktop();
    #[allow(unreachable_code)]
    false
}

/// The lock screen is up and Tenkai can type on it anyway (Windows, `lockscreen` service installed from About).
pub fn secure_input() -> bool {
    #[cfg(target_os = "windows")]
    return lockscreen::available();
    #[allow(unreachable_code)]
    false
}

/// System or display sleep: input cannot reach this computer right now (including macOS Dark Wake /
/// Power Nap and Windows Modern Standby).
pub fn asleep() -> bool {
    #[cfg(target_os = "macos")]
    return macos::asleep();
    #[cfg(target_os = "windows")]
    return windows::asleep();
    #[allow(unreachable_code)]
    false
}

/// Subscribe once to OS sleep/wake and display power events; `on_change` wakes availability checks
/// immediately instead of waiting for the next poll tick.
pub fn watch_power(on_change: fn()) {
    #[cfg(target_os = "macos")]
    macos::watch_power(on_change);
    #[cfg(target_os = "windows")]
    windows::watch_power(on_change);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = on_change;
}

/// What a receiver asks its OS to perform. Positions are absolute physical px.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Injected {
    MoveTo {
        x: f64,
        y: f64,
    },
    Button {
        button: u8,
        down: bool,
    },
    Wheel {
        dx: i32,
        dy: i32,
    },
    Key {
        scan: u16,
        down: bool,
    },
    /// type this text at the cursor, whatever the layout
    Text {
        text: String,
    },
}

pub trait SpatialPlatformEngine: Send + Sync {
    /// Make the overlay non-activating, hidden from taskbar/app switcher, above full-screen apps,
    /// and click-through. Main thread only.
    fn prepare_overlay(&self, window: &dyn OverlayWindow) -> Result<(), String>;
    /// Toggle click-through. Overridable because some OS layers reset window styles when it changes.
    fn set_click_through(&self, window: &dyn OverlayWindow, ignore: bool) -> Result<(), String> {
        window.set_ignore_cursor_events(ignore)
    }
    /// Global cursor; polled because webviews get no mouse events during external OS drags.
    fn cursor(&self) -> Option<CursorSample>;
    /// May the tracker read `cursor()` as a pointer this user is moving? `false` while an app hides the
    /// cursor or confines it to its own window (a game with raw mouse input): the position it pins is not
    /// somebody pushing at a portal, so no crossing may be started from it.
    fn cursor_is_free(&self) -> bool {
        true
    }
    /// Swallow all local mouse/keyboard input and forward it to `out`; the cursor is parked at `park`.
    fn start_capture(
        &self,
        _park: (f64, f64),
        _out: UnboundedSender<Captured>,
    ) -> Result<(), String> {
        Err("input capture is not supported on this platform".into())
    }
    /// Give input back to the local machine and put the cursor at `warp_to`. Idempotent.
    fn stop_capture(&self, _warp_to: (f64, f64)) {}
    fn inject(&self, _event: Injected) {}
    /// Being driven: keep the cursor drawn until `false` (Windows draws none when no mouse is attached). Idempotent.
    fn show_cursor(&self, _on: bool) {}
    /// Received input can reach this OS (macOS: Accessibility is granted).
    fn can_inject(&self) -> bool {
        true
    }
    /// Cursor-lock key held right now on this machine's own keyboard: Scroll Lock (F14 on a Mac).
    fn lock_key_down(&self) -> bool {
        false
    }
}

/// Very early start-up: platform quirks that must be set before the first query (Windows: per-monitor-v2
/// DPI awareness, so monitor rects and cursor positions are physical pixels).
pub fn init() {
    #[cfg(target_os = "windows")]
    windows::init_dpi();
}

pub fn engine() -> Box<dyn SpatialPlatformEngine> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsEngine)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacEngine)
    }
}

/// Tenkai works with its window minimized or in the tray: no App Nap (macOS) and no automatic power throttling
/// (Windows 11 lowers minimized/hidden apps to low QoS and coarse timers), which would stall the 60 Hz tracker.
pub fn keep_running() {
    #[cfg(target_os = "windows")]
    windows::keep_running();
    #[cfg(target_os = "macos")]
    macos::keep_running();
}

/// Received input can reach this OS (macOS: Accessibility is granted).
pub fn input_access_granted() -> bool {
    #[cfg(target_os = "macos")]
    return macos::input_access_granted();
    #[allow(unreachable_code)]
    true
}

/// A password manager marked what's on the clipboard as secret: it never leaves this computer.
pub fn clipboard_concealed() -> bool {
    #[cfg(target_os = "windows")]
    return windows::clipboard_concealed();
    #[cfg(target_os = "macos")]
    return macos::clipboard_concealed();
    #[allow(unreachable_code)]
    false
}

/// Every clipboard read/write in this process, one at a time. Windows: the clipboard is opened for the
/// process (`OpenClipboard(NULL)`), not the thread, and two threads reading a picture at once corrupt the
/// heap (STATUS_HEAP_CORRUPTION; the history watcher and a crossing do exactly that).
fn with_clipboard<T>(
    f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, arboard::Error> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    f(&mut arboard::Clipboard::new()?)
}

/// Plain-text clipboard. `None` when empty, not text, secret, or held by another app.
pub fn clipboard_text() -> Option<String> {
    with_clipboard(|c| c.get_text())
        .ok()
        .filter(|t| !t.is_empty() && !clipboard_concealed())
}

/// Replace the clipboard text, unless it already holds exactly that (keeps clipboard-history apps clean).
pub fn set_clipboard_text(text: &str) {
    if let Err(e) = with_clipboard(|c| {
        if c.get_text().ok().as_deref() == Some(text) {
            Ok(())
        } else {
            c.set_text(text)
        }
    }) {
        journal!("clipboard: {e}");
    }
}

/// Picture on the clipboard: `(width, height, RGBA)`.
pub fn clipboard_image() -> Option<(usize, usize, Vec<u8>)> {
    with_clipboard(|c| c.get_image())
        .ok()
        .map(|i| (i.width, i.height, i.bytes.into_owned()))
}

pub fn set_clipboard_image(width: usize, height: usize, rgba: Vec<u8>) {
    if let Err(e) = with_clipboard(|c| {
        c.set_image(arboard::ImageData {
            width,
            height,
            bytes: rgba.into(),
        })
    }) {
        journal!("clipboard image: {e}");
    }
}

/// Files and folders copied in Explorer/Finder; empty when there are none.
pub fn clipboard_files() -> Vec<std::path::PathBuf> {
    with_clipboard(|c| c.get().file_list()).unwrap_or_default()
}

/// Put `paths` on the clipboard as copied files, ready to paste in Explorer/Finder or an app.
pub fn set_clipboard_files(paths: &[std::path::PathBuf]) {
    if let Err(e) = with_clipboard(|c| c.set().file_list(paths)) {
        journal!("clipboard files: {e}");
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn opposite(self) -> Edge {
        match self {
            Edge::Left => Edge::Right,
            Edge::Right => Edge::Left,
            Edge::Top => Edge::Bottom,
            Edge::Bottom => Edge::Top,
        }
    }
}

/// Pixel on `edge` of `r` at fraction `along` (top→bottom / left→right), `inset` px inside.
pub fn edge_point(r: Rect, edge: Edge, along: f64, inset: f64) -> (f64, f64) {
    let a = along.clamp(0.0, 1.0);
    let (ax, ay) = (
        (r.x + a * r.w).min(r.x + r.w - 1.0),
        (r.y + a * r.h).min(r.y + r.h - 1.0),
    );
    match edge {
        Edge::Left => (r.x + inset, ay),
        Edge::Right => (r.x + r.w - 1.0 - inset, ay),
        Edge::Top => (ax, r.y + inset),
        Edge::Bottom => (ax, r.y + r.h - 1.0 - inset),
    }
}

/// Calibrated segment of one monitor edge. `start`/`end` are fractions along the edge
/// (top→bottom or left→right); `reach` is the activation depth in px.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Portal {
    pub edge: Edge,
    pub monitor: Rect,
    pub start: f64,
    pub end: f64,
    pub reach: f64,
}

impl Portal {
    /// `(normalized_y, proximity)` when the cursor is within reach of the segment.
    pub fn sample(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        let m = self.monitor;
        // a saved or resized portal can end up empty or non-finite; it is then simply not there
        // rather than a divide by zero or a NaN position
        if !(self.start.is_finite() && self.end.is_finite() && self.end > self.start) {
            return None;
        }
        let reach = if self.reach.is_finite() && self.reach > 0.0 {
            self.reach
        } else {
            1.0
        };
        let (along, dist) = match self.edge {
            Edge::Left => ((y - m.y) / m.h, x - m.x),
            Edge::Right => ((y - m.y) / m.h, m.x + m.w - 1.0 - x),
            Edge::Top => ((x - m.x) / m.w, y - m.y),
            Edge::Bottom => ((x - m.x) / m.w, m.y + m.h - 1.0 - y),
        };
        // a Retina Mac's cursor stops at a fraction of a point short of the width: ×2 that is up to a pixel past
        // the last one, which still is the edge
        if dist < -1.0 || dist > reach || along < self.start || along > self.end {
            return None;
        }
        let dist = dist.max(0.0);
        let ny = (along - self.start) / (self.end - self.start);
        Some((ny as f32, (1.0 - dist / reach) as f32))
    }

    /// Area the overlay window occupies (the band sampled by `sample`).
    pub fn hit_box(&self) -> Rect {
        let m = self.monitor;
        let r = if self.reach.is_finite() {
            (self.reach.ceil() + 1.0).max(1.0)
        } else {
            1.0
        };
        // clamp a stale/corrupt segment to the edge instead of handing out a negative window size
        let start = if self.start.is_finite() {
            self.start.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let end = if self.end.is_finite() {
            self.end.clamp(0.0, 1.0)
        } else {
            start
        };
        let span = (end - start).max(0.0);
        match self.edge {
            Edge::Left | Edge::Right => Rect {
                x: if self.edge == Edge::Left {
                    m.x
                } else {
                    m.x + m.w - r
                },
                y: m.y + start * m.h,
                w: r,
                h: span * m.h,
            },
            Edge::Top | Edge::Bottom => Rect {
                x: m.x + start * m.w,
                y: if self.edge == Edge::Top {
                    m.y
                } else {
                    m.y + m.h - r
                },
                w: span * m.w,
                h: r,
            },
        }
    }

    /// Point on the calibrated segment at `normalized_y`, `inset` px inside the monitor.
    pub fn point(&self, normalized_y: f32, inset: f64) -> (f64, f64) {
        let along = self.start + normalized_y as f64 * (self.end - self.start);
        edge_point(self.monitor, self.edge, along, inset)
    }
}

/// Stretches of `edge` of screen `m` (fractions along it) a portal may use: not against another of
/// `screens` (the cursor just moves on to that one there) and not under one of `taken`.
pub fn free_spans(screens: &[Rect], m: Rect, edge: Edge, taken: &[Portal]) -> Vec<(f64, f64)> {
    let vertical = matches!(edge, Edge::Left | Edge::Right);
    let (lo, len) = if vertical { (m.y, m.h) } else { (m.x, m.w) };
    let mut blocked: Vec<(f64, f64)> = taken
        .iter()
        .filter(|p| p.edge == edge && p.monitor == m)
        .map(|p| (p.start, p.end))
        .collect();
    let c = CORNER / len;
    blocked.extend([(0.0, c), (1.0 - c, 1.0)]);
    for n in screens.iter().filter(|n| **n != m) {
        let touches = match edge {
            Edge::Left => n.x + n.w == m.x,
            Edge::Right => n.x == m.x + m.w,
            Edge::Top => n.y + n.h == m.y,
            Edge::Bottom => n.y == m.y + m.h,
        };
        if touches {
            let (a, b) = if vertical {
                (n.y, n.y + n.h)
            } else {
                (n.x, n.x + n.w)
            };
            blocked.push(((a - lo) / len, (b - lo) / len));
        }
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut free, mut at) = (vec![], 0.0f64);
    for (a, b) in blocked.into_iter().chain([(1.0, 1.0)]) {
        if a.min(1.0) > at {
            free.push((at, a.min(1.0)));
        }
        at = at.max(b);
    }
    free
}

/// Where a device newly put on `edge` goes: the whole of the longest free stretch of that edge on any
/// screen; `None` when no screen has room left there. The 150 px corner keep-outs still apply, so a
/// free edge is covered from caption button to caption button.
pub fn fit(screens: &[Rect], edge: Edge, taken: &[Portal]) -> Option<Portal> {
    let mut best: Option<(Rect, (f64, f64))> = None;
    for m in screens {
        for s in free_spans(screens, *m, edge, taken) {
            if best.is_none_or(|(_, b)| s.1 - s.0 > b.1 - b.0 + 1e-9) {
                best = Some((*m, s));
            }
        }
    }
    let (monitor, (start, end)) = best?;
    if end - start < 0.05 {
        return None;
    }
    Some(Portal {
        edge,
        monitor,
        start,
        end,
        reach: 120.0,
    })
}

/// Where a device paired just now goes: the whole free stretch of the right edge of the screen
/// farthest right, whatever the other screens' sizes or heights. `None` when no screen is known, or
/// the right edge has no room left (another portal on it, or a screen too short for the corners).
pub fn default_portal(screens: &[Rect], taken: &[Portal]) -> Option<Portal> {
    let monitor = screens
        .iter()
        .copied()
        .max_by(|a, b| (a.x + a.w).total_cmp(&(b.x + b.w)))?;
    let (start, end) = free_spans(screens, monitor, Edge::Right, taken)
        .into_iter()
        .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))?;
    if end - start < 0.05 {
        return None;
    }
    Some(Portal {
        edge: Edge::Right,
        monitor,
        start,
        end,
        reach: 120.0,
    })
}

/// A portal whose whole segment no longer lies on a free stretch of its edge (a screen was plugged in
/// beside it, or another portal took part of it): the screen it now shares the border with (for the
/// journal; `p.monitor` when it was another portal) and where `fit` puts it instead. `None`: still clear.
/// `others` are the other portals, which the new place avoids.
pub fn unshare(screens: &[Rect], p: Portal, others: &[Portal]) -> Option<(Rect, Portal)> {
    if free_spans(screens, p.monitor, p.edge, others)
        .iter()
        .any(|(a, b)| p.start >= a - 1e-9 && p.end <= b + 1e-9)
    {
        return None;
    }
    let vertical = matches!(p.edge, Edge::Left | Edge::Right);
    let (lo, len) = if vertical {
        (p.monitor.y, p.monitor.h)
    } else {
        (p.monitor.x, p.monitor.w)
    };
    let shared = screens
        .iter()
        .filter(|n| **n != p.monitor)
        .find(|n| {
            let touches = match p.edge {
                Edge::Left => n.x + n.w == p.monitor.x,
                Edge::Right => n.x == p.monitor.x + p.monitor.w,
                Edge::Top => n.y + n.h == p.monitor.y,
                Edge::Bottom => n.y == p.monitor.y + p.monitor.h,
            };
            if !touches {
                return false;
            }
            let (a, b) = if vertical {
                ((n.y - lo) / len, (n.y + n.h - lo) / len)
            } else {
                ((n.x - lo) / len, (n.x + n.w - lo) / len)
            };
            p.start < b && p.end > a
        })
        .copied()
        .unwrap_or(p.monitor);
    fit(screens, p.edge, others).map(|moved| (shared, moved))
}

/// px kept free at each end of every edge: caption buttons, Start, Show desktop live in the corners, and a
/// cursor thrown there to click them must not cross.
pub const CORNER: f64 = 150.0;

/// Move a saved portal off the corners (`CORNER`), keeping its length when it fits; true if it changed.
/// shortcut: may overlap another portal on the same edge after shrinking; re-place it in the layout if so
pub fn off_corners(p: &mut Portal) -> bool {
    let len = if matches!(p.edge, Edge::Left | Edge::Right) {
        p.monitor.h
    } else {
        p.monitor.w
    };
    let c = CORNER / len;
    let (lo, hi) = (c, 1.0 - c);
    if p.start >= lo - 1e-9 && p.end <= hi + 1e-9 {
        return false;
    }
    // an edge shorter than both keep-outs has no legal stretch: leave it be rather than flip the
    // segment inside out into a negative length
    if hi <= lo {
        return false;
    }
    let l = (p.end - p.start).min(hi - lo).max(0.0);
    p.start = p.start.max(lo).min((hi - l).max(lo)); // not clamp: hi - l can round below lo
    p.end = p.start + l;
    true
}

/// The screen a portal saved on `monitor` belongs to now that its resolution changed: the current screen
/// overlapping it most. `None`: `monitor` is still a screen, or no screen overlaps it (unplugged, or not
/// up yet right after boot: guessing then would move the portal for good).
pub fn refit(monitor: Rect, screens: &[Rect]) -> Option<Rect> {
    if screens.contains(&monitor) {
        return None;
    }
    let span = |a: f64, aw: f64, b: f64, bw: f64| ((a + aw).min(b + bw) - a.max(b)).max(0.0);
    let overlap =
        |s: &Rect| span(s.x, s.w, monitor.x, monitor.w) * span(s.y, s.h, monitor.y, monitor.h);
    screens
        .iter()
        .filter(|s| overlap(s) > 0.0)
        .max_by(|a, b| overlap(a).total_cmp(&overlap(b)))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portals_follow_their_screen_when_the_screens_change() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let (main, side) = (r(0.0, 0.0, 1920.0, 1080.0), r(1920.0, 0.0, 1280.0, 1024.0));
        assert_eq!(refit(side, &[main, side]), None, "unchanged");
        // resolution changed: the screen in the same spot, not the other one of the old size
        let big = r(0.0, 0.0, 2560.0, 1440.0);
        assert_eq!(
            refit(main, &[big, r(2560.0, 0.0, 1920.0, 1080.0)]),
            Some(big)
        );
        assert_eq!(
            refit(side, &[main, r(1920.0, 0.0, 1024.0, 768.0)]),
            Some(r(1920.0, 0.0, 1024.0, 768.0))
        );
        // unplugged or not up yet: stays where it was
        assert_eq!(refit(side, &[main]), None);
        assert_eq!(refit(main, &[]), None);
    }

    #[test]
    fn portal_moves_off_an_edge_shared_with_a_new_screen() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let (main, side) = (r(0.0, 0.0, 1920.0, 1080.0), r(1920.0, 0.0, 1920.0, 1080.0));
        // the Mac was placed on the primary's right edge before monitor 2 was plugged in there
        let mac = Portal {
            edge: Edge::Right,
            monitor: main,
            start: 0.25,
            end: 0.55,
            reach: 120.0,
        };
        assert_eq!(
            unshare(&[main], mac, &[]),
            None,
            "alone, the segment is free"
        );
        let (shared, moved) =
            unshare(&[main, side], mac, &[]).expect("the segment now sits on the border");
        assert_eq!(shared, side);
        assert_eq!(moved.monitor, side, "it moves to an outer edge");
        assert_eq!(moved.edge, Edge::Right);
        let c = CORNER / side.w;
        assert!(
            moved.start >= c - 1e-9 && moved.end <= 1.0 - c + 1e-9,
            "{moved:?}"
        );
        assert_eq!(unshare(&[main, side], moved, &[]), None, "and stays there");
        // an edge the new screen does not touch is left alone
        let bottom = Portal {
            edge: Edge::Bottom,
            monitor: main,
            start: 0.25,
            end: 0.55,
            reach: 120.0,
        };
        assert_eq!(unshare(&[main, side], bottom, &[]), None);
    }

    #[test]
    fn clipboard_pictures_can_be_read_from_several_threads_at_once() {
        // the history watcher and a crossing both read the picture; unserialised, that corrupted the heap
        set_clipboard_image(64, 64, vec![200; 64 * 64 * 4]);
        let readers: Vec<_> = (0..4)
            .map(|_| std::thread::spawn(|| (0..25).for_each(|_| drop(clipboard_image()))))
            .collect();
        readers.into_iter().for_each(|r| r.join().unwrap());
    }

    // second monitor at x=1920, 2560x1440, phone on its right edge, middle half calibrated
    const P: Portal = Portal {
        edge: Edge::Right,
        monitor: Rect {
            x: 1920.0,
            y: 0.0,
            w: 2560.0,
            h: 1440.0,
        },
        start: 0.25,
        end: 0.75,
        reach: 100.0,
    };

    #[test]
    fn right_edge_maps_segment_and_proximity() {
        assert_eq!(P.sample(4479.0, 360.0), Some((0.0, 1.0)));
        assert_eq!(P.sample(4479.0, 1080.0), Some((1.0, 1.0)));
        assert_eq!(P.sample(4429.0, 720.0), Some((0.5, 0.5)));
    }

    #[test]
    fn outside_reach_segment_or_monitor_is_none() {
        assert_eq!(P.sample(4378.0, 720.0), None); // 101 px away
        assert_eq!(P.sample(4479.0, 300.0), None); // above segment
        assert_eq!(P.sample(4481.0, 720.0), None); // past the monitor
    }

    #[test]
    fn retina_cursor_a_fraction_past_the_last_pixel_is_on_the_edge() {
        // a Mac stops the cursor at 2239.98 pt: ×2 that is 4479.96 px
        assert_eq!(P.sample(4479.96, 720.0), Some((0.5, 1.0)));
    }

    #[test]
    fn point_round_trips_through_sample() {
        let (x, y) = P.point(0.5, 10.0);
        assert_eq!((x, y), (4469.0, 720.0));
        assert_eq!(P.sample(x, y), Some((0.5, 0.9)));
    }

    #[test]
    fn top_edge_uses_x_as_along() {
        let p = Portal {
            edge: Edge::Top,
            start: 0.0,
            end: 1.0,
            ..P
        };
        assert_eq!(p.sample(1920.0 + 1280.0, 0.0), Some((0.5, 1.0)));
    }

    #[test]
    fn hit_box_covers_band() {
        let b = P.hit_box();
        assert_eq!((b.x, b.y, b.w, b.h), (4480.0 - 101.0, 360.0, 101.0, 720.0));
        let (cx, cy) = (b.x + 1.0, b.y + 1.0); // inner corner of the band samples
        assert!(P.sample(cx + 1.0, cy).is_some());
    }

    #[test]
    fn a_degenerate_portal_is_ignored_not_a_crash() {
        // a saved portal can be empty or hold non-finite values (a resized edge, a bad settings
        // file); sampling must not divide by zero and the hit box must not go negative
        for (start, end) in [
            (0.7, 0.7),
            (0.8, 0.2),
            (f64::NAN, 0.5),
            (0.2, f64::INFINITY),
        ] {
            let p = Portal { start, end, ..P };
            assert_eq!(p.sample(4479.0, 720.0), None, "{start}..{end}");
            let b = p.hit_box();
            assert!(b.h >= 0.0 && b.w >= 1.0, "{b:?} for {start}..{end}");
        }
        let wide = Portal {
            start: -4.0,
            end: 9.0,
            ..P
        };
        let b = wide.hit_box();
        assert_eq!((b.y, b.h), (0.0, 1440.0), "clamped to the edge");
    }

    #[test]
    fn a_full_edge_segment_covers_the_whole_free_stretch() {
        let screens = [Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        }];
        let p = fit(&screens, Edge::Right, &[]).expect("a free edge");
        let c = CORNER / 1080.0;
        assert_eq!(p.start, c);
        assert!((p.end - (1.0 - c)).abs() < 1e-12);
        let b = p.hit_box();
        assert!((b.h - p.end * 1080.0 + p.start * 1080.0).abs() < 1e-9);
        assert!(p.sample(1919.0, 0.0).is_none(), "corners stay free");
    }

    #[test]
    fn free_spans_skip_neighbouring_screens_and_other_portals() {
        let a = Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        };
        let b = Rect {
            x: 1920.0,
            y: 540.0,
            w: 1920.0,
            h: 1080.0,
        }; // lower half of a's right edge touches b
        let screens = [a, b];
        let c = CORNER / 1080.0;
        assert_eq!(free_spans(&screens, a, Edge::Right, &[]), vec![(c, 0.5)]);
        assert_eq!(
            free_spans(&screens, b, Edge::Left, &[]),
            vec![(0.5, 1.0 - c)]
        );
        let taken = [Portal {
            edge: Edge::Right,
            monitor: b,
            start: 0.35,
            end: 0.65,
            reach: 120.0,
        }];
        assert_eq!(
            free_spans(&screens, b, Edge::Right, &taken),
            vec![(c, 0.35), (0.65, 1.0 - c)]
        );
        // the whole longest stretch wins (first on a tie), corner to corner
        let p = fit(&screens, Edge::Right, &taken).unwrap();
        assert!(
            p.monitor == a && (p.start - c).abs() < 1e-9 && (p.end - 0.5).abs() < 1e-9,
            "{p:?}"
        );
        let p = fit(&[b], Edge::Right, &taken).unwrap();
        assert!((p.start - c).abs() < 1e-9 && (p.end - 0.35).abs() < 1e-9);
        // a full edge has no room
        let full = [Portal {
            start: 0.0,
            end: 1.0,
            ..taken[0]
        }];
        assert_eq!(fit(&[b], Edge::Right, &full), None);
    }

    #[test]
    fn a_new_device_starts_on_the_full_right_edge() {
        let m = Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        };
        let p = default_portal(&[m], &[]).expect("a free right edge");
        assert_eq!((p.edge, p.monitor), (Edge::Right, m));
        assert!((p.start - CORNER / 1080.0).abs() < 1e-9);
        assert!((p.end - (1.0 - CORNER / 1080.0)).abs() < 1e-9);
        assert!(
            (p.end - p.start - (1.0 - 2.0 * CORNER / 1080.0)).abs() < 1e-9,
            "the whole height between the corner keep-outs, not a partial segment"
        );
        assert_eq!(default_portal(&[], &[]), None, "no screens, no place");
    }

    #[test]
    fn a_new_device_takes_the_rightmost_screen_whatever_the_heights() {
        // a shorter screen on the right, shifted up: its whole edge, measured against its own height
        let left = Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        };
        let right = Rect {
            x: 1920.0,
            y: -240.0,
            w: 2560.0,
            h: 1440.0,
        };
        let p = default_portal(&[left, right], &[]).expect("room on the right screen");
        assert_eq!((p.edge, p.monitor), (Edge::Right, right));
        assert!((p.start - CORNER / 1440.0).abs() < 1e-9);
        assert!((p.end - (1.0 - CORNER / 1440.0)).abs() < 1e-9);

        // a far taller screen on the left must not win: "the right of this computer" is the outer edge
        let tall_left = Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1600.0,
        };
        let short_right = Rect {
            x: 1920.0,
            y: 700.0,
            w: 1280.0,
            h: 800.0,
        };
        let p = default_portal(&[tall_left, short_right], &[]).expect("room on the right screen");
        assert_eq!(p.monitor, short_right);
        assert!((p.start - CORNER / 800.0).abs() < 1e-9);
        assert!((p.end - (1.0 - CORNER / 800.0)).abs() < 1e-9);
    }

    #[test]
    fn a_new_device_gets_no_place_when_the_right_edge_is_used_up() {
        let m = Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        };
        let full = [Portal {
            edge: Edge::Right,
            monitor: m,
            start: 0.0,
            end: 1.0,
            reach: 120.0,
        }];
        assert_eq!(default_portal(&[m], &full), None);
        // a screen shorter than both corner keep-outs has no stretch left in the middle
        let tiny = Rect { h: 280.0, ..m };
        assert_eq!(default_portal(&[tiny], &[]), None);
    }

    #[test]
    fn saved_portals_move_off_the_corners() {
        let m = Rect {
            x: 0.0,
            y: 0.0,
            w: 1366.0,
            h: 768.0,
        };
        let c = CORNER / 1366.0;
        // Yusuf's laptop: top edge 0.64–0.94 sat over the caption buttons
        let mut p = Portal {
            edge: Edge::Top,
            monitor: m,
            start: 0.64,
            end: 0.94,
            reach: 120.0,
        };
        assert!(off_corners(&mut p));
        assert!((p.end - (1.0 - c)).abs() < 1e-9 && (p.end - p.start - 0.3).abs() < 1e-9);
        assert!(!off_corners(&mut p), "already clear");
        // a whole edge shrinks to what's left between the corners
        let mut p = Portal {
            start: 0.0,
            end: 1.0,
            ..p
        };
        assert!(off_corners(&mut p));
        assert!((p.start - c).abs() < 1e-9 && (p.end - (1.0 - c)).abs() < 1e-9);
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "windows")))]
mod handle_tests {
    use super::*;

    /// A host still on the legacy getters (A0's `NativeWindow`): its pointer must come out as the
    /// matching raw-window-handle without the platform layer ever seeing a UI toolkit type.
    struct Legacy(*mut c_void);

    impl OverlayWindow for Legacy {
        fn set_ignore_cursor_events(&self, _: bool) -> Result<(), String> {
            Ok(())
        }
        #[cfg(target_os = "macos")]
        fn ns_view(&self) -> Result<*mut c_void, String> {
            Ok(self.0)
        }
        #[cfg(target_os = "windows")]
        fn hwnd(&self) -> Result<*mut c_void, String> {
            Ok(self.0)
        }
    }

    #[test]
    fn legacy_getters_are_converted_to_a_raw_handle() {
        let ptr = std::ptr::NonNull::<c_void>::dangling().as_ptr();
        let legacy = Legacy(ptr);
        let handle = legacy
            .window_handle()
            .expect("a legacy getter still yields a handle");
        match handle.as_raw() {
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(h) => assert_eq!(h.ns_view.as_ptr(), ptr),
            #[cfg(target_os = "windows")]
            RawWindowHandle::Win32(h) => assert_eq!(h.hwnd.get() as *mut c_void, ptr),
            other => panic!("unexpected handle: {other:?}"),
        }
    }
}
