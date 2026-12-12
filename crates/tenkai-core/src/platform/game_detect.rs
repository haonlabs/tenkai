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

/// Browsers and video players go full screen (and report the user as busy) all the time. They are
/// not games, so a full-screen browser video must not pause Tenkai.
///
/// ponytail: a short process-name list, not every player that exists; a new one needs a line here.
/// Matching a name is cheap and wrong only for a game sharing one of these names.
#[cfg(target_os = "windows")]
const NOT_GAMES: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "chromium",
    "vlc",
    "mpv",
    "wmplayer",
    "video.ui", // Movies & TV
    "mpc-hc",
    "mpc-hc64",
    "mpc-be",
    "mpc-be64",
    "potplayermini",
    "potplayermini64",
];

/// The foreground window's executable name, lower-case and without `.exe`.
#[cfg(target_os = "windows")]
unsafe fn process_name(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::WindowsAndMessaging::GetWindowThreadProcessId,
    };

    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return None;
    }
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut path = [0u16; 260];
    let mut len = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
    CloseHandle(process);
    if ok == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&path[..len as usize]);
    let exe = path.rsplit(['\\', '/']).next()?;
    Some(exe.strip_suffix(".exe").unwrap_or(exe).to_ascii_lowercase())
}

/// Borderless full-screen games often only report QUNS_BUSY (the user is "busy", not in an
/// exclusive D3D surface): count that only when the foreground window covers its whole monitor and
/// is not the desktop, the shell, a browser or a video player.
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
    if process_name(hwnd).is_some_and(|name| NOT_GAMES.contains(&name.as_str())) {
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
    // A window filling the screen is not a game: a browser or IDE in native full screen, a
    // slideshow and a kiosk all look the same to a size check, and pausing Tenkai for them was
    // worse than missing a game that ships without a category. Only the category counts.
    is_game_category(&app)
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
    category_is_game(&category.to_string())
}

#[cfg(any(target_os = "macos", test))]
fn category_is_game(category: &str) -> bool {
    category == "public.app-category.games" || category.ends_with("-games")
}

#[cfg(test)]
mod tests {
    use super::category_is_game;

    #[test]
    fn only_the_games_category_counts() {
        assert!(category_is_game("public.app-category.games"));
        assert!(category_is_game("public.app-category.puzzle-games"));
        // A browser, IDE or player in native full screen has a category like any app, and none of
        // these is a game even though the old size fallback treated the window as one.
        for category in [
            "public.app-category.developer-tools",
            "public.app-category.productivity",
            "public.app-category.utilities",
            "public.app-category.video",
            "public.app-category.entertainment",
            "",
        ] {
            assert!(!category_is_game(category), "{category}");
        }
    }
}
