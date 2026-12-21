//! The edge band and portal overlay windows: transparent, click-through, always on top, and
//! created only when a portal is actually placed (Core opens the band at launch, but its window
//! only exists while another device drives this one).
//!
//! Placement is native on purpose: GPUI 0.3.0 on macOS reports every display at origin (0,0), so
//! the window is positioned from `native::screens()` (NSScreen / EnumDisplayMonitors) instead of
//! `cx.displays()`. Windows are also inflated inward from the edge so the blocked-reason pill has
//! room beside the glow; the KVM hit box itself stays the narrow band Core placed.

use std::{cell::RefCell, collections::HashMap};

use gpui::*;
use tenkai_core::platform::{Edge, OverlayWindow, Portal, Rect};

use crate::{
    native::{self, NativeWindow, ScreenInfo},
    state::AppState,
    views::portal::OverlayView,
};

/// Extra logical points the overlay window reaches inside the screen, past the band, for the
/// blocked-reason pill on a left/right edge.
pub const PILL_REACH: f32 = 300.0;
/// Same, in depth on a top/bottom edge (the word-wrapped pill is shorter than it is wide).
pub const PILL_DEPTH: f32 = 84.0;

/// What Core asked for before any window exists: the device a drop goes to and the edge the
/// portal leaves on. `open_overlay` records this; `place_overlay` creates the window.
#[derive(Clone, Debug)]
pub struct Spec {
    pub to: Option<String>,
}

pub struct Live {
    pub handle: AnyWindowHandle,
    pub native: NativeWindow,
}

#[derive(Default)]
struct Store {
    specs: HashMap<String, Spec>,
    live: HashMap<String, Live>,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

/// Remember an overlay Core wants (`open_overlay`). The window is not built yet: that waits for
/// `place`, so a configured portal at launch and the band at session start appear already placed.
pub fn open(label: &str, to: Option<String>, _edge: Edge) {
    STORE.with(|store| {
        let mut store = store.borrow_mut();
        store.specs.entry(label.to_string()).or_insert(Spec { to });
    });
}

/// Move overlay `label` onto `portal`'s band, creating its window the first time. Returns the
/// physical band (the hit box), which the host loop records for diagnostics.
pub async fn place(
    cx: &mut AsyncApp,
    label: &str,
    portal: &Portal,
    state: Entity<AppState>,
) -> Option<Rect> {
    let band = portal.hit_box();
    // A paused Tenkai has no glow and must never sit over another app's clicks. No overlay window
    // is created while paused; Core re-places every portal on resume, so the spec registered by
    // `open_overlay` is all this call has to leave behind.
    if tenkai_core::pause::paused() {
        return Some(band);
    }
    log::debug!("overlay {label}: place {:?} on {:?}", band, portal.edge);
    let screens = native::screens();
    let target = window_frame(&screens, band, portal.edge);
    if target.is_none() {
        log::warn!(
            "overlay {label}: band {:?} is on no screen; placing it on a default edge",
            band
        );
    }
    let bounds = match &target {
        Some((frame, screen)) => to_logical_bounds(screen, *frame),
        None => default_bounds(portal.edge),
    };

    if STORE.with(|store| store.borrow().live.contains_key(label)) {
        if let Some((frame, screen)) = target {
            position_native(label, frame, &screen);
        }
        return Some(band);
    }

    let spec = STORE
        .with(|store| store.borrow().specs.get(label).cloned())
        .unwrap_or(Spec { to: None });

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let window_label = label.to_string();
    let (view_to, view_edge) = (spec.to.clone(), portal.edge);
    let handle = match cx
        .open_window(options, move |_window, cx| {
            let state = state.clone();
            cx.new(|cx| OverlayView::new(window_label, view_to, view_edge, state, cx))
        })
        .await
    {
        Ok(handle) => handle,
        Err(e) => {
            log::warn!("overlay {label} failed: {e}");
            return Some(band);
        }
    };

    cx.update(|cx| {
        let _ = handle.update(cx, |_view, window, _cx| {
            let native = NativeWindow::from_window(window).unwrap_or_else(|e| {
                log::warn!("overlay {label} has no raw handle: {e}");
                NativeWindow::null()
            });
            if !native.is_null() {
                if let Err(e) = tenkai_core::platform::engine().prepare_overlay(&native) {
                    log::warn!("overlay {label}: prepare_overlay failed: {e}");
                }
                // a portal band never eats clicks until a file drag is held in it
                let _ = native.set_ignore_cursor_events(true);
            }
            STORE.with(|store| {
                store.borrow_mut().live.insert(
                    label.to_string(),
                    Live {
                        handle: handle.into(),
                        native,
                    },
                );
            });
        });
    });

    if let Some((frame, screen)) = target {
        log::debug!("overlay {label}: window at {frame:?} on {}", screen.name);
        position_native(label, frame, &screen);
    }

    Some(band)
}

/// Toggle click-through for overlay `label`. Called from the main loop, so a busy tracker on a
/// tokio thread never touches AppKit directly.
pub fn set_click_through(_cx: &mut AsyncApp, label: &str, ignore: bool) {
    STORE.with(|store| {
        if let Some(live) = store.borrow().live.get(label)
            && let Err(e) = live.native.set_ignore_cursor_events(ignore)
        {
            log::warn!("overlay click-through: {e}");
        }
    });
}

/// The native handle of live overlay `label`, for the drag that starts inside it.
pub fn native(label: &str) -> Option<NativeWindow> {
    STORE.with(|store| store.borrow().live.get(label).map(|live| live.native))
}

/// The cursor came back carrying a drag: catch input on overlay `window`, press there, then start
/// what `step` carries. The driver's button-up ends it; if that already arrived, lift it again.
/// `carry_press` tells the session tracker that this press is holding the overlay open, so it can
/// hand the overlay back to click-through once the button is up (nothing else restores this).
pub fn hold_drag(core: &tenkai_core::Core, window: &str, step: tenkai_core::carry::Step) {
    use std::sync::atomic::Ordering;
    let Some(native) = native(window) else {
        tenkai_core::journal!("drag: no overlay {window}");
        return;
    };
    // before the overlay goes hot: the tracker must never see it catching input with no way back
    core.state.lock().unwrap().carry_press = Some(window.to_string());
    let engine = tenkai_core::platform::engine();
    let pressed_at = tenkai_core::DRIVER_UPS.load(Ordering::SeqCst);
    if let Err(e) = engine.set_click_through(&native, false) {
        tenkai_core::journal!("drag: {e}");
    }
    engine.inject(tenkai_core::platform::Injected::Button {
        button: 1,
        down: true,
    });
    carry_out(window, step);
    // the driver let go while this down was being set up: its up already ran first
    if tenkai_core::DRIVER_UPS.load(Ordering::SeqCst) != pressed_at {
        engine.inject(tenkai_core::platform::Injected::Button {
            button: 1,
            down: false,
        });
    }
}

/// Start the native drag `step` carries from overlay `window`.
pub fn carry_out(window: &str, step: tenkai_core::carry::Step) {
    use tenkai_core::carry::Step;
    let Some(native) = native(window) else {
        tenkai_core::journal!("drag: no overlay {window}");
        return;
    };
    let r = match step {
        Step::Stream(batch, files) => {
            tenkai_core::journal!(
                "drag: streaming batch {batch} ({} files) from {window}",
                files.len()
            );
            tenkai_core::carry::stream_drag(&native, batch, files)
        }
        Step::Start(files) => {
            tenkai_core::journal!("drag: {} complete files from {window}", files.len());
            tenkai_core::carry::start_files(&native, files)
        }
        // `Save` is done beside the transfer server, `Wait` has nothing to show yet
        Step::Wait | Step::Save(_) => return,
    };
    if let Err(e) = r {
        tenkai_core::journal!("drag: {e}");
    }
}

/// Hide overlay `label` for now (the band between sessions); its spec stays, so the next
/// `place` rebuilds it instead of re-registering it.
pub fn hide(cx: &mut AsyncApp, label: &str) {
    let live = STORE.with(|store| store.borrow_mut().live.remove(label));
    if let Some(live) = live {
        let _ = cx.update_window(live.handle, |_, window, _| window.remove_window());
    }
}

/// Drop overlay `label` for good (its portal was removed or its device unpaired).
pub fn close(cx: &mut AsyncApp, label: &str) {
    hide(cx, label);
    STORE.with(|store| {
        store.borrow_mut().specs.remove(label);
    });
}

/// Create a demo portal for screenshots and manual checks: `TENKAI_OVERLAY_DEMO=1`.
#[cfg(debug_assertions)]
pub fn demo(cx: &mut App, state: Entity<AppState>) {
    let screens = native::screens();
    let Some(screen) = screens.first().cloned() else {
        log::warn!("overlay demo: no screen");
        return;
    };
    let fingerprint = "demo0000cafe".to_string();
    {
        let peer = tenkai_core::network::discovery::Peer {
            info: tenkai_core::network::discovery::DeviceInfo {
                alias: "Studio Mac".into(),
                device_type: tenkai_core::network::discovery::DeviceType::Desktop,
                os: "macos".into(),
                fingerprint: fingerprint.clone(),
                aspect_ratio: 16.0 / 10.0,
                telemetry_port: 1,
                transfer_port: 2,
                kvm_port: 3,
                proto: tenkai_core::kvm::PROTOCOL,
                mac: None,
                // the point of the demo: a live portal that cannot be driven
                controllable: false,
                available: true,
                text: true,
            },
            addr: "127.0.0.1".parse().unwrap(),
            seen: std::time::Instant::now(),
        };
        state.update(cx, |state, _cx| {
            state
                .core
                .state
                .lock()
                .unwrap()
                .peers
                .insert(fingerprint.clone(), peer.clone());
            state.peers.insert(fingerprint.clone(), peer);
            state
                .device
                .paired
                .push(tenkai_core::settings::PairedDevice {
                    fingerprint: fingerprint.clone(),
                    alias: "Studio Mac".into(),
                });
            state.overlays.insert(
                "portal-demo".into(),
                crate::state::OverlayState {
                    edge: Some(Edge::Right),
                    hover: Some((0.42, 0.86)),
                },
            );
            state.show(crate::state::Tab::Feel);
            state.transfers.push(crate::state::TransferRow {
                id: 99,
                outgoing: true,
                name: "holiday.mov".into(),
                done: 62,
                total: 100,
                state: crate::state::TransferState::Active,
                start: std::time::Instant::now(),
                ended: None,
            });
        });
    }

    let portal = Portal {
        edge: Edge::Right,
        monitor: screen.rect(),
        start: 0.12,
        end: 0.88,
        reach: 120.0,
    };
    open("portal-demo", Some(fingerprint), Edge::Right);
    cx.spawn(async move |cx| {
        place(cx, "portal-demo", &portal, state).await;
    })
    .detach();
}

/// Move the window with the OS directly. AppKit's `setFrame` synchronously delivers a resize back
/// into GPUI, which needs App; going through `update_window` would hold that borrow and panic.
/// The host loop runs on the main thread, so the stored raw handle is valid here.
fn position_native(label: &str, frame: (f64, f64, f64, f64), screen: &ScreenInfo) {
    let native = STORE.with(|store| store.borrow().live.get(label).map(|live| live.native));
    if let Some(native) = native {
        position(&native, screen, frame);
    }
}

/// AppKit frames are logical points from the primary screen's bottom-left; Windows placement is
/// in physical pixels, which is also the space `frame` is computed in.
fn position(native: &NativeWindow, screen: &ScreenInfo, frame: (f64, f64, f64, f64)) {
    if native.is_null() {
        return;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = screen;
    #[cfg(target_os = "macos")]
    {
        let (x, y, w, h) = screen.to_logical(frame.0, frame.1, frame.2, frame.3);
        let main_height = native::screens().first().map(|s| s.height).unwrap_or(0.0);
        let Ok(ns) = native.ns_window() else { return };
        unsafe {
            let rect = objc2_foundation::NSRect::new(
                objc2_foundation::NSPoint::new(x, main_height - (y + h)),
                objc2_foundation::NSSize::new(w, h),
            );
            let ns = ns as *mut objc2::runtime::AnyObject;
            let _: () = objc2::msg_send![ns, setFrame: rect, display: true];
        }
    }
    #[cfg(target_os = "windows")]
    {
        let Ok(hwnd) = native.hwnd() else { return };
        const SWP_NOZORDER: u32 = 0x0004;
        const SWP_NOACTIVATE: u32 = 0x0010;
        unsafe extern "system" {
            fn SetWindowPos(
                hwnd: isize,
                after: isize,
                x: i32,
                y: i32,
                w: i32,
                h: i32,
                flags: u32,
            ) -> i32;
        }
        unsafe {
            SetWindowPos(
                hwnd as isize,
                0,
                frame.0.round() as i32,
                frame.1.round() as i32,
                frame.2.round().max(1.0) as i32,
                frame.3.round().max(1.0) as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (native, screen, frame);
    }
}

/// The physical window frame: the portal band, widened into the screen by the pill's reach.
/// Returns the frame and the display it belongs to, so the frame can be converted per OS.
pub fn window_frame(
    screens: &[ScreenInfo],
    band: Rect,
    edge: Edge,
) -> Option<((f64, f64, f64, f64), ScreenInfo)> {
    let (cx, cy) = (band.x + band.w / 2.0, band.y + band.h / 2.0);
    let screen = screens
        .iter()
        .find(|s| {
            let r = s.rect();
            cx >= r.x && cx < r.x + r.w && cy >= r.y && cy < r.y + r.h
        })?
        .clone();
    // a zero or non-finite band (a stale saved portal) has no window to create or resize
    if !(band.x.is_finite() && band.y.is_finite() && band.w.is_finite() && band.h.is_finite())
        || band.w < 1.0
        || band.h < 1.0
    {
        return None;
    }
    let scale = screen.scale.max(0.1);
    let inflate = PILL_REACH as f64 * scale;
    let depth = PILL_DEPTH as f64 * scale;
    let frame = match edge {
        Edge::Left => (band.x, band.y, band.w + inflate, band.h),
        Edge::Right => (band.x - inflate, band.y, band.w + inflate, band.h),
        Edge::Top => (band.x, band.y, band.w, band.h + depth),
        Edge::Bottom => (band.x, band.y - depth, band.w, band.h + depth),
    };
    // never hand GPUI a size it cannot create (0 or a fractional pixel that rounds to it)
    let frame = (frame.0, frame.1, frame.2.max(1.0), frame.3.max(1.0));
    Some((frame, screen))
}

/// GPUI window bounds are logical points; the native position above corrects any rounding of the
/// approximate origin on a mixed-DPI desktop.
fn to_logical_bounds(screen: &ScreenInfo, frame: (f64, f64, f64, f64)) -> Bounds<Pixels> {
    let (x, y, w, h) = screen.to_logical(frame.0, frame.1, frame.2, frame.3);
    Bounds::new(
        point(px(x as f32), px(y as f32)),
        size(px(w as f32), px(h as f32)),
    )
}

/// Where an overlay goes when `screens()` knows nothing yet (no display reported): the middle of
/// the primary edge, about 90 points deep like A2's placeholder.
pub fn default_bounds(edge: Edge) -> Bounds<Pixels> {
    let band = 90.0_f32;
    let long = 600.0_f32;
    match edge {
        Edge::Left => Bounds::new(point(px(0.), px(0.)), size(px(band + PILL_REACH), px(long))),
        Edge::Right => Bounds::new(point(px(0.), px(0.)), size(px(band + PILL_REACH), px(long))),
        Edge::Top => Bounds::new(point(px(0.), px(0.)), size(px(long), px(band + PILL_DEPTH))),
        Edge::Bottom => Bounds::new(point(px(0.), px(0.)), size(px(long), px(band + PILL_DEPTH))),
    }
}

#[cfg(test)]
mod tests {
    use super::{PILL_REACH, ScreenInfo, default_bounds, window_frame};
    use gpui::px;
    use tenkai_core::platform::{Edge, Rect};

    fn screen() -> ScreenInfo {
        ScreenInfo {
            index: 0,
            name: "main".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width: 1512.0,
            height: 982.0,
            scale: 2.0,
            main: true,
        }
    }

    fn band(edge: Edge) -> Rect {
        match edge {
            Edge::Left => Rect {
                x: 0.0,
                y: 200.0,
                w: 121.0,
                h: 500.0,
            },
            Edge::Right => Rect {
                x: 2903.0,
                y: 200.0,
                w: 121.0,
                h: 500.0,
            },
            Edge::Top => Rect {
                x: 200.0,
                y: 0.0,
                w: 500.0,
                h: 121.0,
            },
            Edge::Bottom => Rect {
                x: 200.0,
                y: 1843.0,
                w: 500.0,
                h: 121.0,
            },
        }
    }

    #[test]
    fn the_window_reaches_inward_past_the_band() {
        let (frame, s) = window_frame(&[screen()], band(Edge::Left), Edge::Left).unwrap();
        assert_eq!(s.index, 0);
        assert_eq!(frame, (0.0, 200.0, 121.0 + 600.0, 500.0));

        let (frame, _) = window_frame(&[screen()], band(Edge::Right), Edge::Right).unwrap();
        assert_eq!(frame, (2903.0 - 600.0, 200.0, 721.0, 500.0));

        let (frame, _) = window_frame(&[screen()], band(Edge::Top), Edge::Top).unwrap();
        assert_eq!(frame, (200.0, 0.0, 500.0, 121.0 + 168.0));

        let (frame, _) = window_frame(&[screen()], band(Edge::Bottom), Edge::Bottom).unwrap();
        assert_eq!(frame, (200.0, 1843.0 - 168.0, 500.0, 289.0));
    }

    #[test]
    fn the_band_sits_on_the_second_display_too() {
        let mut second = screen();
        second.index = 1;
        second.name = "side".into();
        second.origin_x = 3024.0;
        second.scale = 1.0;
        let b = Rect {
            x: 4400.0,
            y: 100.0,
            w: 121.0,
            h: 400.0,
        };
        let (frame, s) = window_frame(&[screen(), second], b, Edge::Right).unwrap();
        assert_eq!(s.index, 1);
        assert_eq!(frame, (4400.0 - 300.0, 100.0, 421.0, 400.0));
    }

    #[test]
    fn an_empty_or_unbounded_band_never_becomes_a_window() {
        for band in [
            Rect {
                x: 100.0,
                y: 200.0,
                w: 0.0,
                h: 500.0,
            },
            Rect {
                x: 100.0,
                y: 200.0,
                w: 121.0,
                h: -5.0,
            },
            Rect {
                x: f64::NAN,
                y: 200.0,
                w: 121.0,
                h: 500.0,
            },
        ] {
            assert!(
                window_frame(&[screen()], band, Edge::Left).is_none(),
                "{band:?}"
            );
        }
    }

    #[test]
    fn a_band_off_every_screen_has_no_frame() {
        assert!(
            window_frame(
                &[screen()],
                Rect {
                    x: -400.0,
                    y: -400.0,
                    w: 10.0,
                    h: 10.0
                },
                Edge::Left
            )
            .is_none()
        );
    }

    #[test]
    fn without_displays_a_default_still_has_room_for_the_pill() {
        let b = default_bounds(Edge::Right);
        assert!(b.size.width > px(PILL_REACH));
    }
}
