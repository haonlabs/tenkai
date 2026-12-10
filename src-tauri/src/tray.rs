// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! The menu bar / tray, app lifecycle, and the macOS quit guard.

use crate::{
    kvm,
    AppState, DRIVING, MAIN_WINDOW, REAL_QUIT,
};
#[cfg(target_os = "windows")]
use crate::QUITTING;
use std::sync::atomic::Ordering;
#[cfg(target_os = "windows")]
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tenkai_core::journal;

pub(crate) fn show_main(app: &AppHandle) {
    // a menu bar app: opening the window brings its Dock icon back too
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        #[cfg(desktop)]
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// macOS menu bar app: hide every window and drop the Dock icon without ending the process. The tray icon,
/// networking and any session keep running; `show_main` (tray Open/click, Dock reopen, a second launch)
/// brings the window and the Dock icon back. Only the tray's Quit really exits.
#[cfg(target_os = "macos")]
pub(crate) fn hide_to_tray(app: &AppHandle) {
    for w in app.webview_windows().values() {
        let _ = w.hide();
    }
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

/// The system is logging out, restarting or shutting down: such a quit must never become hide-to-menu-bar.
/// `applicationShouldTerminate:` carries the reason in the quit Apple event's `kAEQuitReason` (`why?`)
/// attribute; the power-off notification sets the same flag as a fallback.
#[cfg(target_os = "macos")]
fn system_is_quitting() -> bool {
    use objc2_foundation::NSAppleEventManager;

    const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");
    const SYSTEM_REASONS: [u32; 6] = [
        u32::from_be_bytes(*b"logo"), // kAELogOut
        u32::from_be_bytes(*b"rlgo"), // kAEReallyLogOut
        u32::from_be_bytes(*b"rrst"), // kAEShowRestartDialog
        u32::from_be_bytes(*b"rest"), // kAERestart
        u32::from_be_bytes(*b"shut"), // kAEShutDown
        u32::from_be_bytes(*b"rsdn"), // kAEShowShutdownDialog
    ];
    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
    let Some(reason) = event.attributeDescriptorForKeyword(QUIT_REASON) else { return false };
    SYSTEM_REASONS.contains(&reason.enumCodeValue())
}

/// macOS: Dock's Quit and Cmd+Q send `terminate:` to NSApplication, which tao does not route through
/// `RunEvent::ExitRequested`. Add the delegate method that cancels that termination and hides to the tray,
/// except for a system quit (logout/restart/shutdown). The tray's Quit (`app.exit`) and the updater
/// (`app.restart`) still take the run-loop path and really exit.
#[cfg(target_os = "macos")]
pub(crate) fn install_quit_guard() {
    use objc2::runtime::{AnyObject, Imp, Sel};

    /// `-applicationShouldTerminate:`: (self, _cmd, NSApplication*) -> NSApplicationTerminateReply (NSUInteger)
    unsafe extern "C-unwind" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        // the system is logging out, restarting or shutting down: let it through, never block it
        if REAL_QUIT.load(Ordering::SeqCst) || system_is_quitting() {
            REAL_QUIT.store(true, Ordering::SeqCst);
            return 1; // NSTerminateNow
        }
        // AppKit calls delegate methods on the main thread.
        let mtm = unsafe { objc2::MainThreadMarker::new_unchecked() };
        let ns = NSApplication::sharedApplication(mtm);
        for window in ns.windows().iter() {
            window.orderOut(None);
        }
        let _ = ns.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        0 // NSTerminateCancel
    }

    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let ns = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let Some(delegate) = ns.delegate() else { return };
    // SAFETY: `delegate` is a live object; this only reads its class.
    let class = unsafe { objc2::ffi::object_getClass(objc2::rc::Retained::as_ptr(&delegate).cast()) };
    let Some(class) = (unsafe { class.as_ref() }) else { return };
    let sel = objc2::sel!(applicationShouldTerminate:);
    if class.instance_method(sel).is_none() {
        let imp: Imp = unsafe { std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize, Imp>(should_terminate) };
        // SAFETY: the IMP has exactly the selector's ABI (`Q@:@`: NSUInteger, self, _cmd, id) and lives for the process.
        let added = unsafe { objc2::ffi::class_addMethod(class as *const _ as *mut _, sel, imp, c"Q@:@".as_ptr()) };
        if !added.as_bool() {
            journal!("quit guard: could not install applicationShouldTerminate:");
        }
    }

    // a power-off notification beats the delegate check: set the flag so even a quit without a reason quits
    {
        use block2::RcBlock;
        use objc2_app_kit::{NSWorkspace, NSWorkspaceWillPowerOffNotification};
        use objc2_foundation::NSNotification;
        use std::ptr::NonNull;
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let block = RcBlock::new(|_: NonNull<NSNotification>| {
            REAL_QUIT.store(true, Ordering::SeqCst);
        });
        // SAFETY: the center lives for the app; the block only stores a flag, and the token is forgotten so
        // the observation stays registered for the process lifetime.
        let token = unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSWorkspaceWillPowerOffNotification), None, None, &block) };
        std::mem::forget(token);
    }
}

#[cfg(desktop)]
const TRAY: &str = "tenkai";

#[cfg(desktop)]
pub(crate) fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("Tenkai")
        .menu(&tray_menu(app.handle())?)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => show_main(app),
            "about" => {
                show_main(app);
                let _ = app.emit_to(MAIN_WINDOW, "about", ());
            }
            "disconnect" => {
                journal!("Disconnect from the tray");
                kvm::end_sessions()
            }
            "quit" => {
                journal!("quit from the tray");
                REAL_QUIT.store(true, Ordering::SeqCst);
                app.exit(0)
            }
            "autostart" => {
                let on = {
                    let state = app.state::<AppState>();
                    let mut s = state.lock().unwrap();
                    s.settings.manual_start = !s.settings.manual_start;
                    s.settings.save();
                    !s.settings.manual_start
                };
                set_autostart(app, on);
                refresh_tray(app);
            }
            id => {
                if let Some(fp) = id.strip_prefix("control:") {
                    let (app, fp) = (app.clone(), fp.to_string());
                    tauri::async_runtime::spawn(async move {
                        let core = app.state::<std::sync::Arc<tenkai_core::Core>>().inner().clone();
                        if let Err(error) = core.control(fp).await {
                            let _ = app.emit("kvm", serde_json::json!({ "active": false, "error": error }));
                        }
                    });
                }
            }
        })
        .on_tray_icon_event(move |tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = tray_image(false) {
        tray = tray.icon(icon);
        // macOS: a black-on-transparent template image, tinted by the menu bar (dark or light)
        #[cfg(target_os = "macos")]
        {
            tray = tray.icon_as_template(true);
        }
    }
    tray.build(app)?;
    Ok(())
}

/// The Tenkai tray glyph: `active` (a closed ring) while this computer drives another one.
/// macOS gets the black template PNG (18 pt, @2x here); elsewhere the Windows `.ico` badge.
#[cfg(desktop)]
fn tray_image(active: bool) -> Option<tauri::image::Image<'static>> {
    #[cfg(target_os = "macos")]
    let bytes: &'static [u8] = if active {
        include_bytes!("../icons/tray-active@2x.png")
    } else {
        include_bytes!("../icons/tray@2x.png")
    };
    #[cfg(not(target_os = "macos"))]
    let bytes: &'static [u8] = if active {
        include_bytes!("../icons/tray-active.ico")
    } else {
        include_bytes!("../icons/tray.ico")
    };
    tauri::image::Image::from_bytes(bytes).ok()
}

#[cfg(all(test, desktop))]
mod tray_icons {
    /// The tray files are embedded and decodable: an `.ico` needs tauri's `image-ico` feature.
    #[test]
    fn both_variants_decode() {
        let idle = super::tray_image(false).expect("idle tray icon decodes");
        let active = super::tray_image(true).expect("active tray icon decodes");
        #[cfg(target_os = "macos")]
        {
            assert_eq!((idle.width(), idle.height()), (36, 36));
            assert_eq!((active.width(), active.height()), (36, 36));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(idle.width() >= 16 && idle.height() >= 16);
            assert!(active.width() >= 16 && active.height() >= 16);
        }
        // macOS draws both as template images: it uses the alpha channel only, so an opaque background
        // would show as a solid square. (The Windows `.ico` must keep its transparent corners too.)
        for (name, icon) in [("idle", &idle), ("active", &active)] {
            let alpha = |a: u8| icon.rgba().chunks_exact(4).map(|px| px[3]).any(|v| v == a);
            assert!(alpha(0), "{name} tray icon has no transparent pixels: a macOS template draws a solid square");
            assert!(alpha(255), "{name} tray icon has no opaque pixels");
        }
    }
}

/// Open, "Control <device>" for every placed paired device (switch to it without the edge), Disconnect,
/// About, Quit.
#[cfg(desktop)]
fn tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(app, "open", "Open Tenkai", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let (devices, busy): (Vec<(String, String, bool)>, bool) = {
        let state = app.state::<AppState>();
        let s = state.lock().unwrap();
        let devices = s
            .settings
            .paired
            .iter()
            .filter(|d| s.settings.portals.contains_key(&d.fingerprint))
            .map(|d| (d.fingerprint.clone(), d.alias.clone(), s.peers.get(&d.fingerprint).map_or(true, |p| p.info.controllable)))
            .collect();
        (devices, s.session.is_some())
    };
    for (fp, alias, controllable) in devices {
        let text = if controllable { format!("Control {alias}") } else { format!("Control {alias} (finish setup there)") };
        menu.append(&MenuItem::with_id(app, format!("control:{fp}"), text, controllable, None::<&str>)?)?;
    }
    // only while another device drives this one: while driving, this computer's own mouse is over there,
    // so the tray can't be reached and Ctrl+Alt+Esc is the way out
    menu.append(&MenuItem::with_id(app, "disconnect", "Disconnect", busy, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let autostart = !app.state::<AppState>().lock().unwrap().settings.manual_start;
    menu.append(&tauri::menu::CheckMenuItem::with_id(app, "autostart", "Start with computer", true, autostart, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "about", "About Tenkai", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit Tenkai", true, None::<&str>)?)?;
    Ok(menu)
}

/// Tenkai starts (hidden, in the tray) when the user logs in: on unless they turned it off in the tray.
#[cfg(desktop)]
pub(crate) fn set_autostart(app: &AppHandle, on: bool) {
    use tauri_plugin_autostart::ManagerExt;
    let launch = app.autolaunch();
    if launch.is_enabled().ok() == Some(on) {
        return;
    }
    match if on { launch.enable() } else { launch.disable() } {
        Ok(()) => journal!("start with computer: {on}"),
        Err(e) => journal!("start with computer ({on}) failed: {e}"),
    }
}

/// Pairings or portals changed: the tray's device list follows.
pub(crate) fn refresh_tray(app: &AppHandle) {
    #[cfg(desktop)]
    {
        // Building and setting the tray menu is answered by the main thread. Post it instead of waiting:
        // session teardown and the tracker must not stall behind a busy main thread.
        let app = app.clone();
        let _ = app.clone().run_on_main_thread(move || {
            if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY), tray_menu(&app)) {
                let _ = tray.set_menu(Some(menu));
                if let Some(icon) = tray_image(DRIVING.load(Ordering::SeqCst)) {
                    // macOS: set both together so the template flag survives and the icon doesn't flicker
                    #[cfg(target_os = "macos")]
                    let _ = tray.set_icon_with_as_template(Some(icon), true);
                    #[cfg(not(target_os = "macos"))]
                    let _ = tray.set_icon(Some(icon));
                }
            }
        });
    }
}

/// Windows: does the main thread still dispatch window messages? A native menu (`Menu::popup`, the tray menu)
/// runs a modal loop inside the event handler: a posted `run_on_main_thread` closure stays queued until the
/// menu closes, but the loop still answers a sent `WM_NULL`. So an open menu is alive, not a hang. A truly
/// stuck thread does not answer within 10 s.
#[cfg(target_os = "windows")]
fn main_thread_alive(window: &tauri::WebviewWindow) -> bool {
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_BLOCK, WM_NULL},
    };
    let Ok(hwnd) = window.hwnd() else { return false };
    let mut answered: usize = 0;
    // SAFETY: our own window handle; `answered` is a valid out pointer for this call.
    unsafe { SendMessageTimeoutW(hwnd.0 as HWND, WM_NULL, 0, 0, SMTO_BLOCK, 10_000, &mut answered) != 0 }
}

/// Windows: a plain thread (not tokio) that proves the main thread and the tokio runtime still answer. If the
/// app wedges again like on 2026-12-09, write `hang.log` (independently of the normal logger, whose mutex may
/// be the stuck thing), restore cursors and lift held buttons, start a fresh copy of Tenkai and exit. F4
/// (the drag on its own thread) is what keeps a normal long drag from looking like a hang.
#[cfg(target_os = "windows")]
pub(crate) fn spawn_hang_watchdog(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("tenkai-hang".into()).spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
        if QUITTING.load(Ordering::SeqCst) {
            return; // normal shutdown, not a hang
        }
        // A native menu (tray, device right-click) runs a modal loop inside the event handler: it answers
        // window messages, but a posted `run_on_main_thread` closure stays queued until the menu closes. Ask
        // the window itself, so an open menu is not mistaken for a hang.
        match app.get_webview_window(MAIN_WINDOW) {
            Some(w) => {
                if !main_thread_alive(&w) {
                    hang_and_restart(&app, "main");
                }
            }
            // no window to ask (should not happen on desktop): the posted closure still proves the loop runs
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                let posted = app.run_on_main_thread(move || {
                    let _ = tx.send(());
                }).is_ok();
                if !posted || rx.recv_timeout(Duration::from_secs(10)).is_err() {
                    hang_and_restart(&app, "main");
                }
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        tauri::async_runtime::spawn(async move {
            let _ = tx.send(());
        });
        if rx.recv_timeout(Duration::from_secs(10)).is_err() {
            hang_and_restart(&app, "runtime");
        }
    });
    if let Err(e) = spawned {
        journal!("hang watchdog: {e}");
    }
}

/// Log where the app stopped, put the machine back in a usable state, start a fresh copy and leave this process.
#[cfg(target_os = "windows")]
fn hang_and_restart(app: &AppHandle, what: &str) {
    use std::io::Write;
    if QUITTING.load(Ordering::SeqCst) {
        return; // the event loop is already leaving: a shutdown is not a hang
    }
    if let Ok(dir) = app.path().app_data_dir().map(|d| d.join("logs")) {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("hang.log")) {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
            let _ = writeln!(f, "{secs} HANG: {what} did not answer for 10 s");
        }
    }
    crate::platform::emergency_restore();
    // Do not race the single-instance guard: start a detached shell that waits ~2 s (after this process has
    // exited) and then launches Tenkai again.
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        // `raw_arg`: the path's quotes must reach cmd.exe verbatim. `.arg()` would escape them as `\"`, which
        // cmd.exe does not undo, so `start` would get no program and the app would stay closed.
        let _ = std::process::Command::new("cmd")
            .raw_arg("/C")
            .raw_arg(restart_command(&exe))
            .creation_flags(0x0800_0000)
            .spawn();
    }
    std::process::exit(1);
}

/// The `cmd.exe` command line that starts a fresh Tenkai after this process is gone. Built as one raw string
/// on purpose: the executable path is quoted and `cmd` sees those quotes as written (see `hang_and_restart`).
#[cfg(any(target_os = "windows", test))]
fn restart_command(exe: &std::path::Path) -> String {
    // `ping -n 3` is a ~2 s sleep: the old process must exit and release the single-instance guard first
    format!("ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display())
}

#[cfg(test)]
mod restart_command_tests {
    use super::restart_command;
    use std::path::Path;

    /// The regression: `.arg()`/`.args()` escape the quotes as `\"`, which `cmd.exe` keeps literally, so
    /// `start "" "C:\Tenkai\tenkai.exe"` never runs and the app stays closed. The raw command must carry
    /// plain quotes.
    #[test]
    fn quotes_reach_cmd_verbatim() {
        let cmd = restart_command(Path::new(r"C:\Program Files\Tenkai\tenkai.exe"));
        assert_eq!(cmd, r#"ping -n 3 127.0.0.1 >nul & start "" "C:\Program Files\Tenkai\tenkai.exe""#);
        assert!(!cmd.contains(r#"\""#), "cmd.exe does not understand \\-escaped quotes");
    }

    #[test]
    fn an_ampersand_stays_inside_the_quoted_path() {
        // `&` outside quotes would split the command; inside the quotes it is part of the path
        let cmd = restart_command(Path::new(r"C:\Tools\a&b\tenkai.exe"));
        assert!(cmd.starts_with("ping -n 3 127.0.0.1 >nul & start "));
        assert!(cmd.ends_with(r#""C:\Tools\a&b\tenkai.exe""#));
    }
}

