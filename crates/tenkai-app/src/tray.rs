//! The menu bar / notification-area icon, its menu, and the macOS window lifecycle.
//!
//! Tenkai is a menu-bar app: closing the window or quitting from the Dock/Cmd+Q hides it to the
//! tray (`Accessory`, no Dock icon) while discovery, sessions and the overlays keep running. Only
//! the tray's Quit ends the process, and a logout/restart/shutdown is never blocked.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
};

use tenkai_core::{DRIVING, PauseReason, pause};

use crate::state::AppState;

thread_local! {
    static TRAY: RefCell<Option<tray_icon::TrayIcon>> = const { RefCell::new(None) };
}

/// The user really means to leave: the tray's Quit (or a relaunch). Everything else hides.
static REAL_QUIT: AtomicBool = AtomicBool::new(false);
/// AppKit asked to terminate (Cmd+Q, the Dock's Quit): the main loop hides the window instead.
static HIDE_REQUESTED: AtomicBool = AtomicBool::new(false);

/// One tray menu command, parsed from a `muda` menu id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    About,
    Pause,
    Disconnect,
    Quit,
    /// "Control <device>" for the paired device with this fingerprint.
    Control(String),
}

pub fn action(id: &str) -> Option<Action> {
    Some(match id {
        "open" => Action::Open,
        "about" => Action::About,
        "pause" => Action::Pause,
        "disconnect" => Action::Disconnect,
        "quit" => Action::Quit,
        other => Action::Control(other.strip_prefix("control:")?.to_string()),
    })
}

/// Open Tenkai, "Control <device>" for every device placed on an edge, Disconnect, About, Quit.
/// Same list and rules as 0.9.x: only placed devices get a row, and one that cannot be driven yet
/// says so instead of disappearing.
fn menu(state: &AppState) -> Result<muda::Menu, String> {
    let menu = muda::Menu::new();
    let add = |item: &dyn muda::IsMenuItem| menu.append(item).map_err(|e| e.to_string());

    add(&muda::MenuItem::with_id("open", "Open Tenkai", true, None))?;
    add(&muda::MenuItem::with_id(
        "pause",
        pause_label(pause::paused(), pause::reason()),
        true,
        None,
    ))?;
    add(&muda::PredefinedMenuItem::separator())?;

    let busy = state.core.state.lock().unwrap().session.is_some();
    for device in &state.device.paired {
        if !state.device.portals.contains_key(&device.fingerprint) {
            continue;
        }
        // absent from the peer map (asleep or unreachable) does not prove it can't be driven
        let controllable = state
            .peers
            .get(&device.fingerprint)
            .is_none_or(|peer| peer.info.controllable && peer.info.available)
            && !pause::paused();
        add(&muda::MenuItem::with_id(
            format!("control:{}", device.fingerprint),
            control_label(&device.alias, controllable),
            controllable,
            None,
        ))?;
    }
    // only while another device drives this one: this computer's own pointer is over there then
    add(&muda::MenuItem::with_id(
        "disconnect",
        "Disconnect",
        busy,
        None,
    ))?;
    add(&muda::PredefinedMenuItem::separator())?;
    add(&muda::MenuItem::with_id(
        "about",
        "About Tenkai",
        true,
        None,
    ))?;
    add(&muda::MenuItem::with_id("quit", "Quit Tenkai", true, None))?;
    Ok(menu)
}

fn pause_label(paused: bool, reason: Option<PauseReason>) -> &'static str {
    match (paused, reason) {
        (false, _) => "Pause Tenkai",
        (true, Some(PauseReason::NoPeer)) => "Paused: no paired device ready — Resume",
        (true, _) => "Resume Tenkai",
    }
}

fn control_label(alias: &str, controllable: bool) -> String {
    if controllable {
        format!("Control {alias}")
    } else {
        format!("Control {alias} (finish setup there)")
    }
}

/// The Tenkai tray glyph: a closed ring while this computer drives another one. The black-on-alpha
/// template PNG works in both menu bar appearances; Windows scales the same 36 px image down.
fn icon(active: bool) -> Result<tray_icon::Icon, String> {
    let bytes: &'static [u8] = if active {
        include_bytes!("../assets/icons/tray-active@2x.png")
    } else {
        include_bytes!("../assets/icons/tray@2x.png")
    };
    let image = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (width, height) = image.dimensions();
    tray_icon::Icon::from_rgba_with_scale(image.into_raw(), width, height, 2.0)
        .map_err(|e| e.to_string())
}

/// Build the status item and keep it (and its menu) alive for the process lifetime.
pub fn setup(state: &AppState) -> Result<(), String> {
    let menu = menu(state)?;
    let mut builder = tray_icon::TrayIconBuilder::new()
        .with_tooltip("Tenkai")
        .with_menu(Box::new(menu))
        // left click opens the window; the menu is the right click (as in 0.9.x)
        .with_menu_on_left_click(false);
    if let Ok(icon) = icon(DRIVING.load(Ordering::SeqCst)) {
        #[cfg(target_os = "macos")]
        {
            builder = builder.with_icon_templated(icon);
        }
        #[cfg(not(target_os = "macos"))]
        {
            builder = builder.with_icon(icon);
        }
    }
    let tray = builder.build().map_err(|e| e.to_string())?;
    TRAY.with(|slot| slot.borrow_mut().replace(tray));
    Ok(())
}

/// Pairings, portals, who can be driven, or the active state changed: rebuild the menu and icon.
/// Called on the main thread from the event loop.
pub fn refresh(state: &AppState) {
    let menu = menu(state).ok();
    let icon = icon(DRIVING.load(Ordering::SeqCst)).ok();
    TRAY.with(|slot| {
        let slot = slot.borrow();
        let Some(tray) = slot.as_ref() else { return };
        if let Some(menu) = menu {
            tray.set_menu(Some(Box::new(menu)));
        }
        if let Some(icon) = icon {
            // macOS: keeping the template flag makes the glyph follow the menu bar's appearance
            #[cfg(target_os = "macos")]
            let _ = tray.set_icon_templated(Some(icon));
            #[cfg(not(target_os = "macos"))]
            let _ = tray.set_icon(Some(icon));
        }
    });
}

/// The tray's Quit (and the updater) call this before asking the app to leave.
pub fn request_quit() {
    REAL_QUIT.store(true, Ordering::SeqCst);
    // A driven session may have blanked this computer's system cursors (the arrow the driver left); the
    // process is about to go, so nothing would draw them again. Put the user's own cursors back.
    #[cfg(target_os = "windows")]
    tenkai_core::platform::emergency_restore();
}

/// The two ways AppKit can ask to terminate, neither of which should end a menu-bar app.
pub fn take_hide_requested() -> bool {
    HIDE_REQUESTED.swap(false, Ordering::SeqCst)
}

/// Quit reasons the system sends: logout, restart, shut down (dialog and direct). Returned by the
/// `kAEQuitReason` (`why?`) attribute of the Apple event that started the termination.
#[cfg(any(target_os = "macos", test))]
pub const SYSTEM_QUIT_REASONS: [u32; 6] = [
    u32::from_be_bytes(*b"logo"), // kAELogOut
    u32::from_be_bytes(*b"rlgo"), // kAEReallyLogOut
    u32::from_be_bytes(*b"rrst"), // kAEShowRestartDialog
    u32::from_be_bytes(*b"rest"), // kAERestart
    u32::from_be_bytes(*b"shut"), // kAEShutDown
    u32::from_be_bytes(*b"rsdn"), // kAEShowShutdownDialog
];

#[cfg(any(target_os = "macos", test))]
pub fn is_system_reason(code: u32) -> bool {
    SYSTEM_QUIT_REASONS.contains(&code)
}

/// macOS sends `terminate:` to NSApplication for Cmd+Q and the Dock's Quit. GPUI's delegate does
/// not implement `applicationShouldTerminate:`, so add it: a system quit (logout/restart/shutdown)
/// goes through, everything else is cancelled and the main loop hides the window to the menu bar.
#[cfg(target_os = "macos")]
pub fn install_quit_guard() {
    use objc2::runtime::{AnyObject, Imp, Sel};

    unsafe extern "C-unwind" fn should_terminate(
        _: *mut AnyObject,
        _: Sel,
        _: *mut AnyObject,
    ) -> usize {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

        if REAL_QUIT.load(Ordering::SeqCst) || system_is_quitting() {
            REAL_QUIT.store(true, Ordering::SeqCst);
            return 1; // NSTerminateNow
        }
        // let the GPUI main loop remove the window (it keeps the state) and drop the Dock icon
        HIDE_REQUESTED.store(true, Ordering::SeqCst);
        let mtm = unsafe { objc2::MainThreadMarker::new_unchecked() };
        let _ = NSApplication::sharedApplication(mtm)
            .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        0 // NSTerminateCancel
    }

    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let Some(delegate) = app.delegate() else {
        return;
    };
    // SAFETY: `delegate` is a live object; this only reads its class.
    let class =
        unsafe { objc2::ffi::object_getClass(objc2::rc::Retained::as_ptr(&delegate).cast()) };
    let Some(class) = (unsafe { class.as_ref() }) else {
        return;
    };
    let sel = objc2::sel!(applicationShouldTerminate:);
    if class.instance_method(sel).is_none() {
        let imp: Imp = unsafe {
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
                Imp,
            >(should_terminate)
        };
        // SAFETY: the IMP has exactly the selector's ABI (`Q@:@`: NSUInteger, self, _cmd, id) and
        // lives for the process.
        let added = unsafe {
            objc2::ffi::class_addMethod(class as *const _ as *mut _, sel, imp, c"Q@:@".as_ptr())
        };
        if !added.as_bool() {
            tenkai_core::journal!("quit guard: could not install applicationShouldTerminate:");
        }
    }

    // A power-off notification beats the delegate check: set the flag so even a quit without a
    // reason quits instead of hiding.
    {
        use block2::RcBlock;
        use objc2_app_kit::{NSWorkspace, NSWorkspaceWillPowerOffNotification};
        use objc2_foundation::NSNotification;
        use std::ptr::NonNull;

        let block = RcBlock::new(|_: NonNull<NSNotification>| {
            REAL_QUIT.store(true, Ordering::SeqCst);
        });
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: the center lives for the app; the block only stores a flag, and the token is
        // forgotten so the observation stays registered for the process lifetime.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceWillPowerOffNotification),
                None,
                None,
                &block,
            )
        };
        std::mem::forget(token);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn install_quit_guard() {}

#[cfg(target_os = "macos")]
fn system_is_quitting() -> bool {
    use objc2_foundation::NSAppleEventManager;

    const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");
    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else {
        return false;
    };
    let Some(reason) = event.attributeDescriptorForKeyword(QUIT_REASON) else {
        return false;
    };
    is_system_reason(reason.enumCodeValue())
}

/// Open the status item's menu without a mouse (screenshot hook only; the hidden menu bar leaves
/// no other way to capture it). A normal left click opens the window, so this temporarily asks
/// `tray-icon` to treat the click as a menu click.
#[cfg(target_os = "macos")]
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub fn open_menu() {
    TRAY.with(|slot| {
        let slot = slot.borrow();
        let Some(tray) = slot.as_ref() else { return };
        let Some(item) = tray.ns_status_item() else { return };
        let item_ptr: *mut objc2::runtime::AnyObject = (&*item as *const _ as *mut std::ffi::c_void).cast();
        tray.set_show_menu_on_left_click(true);
        // SAFETY: the status item is ours and alive for this call; `button` and `performClick:` are
        // AppKit's own selectors. The menu runs its nested loop inside performClick.
        unsafe {
            let button: *mut objc2::runtime::AnyObject = objc2::msg_send![item_ptr, button];
            if !button.is_null() {
                let _: () = objc2::msg_send![button, performClick: std::ptr::null_mut::<objc2::runtime::AnyObject>()];
            }
        }
        tray.set_show_menu_on_left_click(false);
    });
}

#[cfg(not(target_os = "macos"))]
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub fn open_menu() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logout_restart_and_shutdown_are_not_blocked() {
        for code in [b"logo", b"rlgo", b"rrst", b"rest", b"shut", b"rsdn"] {
            assert!(is_system_reason(u32::from_be_bytes(*code)));
        }
        assert!(!is_system_reason(u32::from_be_bytes(*b"????")));
        assert!(!is_system_reason(0));
    }

    #[test]
    fn control_rows_explain_a_device_that_is_not_ready() {
        assert_eq!(control_label("Pixel", true), "Control Pixel");
        assert_eq!(
            control_label("Pixel", false),
            "Control Pixel (finish setup there)"
        );
    }

    #[test]
    fn the_pause_row_says_why_it_paused() {
        assert_eq!(pause_label(false, None), "Pause Tenkai");
        assert_eq!(
            pause_label(true, Some(PauseReason::Manual)),
            "Resume Tenkai"
        );
        assert_eq!(pause_label(true, Some(PauseReason::Auto)), "Resume Tenkai");
        assert_eq!(
            pause_label(true, Some(PauseReason::NoPeer)),
            "Paused: no paired device ready — Resume"
        );
    }

    #[test]
    fn menu_ids_round_trip() {
        assert_eq!(action("open"), Some(Action::Open));
        assert_eq!(action("about"), Some(Action::About));
        assert_eq!(action("pause"), Some(Action::Pause));
        assert_eq!(action("disconnect"), Some(Action::Disconnect));
        assert_eq!(action("quit"), Some(Action::Quit));
        assert_eq!(action("control:ab12"), Some(Action::Control("ab12".into())));
        assert_eq!(action("whatever"), None);
    }
}
