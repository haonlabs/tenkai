// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Starting a carried file drag needs this host's own window: Core decides when, the window starts it.

use crate::{
    overlay::Overlay,
    platform::{Injected, SpatialPlatformEngine},
    DRIVER_UPS,
};
use std::sync::{atomic::Ordering, Arc};
use tauri::{AppHandle, Manager};
use tenkai_core::{carry, journal};

/// Start the native drag Core asked for on overlay `window`.
pub(crate) fn start(app: &AppHandle, window: &str, step: carry::Step) {
    let Some(w) = app.get_webview_window(window) else { return };
    match step {
        carry::Step::Start(files) => {
            #[cfg(target_os = "windows")]
            {
                // OLE runs on its own STA thread: the tao main thread stays free for the tray and teardown
                if let Err(e) = carry::start_files(&Overlay(w), files) {
                    journal!("drag: {e}");
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                // AppKit drag sessions belong on the main thread
                let _ = app.run_on_main_thread(move || {
                    let icon = drag::Image::Raw(include_bytes!("../icons/64x64.png").to_vec());
                    if let Err(e) = drag::start_drag(&w, drag::DragItem::Files(files), icon, |_, _| {}, Default::default()) {
                        journal!("drag: {e}");
                    }
                });
            }
        }
        carry::Step::Stream(batch, files) => {
            #[cfg(target_os = "windows")]
            {
                if let Err(e) = carry::stream_drag(&Overlay(w), batch, files) {
                    journal!("drag: {e}");
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = app.run_on_main_thread(move || {
                    if let Err(e) = carry::stream_drag(&Overlay(w), batch, files) {
                        journal!("drag: {e}");
                    }
                });
            }
        }
        carry::Step::Wait | carry::Step::Save(_) => {}
    }
}

/// Hold a carried drag's button on `window`, then start it: one main-thread closure keeps the order.
pub(crate) fn hold(app: &AppHandle, window: &str, step: carry::Step) {
    let Some(w) = app.get_webview_window(window) else { return };
    let engine = app.state::<Arc<dyn SpatialPlatformEngine>>().inner().clone();
    let pressed_at = DRIVER_UPS.load(Ordering::SeqCst);
    let app = app.clone();
    let label = window.to_string();
    let _ = app.clone().run_on_main_thread(move || {
        let _ = engine.set_click_through(&Overlay(w.clone()), false);
        engine.inject(Injected::Button { button: 1, down: true });
        start(&app, &label, step);
        // the driver let go while this down was waiting for the main thread: its up already ran first
        if released_since(pressed_at) {
            engine.inject(Injected::Button { button: 1, down: false });
        }
    });
}

/// Did the driven session inject a left button-up after `mark` was taken?
fn released_since(mark: u64) -> bool {
    DRIVER_UPS.load(Ordering::SeqCst) != mark
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_release_is_noticed_after_the_button_went_down() {
        let mark = DRIVER_UPS.load(Ordering::SeqCst);
        assert!(!released_since(mark), "nothing released yet: the synthetic down stays");
        DRIVER_UPS.fetch_add(1, Ordering::SeqCst); // the session task injected the driver's up first
        assert!(released_since(mark), "the posted closure must lift the button again");
    }
}
