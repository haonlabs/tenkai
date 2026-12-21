// Modified for Tenkai (2026).
use super::{
    Captured, CursorSample, Injected, InputEvent, OverlayWindow, SpatialPlatformEngine, Typed,
};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Mutex,
    },
};
use tokio::sync::mpsc::UnboundedSender;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Accessibility::MOUSEKEYS,
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetKeyState, GetKeyboardLayout, MapVirtualKeyExW, SendInput,
            ToUnicodeEx, VkKeyScanExW, INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
            KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE,
            MAPVK_VSC_TO_VK_EX, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
            MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
            MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
            MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, VK_CAPITAL, VK_CONTROL, VK_ESCAPE, VK_LBUTTON,
            VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_SCROLL, VK_SHIFT, VK_SPACE, VK_XBUTTON1,
            VK_XBUTTON2,
        },
        WindowsAndMessaging::{
            CallNextHookEx, CreateCursor, GetClipCursor, GetCursorInfo, GetCursorPos,
            GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
            GetWindowThreadProcessId, PeekMessageW, PostThreadMessageW, SetCursorPos,
            SetSystemCursor, SetTimer, SetWindowLongPtrW, SetWindowsHookExW, SystemParametersInfoW,
            UnhookWindowsHookEx, CURSORINFO, CURSOR_SHOWING, CURSOR_SUPPRESSED, GWL_EXSTYLE,
            HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MKF_AVAILABLE, MKF_MOUSEKEYSON, MSG,
            MSLLHOOKSTRUCT, PM_NOREMOVE, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_MOUSEPRESENT,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPIF_SENDCHANGE, SPI_GETMOUSEKEYS,
            SPI_SETCURSORS, SPI_SETMOUSEKEYS, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
            WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
            WM_TIMER, WM_USER, WM_XBUTTONDOWN, WM_XBUTTONUP, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        },
    },
};

/// Marks events we inject so our own hooks let them through.
const TAG: usize = 0x4C4F_4B41; // original four-byte tag, kept so injected events stay recognisable

/// Fixed per-monitor-v2 DPI awareness before the first monitor/cursor query: tao's monitor rects, `GetCursorPos`
/// and `SetCursorPos` only agree in physical pixels when the process says which space it is in. Already set
/// (tao, or the manifest) is fine: Windows refuses and changes nothing.
pub fn init_dpi() {
    // the thread that will pump tao (and therefore receive an injected press) runs this at startup
    MAIN_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// The tao/UI thread id (the one that receives injected presses), `0` before `init_dpi`.
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);

/// The UI thread whose input queue a virtual drag thread must share to see a held button.
pub fn main_thread() -> u32 {
    MAIN_THREAD.load(Ordering::SeqCst)
}

/// First `MoveTo` of a driven session: log where Windows actually put the cursor, so a coordinate-space
/// mismatch (mixed DPI, virtual desktop) shows up in the journal.
static FIRST_MOVE: AtomicBool = AtomicBool::new(true);

/// Mouse buttons this process pressed with `SendInput` and has not lifted yet (bit = button number - 1).
/// Session cleanup lifts only these: an up for a button nobody pressed still reaches the app under the
/// cursor, which is how a stray right mouse-up opened a context menu after every session and drag.
static PRESSED: AtomicU32 = AtomicU32::new(0);

/// Every injected key goes out one at a time from this thread. The Windows 11 Notepad (WinUI) reads the modifier
/// state late: Shift sent in the same burst as its letter is lost, and fast VK_PACKETs garble (12-15 ms per event
/// measured clean), so typed text is paced; plain key frames aren't, they just keep their place in line.
static TYPIST: std::sync::LazyLock<std::sync::mpsc::Sender<(INPUT, bool)>> =
    std::sync::LazyLock::new(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(INPUT, bool)>();
        std::thread::spawn(move || {
            for (input, paced) in rx {
                send(&input);
                if paced {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        });
        tx
    });

/// Every injected input; while the lock screen is up, through the lock screen helper when it's installed.
fn send(input: &INPUT) {
    if !(secure_desktop() && super::lockscreen::send(input)) {
        unsafe { SendInput(1, input, size_of::<INPUT>() as i32) };
    }
}

struct Capture {
    out: UnboundedSender<Captured>,
    park: POINT,
    ctrl: bool,
    alt: bool,
}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// times input leaked past our hooks this capture (read by `stop_capture`)
static LEAKS: AtomicU32 = AtomicU32::new(0);

/// Running apps known to put their own low-level mouse/keyboard hook in front of ours (exe name fragments, lowercase).
/// shortcut: a known list (Windows can't say who owns a hook from user mode), add names as users report them
const HOOKERS: &[(&str, &str)] = &[
    ("xmousebuttoncontrol", "X-Mouse Button Control"),
    ("autohotkey", "AutoHotkey"),
    ("lghub", "Logitech G Hub"),
    ("logioptions", "Logitech Options"),
    ("razer", "Razer Synapse"),
    ("steelseries", "SteelSeries GG"),
    ("icue", "Corsair iCUE"),
    ("mousewithoutborders", "Mouse Without Borders"),
    ("keyboardmanager", "PowerToys Keyboard Manager"),
    ("synergy", "Synergy"),
    ("barrier", "Barrier"),
    ("input-leap", "Input Leap"),
    ("sharemouse", "ShareMouse"),
    ("teamviewer", "TeamViewer"),
    ("anydesk", "AnyDesk"),
];

/// Names of `HOOKERS` running now.
fn hookers() -> Vec<&'static str> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let mut found = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            let exe = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
            for (frag, name) in HOOKERS {
                if exe.contains(frag) && !found.contains(name) {
                    found.push(*name);
                }
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    found
}

/// No input desktop we may open: the lock screen or a UAC prompt is up.
pub fn secure_desktop() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, OpenInputDesktop, DESKTOP_READOBJECTS,
    };
    unsafe {
        let d = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if d.is_null() {
            return true;
        }
        CloseDesktop(d);
        false
    }
}

pub struct WindowsEngine;

impl SpatialPlatformEngine for WindowsEngine {
    fn prepare_overlay(&self, window: &dyn OverlayWindow) -> Result<(), String> {
        show_cursors(); // a crash while driving another computer would have left them blank
        self.set_click_through(window, true)?;
        // A GPUI popup is still a top-level window, so DWM draws its frame and elevation shadow
        // around the transparent content. Turn non-client rendering off: no border, no shadow.
        let handle = window.window_handle()?;
        let hwnd: HWND = super::hwnd(&handle)?;
        unsafe {
            use windows_sys::Win32::Graphics::Dwm::{
                DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY,
            };
            let policy = DWMNCRP_DISABLED;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY as u32,
                &policy as *const _ as *const _,
                std::mem::size_of_val(&policy) as u32,
            );
        }
        Ok(())
    }

    fn set_click_through(&self, window: &dyn OverlayWindow, ignore: bool) -> Result<(), String> {
        // GPUI never rewrites the extended style, so the window's own click-through bits
        // (`WS_EX_LAYERED | WS_EX_TRANSPARENT`, set by the host's `OverlayWindow`) survive; this
        // pass only keeps the popup out of the taskbar and the app switcher.
        window.set_ignore_cursor_events(ignore)?;
        let handle = window.window_handle()?;
        let hwnd: HWND = super::hwnd(&handle)?;
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ((ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize,
            );
        }
        Ok(())
    }

    fn cursor(&self) -> Option<CursorSample> {
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return None; // e.g. secure desktop / UAC prompt
        }
        // high bit = key currently down; reported even while OLE drag owns the mouse
        let button_down = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0;
        Some(CursorSample {
            x: p.x as f64,
            y: p.y as f64,
            button_down,
        })
    }

    /// A game that draws its own pointer or confines it to its window reads the mouse raw: the cursor it
    /// pins at the window's edge says nothing about somebody pushing at a portal, so no crossing starts.
    /// A hidden (or touch-suppressed) cursor, or a clip rect smaller than the virtual desktop (a game
    /// window, remote desktop, VM), is not this desktop's pointer.
    fn cursor_is_free(&self) -> bool {
        unsafe {
            let mut info = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..zeroed()
            };
            let hidden = GetCursorInfo(&mut info) == 0
                || info.flags & (CURSOR_SHOWING | CURSOR_SUPPRESSED) != CURSOR_SHOWING
                || info.hCursor.is_null();
            if hidden {
                return false;
            }
            let mut clip = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClipCursor(&mut clip) != 0 {
                let (x, y) = (
                    GetSystemMetrics(SM_XVIRTUALSCREEN),
                    GetSystemMetrics(SM_YVIRTUALSCREEN),
                );
                let (w, h) = (
                    GetSystemMetrics(SM_CXVIRTUALSCREEN),
                    GetSystemMetrics(SM_CYVIRTUALSCREEN),
                );
                if clip.left > x || clip.top > y || clip.right < x + w || clip.bottom < y + h {
                    return false;
                }
            }
        }
        true
    }

    fn start_capture(
        &self,
        park: (f64, f64),
        out: UnboundedSender<Captured>,
    ) -> Result<(), String> {
        let park = POINT {
            x: park.0 as i32,
            y: park.1 as i32,
        };
        *CAPTURE.lock().unwrap() = Some(Capture {
            out,
            park,
            ctrl: false,
            alt: false,
        });
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        // LL hooks are delivered through the installing thread's message loop.
        std::thread::spawn(move || unsafe {
            let mut msg: MSG = zeroed();
            PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE); // create the queue before publishing
                                                                               // park first: once our LL hook is in, it would swallow this move like any other
            SetCursorPos(park.x, park.y);
            let module = GetModuleHandleW(null());
            let mut mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
            let mut keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), module, 0);
            if mouse.is_null() || keys.is_null() {
                for h in [mouse, keys] {
                    if !h.is_null() {
                        UnhookWindowsHookEx(h);
                    }
                }
                let _ = ready_tx.send(false);
                return;
            }
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
            hide_cursors(); // parked in the middle of this screen, it would only distract
            let _ = ready_tx.send(true);
            // Another app's LL hook installed after ours runs first and may not pass input on (seen with
            // input utilities running), so keys and moves leak to this machine. Watch for leaks and
            // move our hooks back to the front; Ctrl+Alt+Esc also works from what leaked.
            let mut was_down = keys_down();
            // hooks moved back to the front because input leaked past them (another app's hook): keys, mouse
            let (mut key_fixes, mut mouse_fixes) = (0u32, 0u32);
            SetTimer(null_mut(), 0, 15, None);
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.message != WM_TIMER {
                    continue;
                }
                let mut cap = CAPTURE.lock().unwrap();
                if cap
                    .as_ref()
                    .is_some_and(|c| c.out.is_closed() || super::starved())
                {
                    // the session task died or hangs: give input back without it
                    let _ = cap.take().unwrap().out.send(Captured::Escape);
                    journal!(
                        "capture: dead-man switch released input (session task gone or stalled)"
                    );
                    drop(cap);
                    let _ = HOOK_THREAD.compare_exchange(
                        GetCurrentThreadId(),
                        0,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    );
                    show_cursors();
                    break;
                }
                drop(cap);
                let down = keys_down();
                if (0..256).any(|vk| down[vk] && !was_down[vk]) {
                    UnhookWindowsHookEx(keys);
                    keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), module, 0);
                    key_fixes += 1;
                    LEAKS.fetch_add(1, Ordering::SeqCst);
                    if let Some(c) = CAPTURE.lock().unwrap().as_ref() {
                        let held = |vk: u16| down[vk as usize];
                        if held(VK_ESCAPE)
                            && (c.ctrl || held(VK_CONTROL))
                            && (c.alt || held(VK_MENU))
                        {
                            let _ = c.out.send(Captured::Escape);
                        }
                    }
                }
                was_down = down;
                let mut p = POINT { x: 0, y: 0 };
                if GetCursorPos(&mut p) != 0 && (p.x != park.x || p.y != park.y) {
                    SetCursorPos(park.x, park.y);
                    UnhookWindowsHookEx(mouse);
                    mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
                    mouse_fixes += 1;
                    LEAKS.fetch_add(1, Ordering::SeqCst);
                }
            }
            UnhookWindowsHookEx(mouse);
            UnhookWindowsHookEx(keys);
            if key_fixes + mouse_fixes > 0 {
                journal!("capture: input leaked past our hooks, re-hooked keyboard {key_fixes}×, mouse {mouse_fixes}× (another app's input hook?)");
            }
        });
        if ready_rx.recv() == Ok(true) {
            Ok(())
        } else {
            *CAPTURE.lock().unwrap() = None;
            journal!("capture: SetWindowsHookExW failed");
            Err("SetWindowsHookExW failed".into())
        }
    }

    fn stop_capture(&self, warp_to: (f64, f64)) {
        *CAPTURE.lock().unwrap() = None; // hooks pass everything through from here on
        let thread = HOOK_THREAD.swap(0, Ordering::SeqCst);
        unsafe {
            if thread != 0 {
                PostThreadMessageW(thread, WM_QUIT, 0, 0);
            }
            // a key whose press leaked here but whose release was captured would stay stuck
            let down = keys_down();
            for vk in (0..256u16).filter(|&vk| down[vk as usize]) {
                let mut input: INPUT = zeroed();
                input.r#type = INPUT_KEYBOARD;
                input.Anonymous.ki = KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: TAG,
                };
                SendInput(1, &input, size_of::<INPUT>() as i32);
            }
            SetCursorPos(warp_to.0 as i32, warp_to.1 as i32);
            show_cursors();
            journal!(
                "capture stopped, cursors restored, at ({}, {})",
                warp_to.0 as i32,
                warp_to.1 as i32
            );
        }
        if LEAKS.swap(0, Ordering::SeqCst) > 0 {
            let apps = hookers();
            journal!("input leaked past our hooks; known input apps running: {apps:?}");
            *super::LEAKED.lock().unwrap() = Some(apps.join(", "));
        }
    }

    fn inject(&self, event: Injected) {
        let mut input: INPUT = unsafe { zeroed() };
        unsafe {
            match event {
                Injected::Text { text } => {
                    // characters on the active layout go as real keys (+ Shift/Ctrl/Alt): the Windows 11 Notepad
                    // garbles fast KEYEVENTF_UNICODE (VK_PACKET) bursts; anything else as UTF-16 units
                    let hkl = GetKeyboardLayout(GetWindowThreadProcessId(
                        GetForegroundWindow(),
                        null_mut(),
                    ));
                    let caps = GetKeyState(VK_CAPITAL as i32) & 1 != 0;
                    let ki = |vk: u16, scan: u16, flags: u32| {
                        let mut i: INPUT = zeroed();
                        i.r#type = INPUT_KEYBOARD;
                        i.Anonymous.ki = KEYBDINPUT {
                            wVk: vk,
                            wScan: scan,
                            dwFlags: flags,
                            time: 0,
                            dwExtraInfo: TAG,
                        };
                        i
                    };
                    let mut inputs: Vec<INPUT> = Vec::with_capacity(text.len() * 2);
                    for unit in text.encode_utf16() {
                        let r = VkKeyScanExW(unit, hkl);
                        if r == -1 {
                            inputs.extend([
                                ki(0, unit, KEYEVENTF_UNICODE),
                                ki(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                            ]);
                            continue;
                        }
                        let vk = (r & 0xFF) as u16;
                        let mut mods = (r >> 8) as u8;
                        if caps && (b'A' as u16..=b'Z' as u16).contains(&vk) {
                            mods ^= 1; // Caps Lock already flips letters
                        }
                        let held: Vec<u16> = [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)]
                            .into_iter()
                            .filter(|(bit, _)| mods & bit != 0)
                            .map(|(_, k)| k)
                            .collect();
                        inputs.extend(held.iter().map(|&m| ki(m, 0, 0)));
                        let scan = MapVirtualKeyExW(vk as u32, 0, hkl) as u16; // MAPVK_VK_TO_VSC
                        inputs.extend([ki(vk, scan, 0), ki(vk, scan, KEYEVENTF_KEYUP)]);
                        inputs.extend(held.iter().rev().map(|&m| ki(m, 0, KEYEVENTF_KEYUP)));
                    }
                    let typist = &*TYPIST;
                    for i in inputs {
                        let _ = typist.send((i, true));
                    }
                    return;
                }
                Injected::Key { scan, down } => {
                    input.r#type = INPUT_KEYBOARD;
                    let ki = &mut input.Anonymous.ki;
                    ki.wScan = scan & 0xFF;
                    ki.dwFlags = KEYEVENTF_SCANCODE
                        | if scan & 0xFF00 == 0xE000 {
                            KEYEVENTF_EXTENDEDKEY
                        } else {
                            0
                        }
                        | if down { 0 } else { KEYEVENTF_KEYUP };
                    ki.dwExtraInfo = TAG;
                    // behind any text still being typed, so Enter never overtakes it
                    let _ = TYPIST.send((input, false));
                    return;
                }
                _ => {
                    input.r#type = INPUT_MOUSE;
                    let mi = &mut input.Anonymous.mi;
                    mi.dwExtraInfo = TAG;
                    match event {
                        Injected::MoveTo { x, y } => {
                            // physical px, the same space as tao's monitor rects and GetCursorPos. Absolute
                            // SendInput normalised against the virtual desktop landed short (or back on the
                            // primary) when the monitors scale differently; SetCursorPos has no second space.
                            let (ix, iy) = (x.round() as i32, y.round() as i32);
                            let secure = secure_desktop();
                            if secure {
                                // SetCursorPos moves the cursor on this app's own desktop only, and a zero
                                // relative move carries no position: on the lock screen/UAC desktop the SYSTEM
                                // helper replays the INPUT, so keep the old absolute virtual-desktop move.
                                let (vx, vy) = (
                                    GetSystemMetrics(SM_XVIRTUALSCREEN) as f64,
                                    GetSystemMetrics(SM_YVIRTUALSCREEN) as f64,
                                );
                                let (vw, vh) = (
                                    GetSystemMetrics(SM_CXVIRTUALSCREEN) as f64,
                                    GetSystemMetrics(SM_CYVIRTUALSCREEN) as f64,
                                );
                                mi.dx = ((x - vx) * 65535.0 / (vw - 1.0).max(1.0)).round() as i32;
                                mi.dy = ((y - vy) * 65535.0 / (vh - 1.0).max(1.0)).round() as i32;
                                mi.dwFlags = MOUSEEVENTF_MOVE
                                    | MOUSEEVENTF_ABSOLUTE
                                    | MOUSEEVENTF_VIRTUALDESK;
                            } else {
                                SetCursorPos(ix, iy);
                                // one zero relative move so the window under the cursor gets a WM_MOUSEMOVE
                                mi.dx = 0;
                                mi.dy = 0;
                                mi.dwFlags = MOUSEEVENTF_MOVE;
                            }
                            send(&input);
                            if !secure && FIRST_MOVE.swap(false, Ordering::SeqCst) {
                                let mut p = POINT { x: 0, y: 0 };
                                if GetCursorPos(&mut p) != 0 {
                                    journal!(
                                        "injected move to ({ix}, {iy}); cursor landed at ({}, {})",
                                        p.x,
                                        p.y
                                    );
                                } else {
                                    journal!("injected move to ({ix}, {iy}); GetCursorPos failed");
                                }
                            }
                            return;
                        }
                        Injected::Button { button, down } => {
                            let (flags, data) = match (button, down) {
                                (1, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                                (1, false) => (MOUSEEVENTF_LEFTUP, 0),
                                (2, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                                (2, false) => (MOUSEEVENTF_RIGHTUP, 0),
                                (3, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                                (3, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                                (4 | 5, true) => (MOUSEEVENTF_XDOWN, button as u32 - 3),
                                (4 | 5, false) => (MOUSEEVENTF_XUP, button as u32 - 3),
                                _ => return,
                            };
                            mi.dwFlags = flags;
                            mi.mouseData = data as _;
                            let bit = 1u32 << (button - 1);
                            if down {
                                PRESSED.fetch_or(bit, Ordering::SeqCst);
                            } else {
                                PRESSED.fetch_and(!bit, Ordering::SeqCst);
                            }
                        }
                        Injected::Wheel { dx, dy } => {
                            // one axis per INPUT
                            if dx != 0 {
                                mi.dwFlags = MOUSEEVENTF_HWHEEL;
                                mi.mouseData = dx as _;
                                send(&input);
                            }
                            if dy == 0 {
                                return;
                            }
                            let mi = &mut input.Anonymous.mi;
                            mi.dwFlags = MOUSEEVENTF_WHEEL;
                            mi.mouseData = dy as _;
                        }
                        Injected::Key { .. } | Injected::Text { .. } => unreachable!(),
                    }
                }
            }
            send(&input);
        }
    }

    fn show_cursor(&self, on: bool) {
        if on {
            FIRST_MOVE.store(true, Ordering::SeqCst);
            // the driver needs to see where it points: an idle hide ends here
            if IDLE_HIDDEN.swap(false, Ordering::SeqCst) {
                show_cursors();
            }
        }
        let mut saved = MOUSE_KEYS.lock().unwrap();
        let set = |mk: &mut MOUSEKEYS| unsafe {
            SystemParametersInfoW(
                SPI_SETMOUSEKEYS,
                mk.cbSize,
                (mk as *mut MOUSEKEYS).cast(),
                SPIF_SENDCHANGE,
            )
        };
        if !on {
            if let Some(mut old) = saved.take() {
                set(&mut old);
                journal!("MouseKeys restored");
            }
            return;
        }
        if saved.is_some() || unsafe { GetSystemMetrics(SM_MOUSEPRESENT) } != 0 {
            return;
        }
        let mut old = MOUSEKEYS {
            cbSize: size_of::<MOUSEKEYS>() as u32,
            ..Default::default()
        };
        if unsafe {
            SystemParametersInfoW(
                SPI_GETMOUSEKEYS,
                old.cbSize,
                (&mut old as *mut MOUSEKEYS).cast(),
                0,
            )
        } == 0
        {
            return;
        }
        // MouseKeys on = Windows counts a pointer and draws the cursor (as Synergy/Input Leap do); not saved to the
        // profile, so a crash leaves it on only until sign-out. Injected numpad keys don't drive it (checked).
        set(&mut MOUSEKEYS {
            dwFlags: MKF_AVAILABLE | MKF_MOUSEKEYSON,
            ..old
        });
        *saved = Some(old);
        journal!("no mouse attached: MouseKeys forced on so Windows draws the cursor");
    }

    fn lock_key_down(&self) -> bool {
        unsafe { GetAsyncKeyState(VK_SCROLL as i32) < 0 }
    }
}

/// MouseKeys as it was before a driven session forced it on (no mouse attached); `None` = untouched.
static MOUSE_KEYS: Mutex<Option<MOUSEKEYS>> = Mutex::new(None);

/// Every system cursor (OCR_NORMAL … OCR_PERSON) swapped for a blank one.
fn hide_cursors() {
    const OCR: [u32; 16] = [
        32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650,
        32651, 32671, 32672,
    ];
    let (and, xor) = ([0xFFu8; 128], [0u8; 128]); // 32×32: AND 1 + XOR 0 = screen untouched
    unsafe {
        let module = GetModuleHandleW(null());
        for id in OCR {
            let blank = CreateCursor(
                module,
                0,
                0,
                32,
                32,
                and.as_ptr().cast(),
                xor.as_ptr().cast(),
            );
            if !blank.is_null() {
                SetSystemCursor(blank, id); // takes ownership of `blank`
            }
        }
    }
}

/// The user's own cursors, reloaded from their settings.
fn show_cursors() {
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), 0);
    }
}

/// The driver took its pointer back: blank this computer's cursor so a leftover arrow does not sit on a
/// screen nobody here is using. `show_idle_cursor_if_moved` (or the next session) draws it again.
static IDLE_HIDDEN: AtomicBool = AtomicBool::new(false);
static IDLE_AT: Mutex<(i32, i32)> = Mutex::new((0, 0));

/// Control left this computer (the way back): hide the cursor it leaves behind at the edge.
pub fn hide_idle_cursor() {
    // a native drag here means this user is dropping a file right now: the cursor is in use, and the drag
    // thread restores the scheme when it ends anyway
    if DRAG_THREAD.load(Ordering::SeqCst) != 0 {
        return;
    }
    if let Ok(mut at) = IDLE_AT.lock() {
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } != 0 {
            *at = (p.x, p.y);
        }
    }
    IDLE_HIDDEN.store(true, Ordering::SeqCst);
    hide_cursors();
}

/// Its own mouse moved while no one drives it: the user is here, so draw the cursor again.
pub fn show_idle_cursor_if_moved() {
    if !IDLE_HIDDEN.load(Ordering::SeqCst) {
        return;
    }
    let mut p = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return;
    }
    let at = IDLE_AT.lock().map(|at| *at).unwrap_or((p.x, p.y));
    if (p.x, p.y) != at {
        show_cursors();
        IDLE_HIDDEN.store(false, Ordering::SeqCst);
    }
}

/// Lifts the mouse buttons this process pressed and never saw released. It must not lift anything else: an
/// up injected for a button nobody pressed still reaches the window under the cursor, and a right one opens
/// a context menu. `GetAsyncKeyState` filters presses that never reached this desktop (lock-screen helper).
fn release_buttons() {
    const LIFT: [(u8, i32, u32, u32); 5] = [
        (1, VK_LBUTTON as i32, MOUSEEVENTF_LEFTUP, 0),
        (2, VK_RBUTTON as i32, MOUSEEVENTF_RIGHTUP, 0),
        (3, VK_MBUTTON as i32, MOUSEEVENTF_MIDDLEUP, 0),
        (4, VK_XBUTTON1 as i32, MOUSEEVENTF_XUP, 1),
        (5, VK_XBUTTON2 as i32, MOUSEEVENTF_XUP, 2),
    ];
    let pressed = PRESSED.swap(0, Ordering::SeqCst);
    unsafe {
        for (button, vk, flags, data) in LIFT {
            if pressed & (1 << (button - 1)) == 0 || GetAsyncKeyState(vk) >= 0 {
                continue;
            }
            let mut input: INPUT = zeroed();
            input.r#type = INPUT_MOUSE;
            input.Anonymous.mi.dwFlags = flags;
            input.Anonymous.mi.mouseData = data as _;
            input.Anonymous.mi.dwExtraInfo = TAG;
            SendInput(1, &input, size_of::<INPUT>() as i32);
        }
    }
}

/// Thread running a Windows virtual drag right now (`0`: none). A stuck OLE drag lives on its own thread;
/// on session end it is posted WM_QUIT so it cannot keep input or the cursor after the session is gone.
static DRAG_THREAD: AtomicU32 = AtomicU32::new(0);

/// The drag thread registers itself.
pub fn drag_started() {
    DRAG_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
}

/// The drag thread is done; a later session end must not post to a recycled thread id.
pub fn drag_finished() {
    DRAG_THREAD.store(0, Ordering::SeqCst);
}

/// Session over: lift any button a carried drag left down, give the cursor back and, after a short grace so a
/// pending drop can finish, wake a still running OLE drag out of its modal loop (it cancels itself through its
/// IDropSource).
pub fn end_session_drag_cleanup() {
    release_buttons();
    // a cursor hidden on purpose when the pointer went home stays hidden until its own mouse moves
    if !IDLE_HIDDEN.load(Ordering::SeqCst) {
        show_cursors();
    }
    let tid = DRAG_THREAD.load(Ordering::SeqCst);
    if tid == 0 {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if DRAG_THREAD.load(Ordering::SeqCst) == tid {
            unsafe {
                PostThreadMessageW(tid, WM_QUIT, 0, 0);
            }
        }
    });
}

/// Last resort (hang watchdog): restore the cursor scheme and lift every mouse button a hung session may
/// have left down, whether or not a drag is still registered.
pub fn emergency_restore() {
    release_buttons();
    show_cursors();
}

/// Opts out of Windows 11's automatic throttling of minimized/hidden apps (low QoS, timer resolution ignored).
pub fn keep_running() {
    use windows_sys::Win32::System::Threading::*;
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0, // controlled and off = never throttled
    };
    // SAFETY: a valid struct of the documented size for ProcessPowerThrottling on our own process
    let ok = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == 0 {
        journal!("power throttling opt-out failed"); // Windows before 10 1709: nothing to opt out of
    }
}

static SYSTEM_ASLEEP: AtomicBool = AtomicBool::new(false);
static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
static POWER_CALLBACK: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// True while Windows is suspended (including Modern Standby) or the console display is off.
pub fn asleep() -> bool {
    SYSTEM_ASLEEP.load(Ordering::SeqCst) || DISPLAY_OFF.load(Ordering::SeqCst)
}

unsafe extern "system" fn power_callback(
    _context: *const core::ffi::c_void,
    event_type: u32,
    setting: *const core::ffi::c_void,
) -> u32 {
    use windows_sys::Win32::{
        System::Power::POWERBROADCAST_SETTING,
        UI::WindowsAndMessaging::{PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE},
    };
    let changed = match event_type {
        PBT_APMSUSPEND => !SYSTEM_ASLEEP.swap(true, Ordering::SeqCst),
        // PBT_APMRESUMEAUTOMATIC also fires for unattended wakes with the screen still off;
        // wait for user resume or display-on before clearing sleep.
        PBT_APMRESUMESUSPEND => SYSTEM_ASLEEP.swap(false, Ordering::SeqCst),
        PBT_POWERSETTINGCHANGE if !setting.is_null() => {
            let ps = &*(setting as *const POWERBROADCAST_SETTING);
            if ps.DataLength >= 4 {
                let state = std::ptr::read_unaligned(ps.Data.as_ptr().cast::<u32>());
                let off = state == 0;
                let flipped = DISPLAY_OFF.swap(off, Ordering::SeqCst) != off;
                // A live display (1 = on, 2 = dimmed) proves the system is awake.
                let woke = !off && SYSTEM_ASLEEP.swap(false, Ordering::SeqCst);
                flipped || woke
            } else {
                false
            }
        }
        _ => false,
    };
    if changed {
        if let Some(&cb) = POWER_CALLBACK.get() {
            cb();
        }
    }
    0
}

pub fn watch_power(on_change: fn()) {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    let _ = POWER_CALLBACK.set(on_change);
    INSTALLED.call_once(|| {
        use windows_sys::Win32::{
            System::{
                Power::{
                    PowerRegisterSuspendResumeNotification, PowerSettingRegisterNotification,
                    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
                },
                SystemServices::GUID_CONSOLE_DISPLAY_STATE,
            },
            UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK,
        };
        // Leak params so the callback descriptor stays valid for the process lifetime.
        let params = Box::into_raw(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(power_callback),
            Context: null_mut(),
        }));
        let mut suspend_handle = null_mut();
        let mut display_handle = null_mut();
        unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                params.cast(),
                &mut suspend_handle,
            );
            PowerSettingRegisterNotification(
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_CALLBACK,
                params.cast(),
                &mut display_handle,
            );
        }
    });
}

/// Password managers (KeePass, 1Password, Bitwarden…) tag secrets with these formats.
pub fn clipboard_concealed() -> bool {
    use windows_sys::Win32::System::DataExchange::{
        IsClipboardFormatAvailable, RegisterClipboardFormatW,
    };
    [
        "ExcludeClipboardContentFromMonitorProcessing",
        "Clipboard Viewer Ignore",
    ]
    .iter()
    .any(|name| {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(wide.as_ptr())) != 0 }
    })
}

fn hiword(v: u32) -> i32 {
    (v >> 16) as u16 as i16 as i32
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(l as *const MSLLHOOKSTRUCT);
        if info.dwExtraInfo != TAG {
            if let Some(c) = CAPTURE.lock().unwrap().as_mut() {
                let data = info.mouseData;
                let event = match w as u32 {
                    WM_MOUSEMOVE => {
                        let (dx, dy) = (info.pt.x - c.park.x, info.pt.y - c.park.y);
                        (dx != 0 || dy != 0).then_some(InputEvent::Move { dx, dy })
                    }
                    WM_LBUTTONDOWN => Some(InputEvent::Button {
                        button: 1,
                        down: true,
                    }),
                    WM_LBUTTONUP => Some(InputEvent::Button {
                        button: 1,
                        down: false,
                    }),
                    WM_RBUTTONDOWN => Some(InputEvent::Button {
                        button: 2,
                        down: true,
                    }),
                    WM_RBUTTONUP => Some(InputEvent::Button {
                        button: 2,
                        down: false,
                    }),
                    WM_MBUTTONDOWN => Some(InputEvent::Button {
                        button: 3,
                        down: true,
                    }),
                    WM_MBUTTONUP => Some(InputEvent::Button {
                        button: 3,
                        down: false,
                    }),
                    WM_XBUTTONDOWN => Some(InputEvent::Button {
                        button: 3 + hiword(data) as u8,
                        down: true,
                    }),
                    WM_XBUTTONUP => Some(InputEvent::Button {
                        button: 3 + hiword(data) as u8,
                        down: false,
                    }),
                    WM_MOUSEWHEEL => Some(InputEvent::Wheel {
                        dx: 0,
                        dy: hiword(data),
                    }),
                    WM_MOUSEHWHEEL => Some(InputEvent::Wheel {
                        dx: hiword(data),
                        dy: 0,
                    }),
                    _ => None,
                };
                if let Some(e) = event {
                    let _ = c.out.send(Captured::Input(e));
                }
                return 1; // swallow: the cursor stays parked, local apps see nothing
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

/// Keys this machine currently sees as held (mouse buttons, VK 1-6, excluded).
fn keys_down() -> [bool; 256] {
    let mut down = [false; 256];
    for (vk, slot) in down.iter_mut().enumerate().skip(8) {
        *slot = unsafe { GetAsyncKeyState(vk as i32) } < 0;
    }
    down
}

unsafe extern "system" fn key_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let info = &*(l as *const KBDLLHOOKSTRUCT);
        if info.dwExtraInfo != TAG {
            if let Some(c) = CAPTURE.lock().unwrap().as_mut() {
                let down = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let scan = (info.scanCode as u16 & 0xFF)
                    | if info.flags & LLKHF_EXTENDED != 0 {
                        0xE000
                    } else {
                        0
                    };
                match scan {
                    0x1D | 0xE01D => c.ctrl = down,
                    0x38 | 0xE038 => c.alt = down,
                    _ => {}
                }
                let msg = if down && scan == 0x01 && c.ctrl && c.alt {
                    Captured::Escape
                } else {
                    Captured::Input(InputEvent::Key { scan, down })
                };
                let _ = c.out.send(msg);
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, w, l)
}

/// What a key-down types with the foreground app's keyboard layout (`kvm::Tune::typed`; `alt` = AltGr).
/// A dead key is kept here and pressed again right before the next key, in the same call, so the two
/// compose whichever thread asks: ToUnicodeEx's dead-key state lives in the OS, not with us.
pub fn key_text(scan: u16, shift: bool, alt: bool, caps: bool) -> Typed {
    static DEAD: Mutex<Option<(u32, u32, [u8; 256])>> = Mutex::new(None);
    unsafe {
        let hkl = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), null_mut()));
        let vk = MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK_EX, hkl);
        if vk == 0 {
            return Typed::Key;
        }
        let mut state = [0u8; 256];
        for (on, key, bit) in [
            (shift, VK_SHIFT, 0x80),
            (alt, VK_CONTROL, 0x80),
            (alt, VK_MENU, 0x80),
            (caps, VK_CAPITAL, 1),
        ] {
            if on {
                state[key as usize] = bit;
            }
        }
        let (sc, mut buf) = ((scan & 0xFF) as u32, [0u16; 8]);
        let mut dead = DEAD.lock().unwrap();
        let n = match dead.take() {
            Some(d) => {
                ToUnicodeEx(d.0, d.1, d.2.as_ptr(), buf.as_mut_ptr(), 8, 0, hkl);
                let n = ToUnicodeEx(vk, sc, state.as_ptr(), buf.as_mut_ptr(), 8, 0, hkl);
                if n <= 0 {
                    // whatever is still pending in the OS goes out with a space, unused
                    ToUnicodeEx(
                        VK_SPACE as u32,
                        0x39,
                        [0u8; 256].as_ptr(),
                        [0u16; 8].as_mut_ptr(),
                        8,
                        0,
                        hkl,
                    );
                    if n == 0 {
                        *dead = Some(d); // not a character: the dead key still waits for one
                    }
                }
                n
            }
            None => ToUnicodeEx(vk, sc, state.as_ptr(), buf.as_mut_ptr(), 8, 4, hkl), // 4: OS dead-key state untouched
        };
        if n < 0 {
            *dead = Some((vk, sc, state));
            return Typed::Nothing;
        }
        let text = String::from_utf16_lossy(&buf[..n as usize]);
        if text.is_empty() || text.chars().any(char::is_control) {
            return Typed::Key; // Enter, Tab, Backspace, Esc are control characters
        }
        Typed::Text(text)
    }
}

/// Run a PowerShell snippet without a console window, off the UI thread.
fn run_powershell(script: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// This exe's inbound firewall rules: `blocked` (any Block rule), `allowed` (an Allow on every
/// profile) or `none` (no rule for this exe yet). Synchronous: call off the UI thread.
pub fn firewall_status() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // the firewall COM API: Get-NetFirewall* takes ~8 s
    let script = format!(
        "$r = @((New-Object -ComObject HNetCfg.FwPolicy2).Rules | ? {{ $_.ApplicationName -eq '{}' -and $_.Direction -eq 1 -and $_.Enabled }}); \
         if ($r | ? Action -eq 0) {{ 'blocked' }} elseif ($r | ? {{ $_.Action -eq 1 -and ($_.Profiles -band 7) -eq 7 }}) {{ 'allowed' }} else {{ 'none' }}",
        exe.display().to_string().replace('\'', "''")
    );
    run_powershell(&script)
}

/// Windows' microphone privacy setting for this exe: the per-app ConsentStore entry wins over the
/// global desktop-apps value. `Unknown` when neither key exists (no reliable answer yet).
pub fn microphone_status() -> super::permissions::PermissionStatus {
    use super::permissions::PermissionStatus;
    let Ok(exe) = std::env::current_exe() else {
        return PermissionStatus::Unknown;
    };
    let exe = exe.display().to_string().replace('\'', "''");
    let script = format!(
        "$k='HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone'; \
         $app=$k+'\\NonPackaged\\'+('{exe}' -replace '\\\\','#'); \
         $v=(Get-ItemProperty -Path $app -Name Value -EA SilentlyContinue).Value; \
         if(-not $v){{$v=(Get-ItemProperty -Path $k -Name Value -EA SilentlyContinue).Value}}; \
         if($v -eq 'Deny'){{'denied'}} elseif($v -eq 'Allow'){{'allowed'}} else {{'unknown'}}"
    );
    match run_powershell(&script).ok().as_deref() {
        Some("allowed") => PermissionStatus::Granted,
        Some("denied") => PermissionStatus::Missing,
        _ => PermissionStatus::Unknown,
    }
}

/// Saved default render endpoint muted while sharing sound on Windows (`None` when the user already
/// had the endpoint muted, so restoring leaves it muted).
pub(crate) struct OutputMute {
    device_id: Option<Vec<u16>>,
}

/// Run a COM closure on a short dedicated MTA thread so COM never touches tokio worker threads or
/// collides with cpal's STA apartment.
fn run_with_com<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    std::thread::spawn(move || {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let result = f();
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        result
    })
    .join()
    .map_err(|_| "Windows audio COM thread panicked".to_string())?
}

/// Mutes Windows' default render endpoint while WASAPI loopback streams sound to paired device(s).
/// Loopback captures the audio engine mix upstream of hardware endpoint mute; if the endpoint was
/// already muted, we leave it alone and record nothing to unmute.
// ponytail: `IAudioEndpointVolume::SetMute` is the standard Windows endpoint mute (same as
// Sunshine/Steam Remote Play). Rare drivers that zero the loopback mix when muted would need
// per-session/process-loopback capture instead of cpal's render loopback.
pub(crate) fn mute_local_output() -> Result<OutputMute, String> {
    use windows::Win32::{
        Media::Audio::{
            eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
            MMDeviceEnumerator,
        },
        System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL},
    };
    run_with_com(|| unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("GetDefaultAudioEndpoint: {e}"))?;
        let volume: IAudioEndpointVolume = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IAudioEndpointVolume: {e}"))?;
        if volume
            .GetMute()
            .map_err(|e| format!("GetMute: {e}"))?
            .as_bool()
        {
            return Ok(OutputMute { device_id: None });
        }
        let id = device.GetId().ok().map(|pwstr| {
            let slice = pwstr.as_wide();
            let mut buf = Vec::with_capacity(slice.len() + 1);
            buf.extend_from_slice(slice);
            buf.push(0);
            CoTaskMemFree(Some(pwstr.0.cast()));
            buf
        });
        volume
            .SetMute(true, null())
            .map_err(|e| format!("SetMute(true): {e}"))?;
        Ok(OutputMute {
            device_id: Some(id.unwrap_or_default()),
        })
    })
}

pub(crate) fn restore_local_output(saved: OutputMute) -> Result<(), String> {
    use windows::{
        core::PCWSTR,
        Win32::{
            Media::Audio::{
                eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
                MMDeviceEnumerator,
            },
            System::Com::{CoCreateInstance, CLSCTX_ALL},
        },
    };
    let Some(id) = saved.device_id else {
        return Ok(());
    };
    run_with_com(move || unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("MMDeviceEnumerator: {e}"))?;
        let device = if !id.is_empty() {
            enumerator.GetDevice(PCWSTR(id.as_ptr())).ok()
        } else {
            None
        };
        let device = match device {
            Some(d) => d,
            None => enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("GetDefaultAudioEndpoint: {e}"))?,
        };
        let volume: IAudioEndpointVolume = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IAudioEndpointVolume: {e}"))?;
        volume
            .SetMute(false, null())
            .map_err(|e| format!("SetMute(false): {e}"))
    })
}
