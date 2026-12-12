//! Is a full-screen game in front on this computer right now? Polled by `pause`'s watcher.
//!
//! Detection is best effort: a miss only means Tenkai does not auto-pause (or resumes a little
//! later), never that it takes input away from a game. No other platform has a detector; there it
//! always answers `false`.

/// Whether a full-screen game is in front. Cheap enough to call once a second.
pub fn fullscreen_game_active() -> bool {
    #[cfg(target_os = "windows")]
    return windows_fullscreen_game();
    #[cfg(target_os = "macos")]
    return macos_fullscreen_game();
    #[allow(unreachable_code)]
    false
}

#[cfg(target_os = "windows")]
fn windows_fullscreen_game() -> bool {
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };

    let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
    // The "user notification state" is Windows' own full-screen signal (the one that silences
    // toasts): exclusive D3D games set it, and borderless full-screen games usually come through
    // as BUSY, which then needs the window check below.
    if unsafe { SHQueryUserNotificationState(&mut state) } < 0 {
        return false;
    }
    match state {
        QUNS_RUNNING_D3D_FULL_SCREEN => true,
        QUNS_BUSY => unsafe { foreground_covers_monitor() },
        _ => false,
    }
}

/// Borderless full-screen games often only report QUNS_BUSY (the user is "busy", not in an
/// exclusive D3D surface): count that only when the foreground window covers its whole monitor and
/// is not the desktop or the shell.
#[cfg(target_os = "windows")]
unsafe fn foreground_covers_monitor() -> bool {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        UI::WindowsAndMessaging::{
            GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect,
        },
    };

    let hwnd = GetForegroundWindow();
    if hwnd.is_null() || hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
        return false;
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    if len <= 0 {
        return false;
    }
    // The desktop and its wallpaper hosts, the taskbar and the shell's own core window can fill
    // the screen without a game being up.
    let class = String::from_utf16_lossy(&class[..len as usize]);
    if matches!(
        class.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
    ) {
        return false;
    }

    let mut window: RECT = zeroed();
    if GetWindowRect(hwnd, &mut window) == 0 {
        return false;
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return false;
    }
    let m = info.rcMonitor;
    // A borderless window may sit a couple of pixels past the edges; one that leaves a strip
    // uncovered (a normal maximised window, the desktop with the taskbar showing) does not count.
    window.left <= m.left + 2
        && window.top <= m.top + 2
        && window.right >= m.right - 2
        && window.bottom >= m.bottom - 2
}

#[cfg(target_os = "macos")]
fn macos_fullscreen_game() -> bool {
    // The watcher polls from a long-lived Tokio thread, which has no autorelease pool of its own.
    objc2::rc::autoreleasepool(|_| macos_game_in_front())
}

#[cfg(target_os = "macos")]
fn macos_game_in_front() -> bool {
    use objc2_app_kit::NSWorkspace;

    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return false;
    };
    let Some(bundle_id) = app.bundleIdentifier() else {
        return false;
    };
    let bundle_id = bundle_id.to_string();

    // Full-screen video is the one thing that looks exactly like a game and must not pause Tenkai.
    // ponytail: a fixed list, not every player that exists; the category check below does not
    // cover them because video players are not categorised as games.
    if is_ignored_bundle(&bundle_id) {
        return false;
    }
    if is_game_category(&app) {
        return true;
    }
    window_covers_display(app.processIdentifier())

    // ponytail: the fallback is a size heuristic, not a system full-screen signal. It misses a
    // borderless game whose window does not exactly fill a display, and it treats any other app
    // that happens to fill a display (a slideshow, a kiosk) as a game. The precise half is the
    // LSApplicationCategoryType check; the fallback covers games that ship without a category.
    // Upgrade: ScreenCaptureKit or the GameController framework if this ever misfires.
}

#[cfg(target_os = "macos")]
fn is_ignored_bundle(bundle_id: &str) -> bool {
    matches!(
        bundle_id,
        // Tenkai and Finder are never games.
        "id.haonlabs.tenkai"
            | "com.apple.finder"
            // QuickTime, TV, Music and the common third-party players.
            | "com.apple.QuickTimePlayerX"
            | "com.apple.TV"
            | "com.apple.Music"
            | "org.videolan.vlc"
            | "com.colliderli.iina"
            | "io.mpv"
    )
}

/// `LSApplicationCategoryType` from the frontmost app's Info.plist: the games category or one of
/// its `*-games` subcategories (puzzle-games, strategy-games, …).
#[cfg(target_os = "macos")]
fn is_game_category(app: &objc2_app_kit::NSRunningApplication) -> bool {
    use objc2_foundation::{NSBundle, NSString};

    let Some(url) = app.bundleURL() else {
        return false;
    };
    let Some(bundle) = NSBundle::bundleWithURL(&url) else {
        return false;
    };
    let key = NSString::from_str("LSApplicationCategoryType");
    let Some(value) = bundle.objectForInfoDictionaryKey(&key) else {
        return false;
    };
    let Some(category) = value.downcast_ref::<NSString>() else {
        return false;
    };
    let category = category.to_string();
    category == "public.app-category.games" || category.ends_with("-games")
}

/// The frontmost app owns a normal window that fills one of the displays.
#[cfg(target_os = "macos")]
fn window_covers_display(pid: i32) -> bool {
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFString, CFType};
    use objc2_core_graphics::{
        kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID,
        CGWindowListCopyWindowInfo, CGWindowListOption,
    };

    let displays = active_displays();
    if displays.is_empty() {
        return false;
    }
    let Some(windows) = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        kCGNullWindowID,
    ) else {
        return false;
    };
    // SAFETY: every element of this array is a Core Foundation object, which CFType represents.
    let windows: &CFArray<CFType> = unsafe { windows.cast_unchecked() };
    for window in windows.iter() {
        let Ok(info) = window.downcast::<CFDictionary>() else {
            continue;
        };
        // SAFETY: window-info dictionaries have Core Foundation string keys and Core Foundation
        // objects as values.
        let info: &CFDictionary<CFString, CFType> = unsafe { info.cast_unchecked() };
        // SAFETY: the list is an immutable snapshot; the borrows stay inside this iteration.
        let number = |key: &CFString| unsafe {
            info.get_unchecked(key)
                .and_then(|value| value.downcast_ref::<CFNumber>())
        };
        let owner = number(unsafe { kCGWindowOwnerPID }).and_then(|n| n.as_i32());
        if owner != Some(pid) {
            continue;
        }
        // 0 is the normal-window layer: the menu bar, Dock and our overlays live above it.
        let layer = number(unsafe { kCGWindowLayer }).and_then(|n| n.as_i32());
        if layer != Some(0) {
            continue;
        }
        // SAFETY: as above; the bounds dictionary is part of the same snapshot.
        let bounds = unsafe { info.get_unchecked(kCGWindowBounds) };
        let Some(bounds) = bounds.and_then(|b| b.downcast_ref::<CFDictionary>()) else {
            continue;
        };
        // SAFETY: window bounds are a dictionary of number values.
        let bounds: &CFDictionary<CFString, CFNumber> = unsafe { bounds.cast_unchecked() };
        let get = |key: &str| {
            let key = CFString::from_str(key);
            // SAFETY: as above.
            unsafe { bounds.get_unchecked(&key) }.and_then(|n| n.as_f64())
        };
        let (Some(x), Some(y), Some(w), Some(h)) =
            (get("X"), get("Y"), get("Width"), get("Height"))
        else {
            continue;
        };
        if displays.iter().any(|d| fills(x, y, w, h, d)) {
            return true;
        }
    }
    false
}

/// A window covering `display` (a couple of points of border is normal).
#[cfg(target_os = "macos")]
fn fills(x: f64, y: f64, w: f64, h: f64, display: &objc2_core_foundation::CGRect) -> bool {
    x <= display.origin.x + 2.0
        && y <= display.origin.y + 2.0
        && x + w >= display.origin.x + display.size.width - 2.0
        && y + h >= display.origin.y + display.size.height - 2.0
}

/// The bounds of every active display, in the same top-left global space as `kCGWindowBounds`.
#[cfg(target_os = "macos")]
fn active_displays() -> Vec<objc2_core_foundation::CGRect> {
    use objc2_core_graphics::{
        CGDirectDisplayID, CGDisplayBounds, CGError, CGGetActiveDisplayList,
    };

    let mut ids = [CGDirectDisplayID::default(); 16];
    let mut count = 0u32;
    let r = unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if r != CGError::Success {
        return Vec::new();
    }
    ids[..count.min(ids.len() as u32) as usize]
        .iter()
        .map(|id| CGDisplayBounds(*id))
        .collect()
}
