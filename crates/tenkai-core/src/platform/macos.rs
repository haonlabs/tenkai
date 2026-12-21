// Modified for Tenkai (2026): rebrand, plus the Retina right-edge and slow-trackpad fixes (PRs #3 and #4 by albarmuzaqi), fine-grained trackpad scroll capture, and pixel-unit smooth scroll injection.
use super::{
    Captured, CursorSample, Gesture, Injected, InputEvent, OverlayWindow, SpatialPlatformEngine,
    Typed,
};
use objc2_app_kit::{NSColor, NSMainMenuWindowLevel, NSView, NSWindowCollectionBehavior};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
        Mutex, Once,
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

type Ref = *mut c_void;
type TapCallback = unsafe extern "C" fn(proxy: Ref, ty: u32, event: Ref, info: Ref) -> Ref;

const COMBINED_SESSION_STATE: i32 = 0; // kCGEventSourceStateCombinedSessionState
const MOUSE_BUTTON_LEFT: u32 = 0; // kCGMouseButtonLeft

// CGEventType
const LEFT_DOWN: u32 = 1;
const LEFT_UP: u32 = 2;
const RIGHT_DOWN: u32 = 3;
const RIGHT_UP: u32 = 4;
const MOVED: u32 = 5;
const LEFT_DRAGGED: u32 = 6;
const RIGHT_DRAGGED: u32 = 7;
const KEY_DOWN: u32 = 10;
const KEY_UP: u32 = 11;
const FLAGS_CHANGED: u32 = 12;
const SCROLL: u32 = 22;
const OTHER_DOWN: u32 = 25;
const OTHER_UP: u32 = 26;
const OTHER_DRAGGED: u32 = 27;
// undocumented: trackpad gestures, the Dock's Spaces/Mission Control swipes, and fluid swipes (NSEventTypeSwipe)
const GESTURE: u32 = 29;
const DOCK_CONTROL: u32 = 30;
const FLUID_TOUCH_GESTURE: u32 = 31;
const TAP_DISABLED_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_USER: u32 = 0xFFFF_FFFF;

// CGEventField
const BUTTON_NUMBER: u32 = 3;
const DELTA_X: u32 = 4;
const DELTA_Y: u32 = 5;
const KEYCODE: u32 = 9;
const SCROLL_AXIS1: u32 = 11;
const SCROLL_AXIS2: u32 = 12;
const FIXED_SCROLL_AXIS1: u32 = 93;
const FIXED_SCROLL_AXIS2: u32 = 94;
// undocumented gesture fields (as used by open-source gesture tools)
const GESTURE_HID_TYPE: u32 = 110;
const GESTURE_ZOOM: u32 = 113;
const SWIPE_MOTION: u32 = 123;
const SWIPE_PROGRESS: u32 = 124;
const GESTURE_PHASE: u32 = 132;
const HID_ZOOM: i64 = 8;
const HID_NAVIGATION_SWIPE: i64 = 16;
const HID_DOCK_SWIPE: i64 = 23;
const HID_FLUID_TOUCH_GESTURE: i64 = 27;
const MOTION_HORIZONTAL: i64 = 1;
const PHASE_BEGAN: i64 = 1;
const PHASE_ENDED: i64 = 4;
const PHASE_CANCELLED: i64 = 8;
/// A horizontal 2-finger swipe must travel this fraction of the trackpad (normalized x is 0..1)
/// so short horizontal scroll adjustments don't trigger browser navigation.
/// `ponytail:` heuristic (~2 lines); tune on a real Mac if swipes feel too stiff or trigger on scrolls.
const MT_SWIPE_TRAVEL: f64 = 0.16;
/// Horizontal travel must clearly dominate vertical excursion, so vertical/diagonal scrolls stay scrolls.
const MT_HORIZONTAL_RATIO: f64 = 2.0;
/// One gesture can arrive both as a CGEvent and from raw trackpad contacts; ignore the duplicate.
const HISTORY_COOLDOWN: Duration = Duration::from_millis(350);

// CGEventFlags
const FLAG_CAPS: u64 = 0x1_0000;
const FLAG_SHIFT: u64 = 0x2_0000;
const FLAG_CONTROL: u64 = 0x4_0000;
const FLAG_ALT: u64 = 0x8_0000;
const FLAG_COMMAND: u64 = 0x10_0000;

const SESSION_TAP: u32 = 1; // kCGSessionEventTap
const HID_TAP: u32 = 0; // kCGHIDEventTap
const HEAD_INSERT: u32 = 0;
const TAP_DEFAULT: u32 = 0; // active tap: may swallow events
const SCROLL_UNIT_PIXEL: u32 = 0; // kCGScrollEventUnitPixel
const SCROLL_CONTINUOUS: u32 = 88; // kCGScrollWheelEventIsContinuous
const SCROLL_MOMENTUM_PHASE: u32 = 123; // kCGScrollWheelEventMomentumPhase
/// px one wheel notch (120 wire units) scrolls on this side.
/// `ponytail:` a guess (~2 lines); tune on a real Mac if scrolling feels too slow or fast.
const PX_PER_NOTCH: f64 = 40.0;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const c_void) -> Ref;
    fn CGEventGetLocation(event: Ref) -> CGPoint;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGGetDisplaysWithPoint(point: CGPoint, max: u32, displays: *mut u32, count: *mut u32)
        -> i32;
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayCopyDisplayMode(display: u32) -> Ref;
    fn CGDisplayModeGetPixelWidth(mode: Ref) -> usize;
    fn CGDisplayModeRelease(mode: Ref);
    fn CGMainDisplayID() -> u32;
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        mask: u64,
        callback: TapCallback,
        info: Ref,
    ) -> Ref;
    fn CGEventTapEnable(tap: Ref, enable: bool);
    fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
    fn CGEventGetDoubleValueField(event: Ref, field: u32) -> f64;
    fn CGEventGetFlags(event: Ref) -> u64;
    fn CGEventSetFlags(event: Ref, flags: u64);
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    fn CGWarpMouseCursorPosition(p: CGPoint) -> i32;
    fn CGEventCreateMouseEvent(source: *const c_void, ty: u32, p: CGPoint, button: u32) -> Ref;
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> Ref;
    fn CGEventKeyboardSetUnicodeString(event: Ref, len: usize, chars: *const u16);
    fn CGEventCreateScrollWheelEvent(
        source: *const c_void,
        units: u32,
        count: u32,
        wheel1: i32,
        ...
    ) -> Ref;
    fn CGEventSetIntegerValueField(event: Ref, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: Ref);
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGDisplayHideCursor(display: u32) -> i32;
    fn CGDisplayShowCursor(display: u32) -> i32;
    fn CGCursorIsVisible() -> bool;
    // private, as Synergy/Barrier use them: hiding the cursor otherwise needs Tenkai to be the active app
    fn _CGSDefaultConnection() -> i32;
    fn CGSSetConnectionProperty(
        cid: i32,
        target: i32,
        key: *const c_void,
        value: *const c_void,
    ) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFArrayGetCount(arr: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(arr: *const c_void, idx: isize) -> *const c_void;
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        s: *const std::ffi::c_char,
        encoding: u32,
    ) -> Ref;
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: Ref, order: isize) -> Ref;
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopAddSource(rl: Ref, source: Ref, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRunLoopStop(rl: Ref);
    static kCFRunLoopCommonModes: *const c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        n: isize,
        key_cb: *const c_void,
        value_cb: *const c_void,
    ) -> Ref;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
}
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: *const c_void;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    fn AXIsProcessTrusted() -> bool;
}
#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    /// `AVMediaTypeAudio` (an `NSString * const`).
    static AVMediaTypeAudio: *const objc2::runtime::AnyObject;
}
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> Ref;
    fn TISGetInputSourceProperty(source: Ref, key: *const c_void) -> *const c_void;
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        max: usize,
        len: *mut usize,
        chars: *mut u16,
    ) -> i32;
}
// libdispatch (libSystem): the text input APIs must run on the main thread (macOS 14 asserts it)
extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_sync_f(
        queue: *const c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
}
// MultitouchSupport is a private framework, loaded with dlopen so a missing or changed symbol only disables
// its extra finger-count signal rather than failing launch.
extern "C" {
    fn dlopen(path: *const std::ffi::c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}

/// Main (event tap) and Client (CGEventPost, silently dropped otherwise) both need Accessibility.
/// Untrusted → macOS adds Tenkai to the list and shows its "open System Settings" prompt.
fn ask_accessibility() {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let opts = CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        AXIsProcessTrustedWithOptions(opts);
        CFRelease(opts);
    }
}

/// (set-1 scancode, macOS virtual keycode). Positional, so layouts behave like a physical keyboard.
const KEYMAP: &[(u16, u16)] = &[
    (0x1E, 0x00),
    (0x1F, 0x01),
    (0x20, 0x02),
    (0x21, 0x03),
    (0x23, 0x04),
    (0x22, 0x05),
    (0x2C, 0x06),
    (0x2D, 0x07),
    (0x2E, 0x08),
    (0x2F, 0x09),
    (0x56, 0x0A),
    (0x30, 0x0B),
    (0x10, 0x0C),
    (0x11, 0x0D),
    (0x12, 0x0E),
    (0x13, 0x0F),
    (0x15, 0x10),
    (0x14, 0x11),
    (0x02, 0x12),
    (0x03, 0x13),
    (0x04, 0x14),
    (0x05, 0x15),
    (0x07, 0x16),
    (0x06, 0x17),
    (0x0D, 0x18),
    (0x0A, 0x19),
    (0x08, 0x1A),
    (0x0C, 0x1B),
    (0x09, 0x1C),
    (0x0B, 0x1D),
    (0x1B, 0x1E),
    (0x18, 0x1F),
    (0x16, 0x20),
    (0x1A, 0x21),
    (0x17, 0x22),
    (0x19, 0x23),
    (0x1C, 0x24),
    (0x26, 0x25),
    (0x24, 0x26),
    (0x28, 0x27),
    (0x25, 0x28),
    (0x27, 0x29),
    (0x2B, 0x2A),
    (0x33, 0x2B),
    (0x35, 0x2C),
    (0x31, 0x2D),
    (0x32, 0x2E),
    (0x34, 0x2F),
    (0x0F, 0x30),
    (0x39, 0x31),
    (0x29, 0x32),
    (0x0E, 0x33),
    (0x01, 0x35),
    // modifiers: Win/Cmd, Shift, Caps, Alt/Option, Ctrl
    (0xE05C, 0x36),
    (0xE05B, 0x37),
    (0x2A, 0x38),
    (0x3A, 0x39),
    (0x38, 0x3A),
    (0x1D, 0x3B),
    (0x36, 0x3C),
    (0xE038, 0x3D),
    (0xE01D, 0x3E),
    // F1..F12
    (0x3B, 0x7A),
    (0x3C, 0x78),
    (0x3D, 0x63),
    (0x3E, 0x76),
    (0x3F, 0x60),
    (0x40, 0x61),
    (0x41, 0x62),
    (0x42, 0x64),
    (0x43, 0x65),
    (0x44, 0x6D),
    (0x57, 0x67),
    (0x58, 0x6F),
    // navigation
    (0xE052, 0x72),
    (0xE047, 0x73),
    (0xE049, 0x74),
    (0xE053, 0x75),
    (0xE04F, 0x77),
    (0xE051, 0x79),
    (0xE04B, 0x7B),
    (0xE04D, 0x7C),
    (0xE050, 0x7D),
    (0xE048, 0x7E),
    // keypad
    (0x52, 0x52),
    (0x4F, 0x53),
    (0x50, 0x54),
    (0x51, 0x55),
    (0x4B, 0x56),
    (0x4C, 0x57),
    (0x4D, 0x58),
    (0x47, 0x59),
    (0x48, 0x5B),
    (0x49, 0x5C),
    (0x53, 0x41),
    (0x37, 0x43),
    (0x4E, 0x45),
    (0x4A, 0x4E),
    (0xE035, 0x4B),
    (0xE01C, 0x4C),
    (0x45, 0x47),
    // a Mac has no Scroll Lock: F14 is the cursor-lock key
    (super::LOCK_SCAN, 0x6B),
];

fn mac_key(scan: u16) -> Option<u16> {
    KEYMAP.iter().find(|(s, _)| *s == scan).map(|(_, m)| *m)
}
fn scan_of(mac: u16) -> Option<u16> {
    KEYMAP.iter().find(|(_, m)| *m == mac).map(|(s, _)| *s)
}
fn modifier_flag(mac: u16) -> Option<u64> {
    Some(match mac {
        0x36 | 0x37 => FLAG_COMMAND,
        0x38 | 0x3C => FLAG_SHIFT,
        0x39 => FLAG_CAPS,
        0x3A | 0x3D => FLAG_ALT,
        0x3B | 0x3E => FLAG_CONTROL,
        _ => return None,
    })
}

struct Capture {
    out: UnboundedSender<Captured>,
}
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
static TAP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static RUN_LOOP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
/// Our share of CoreGraphics' per-display hide count. `want` is the shared state (capture parked the cursor),
/// `owned` how many hides we still have to give back. One show per hide, never more: an extra show drives the
/// count negative, and then the *next* session's single hide does nothing — the Mac cursor shows up again on a
/// Mac that is already driving another machine (two cursors).
#[derive(Default)]
struct Hides {
    want: bool,
    owned: u32,
}

impl Hides {
    /// Hide only when CoreGraphics still draws it: hiding an already hidden cursor stacks a count we cannot see.
    fn hide(&mut self, visible: bool) -> bool {
        if !visible {
            return false;
        }
        self.owned = self.owned.saturating_add(1);
        true
    }
    /// Start capture: idempotent. A second start must not hide twice.
    fn want_hidden(&mut self, visible: bool) -> bool {
        if self.want {
            return false;
        }
        self.want = true;
        self.hide(visible)
    }
    /// Something drew the cursor again while we are still driving.
    fn reassert(&mut self, visible: bool) -> bool {
        self.want && self.hide(visible)
    }
    /// Give back what we hid: show once, then re-check, so we stop the moment it is drawn again. Showing `owned`
    /// times blind would overshoot whenever the system already spent one of our hides (a negative count makes the
    /// next session's single hide a no-op). Returns how many shows were issued.
    fn want_visible(&mut self, mut visible: impl FnMut() -> bool, mut show: impl FnMut()) -> u32 {
        self.want = false;
        let mut left = std::mem::take(&mut self.owned);
        let mut n = 0;
        while left > 0 && !visible() {
            show();
            left -= 1;
            n += 1;
        }
        n
    }
}

static HIDES: Mutex<Hides> = Mutex::new(Hides {
    want: false,
    owned: 0,
});
/// Throttles the re-assert to a few times a second, not once per mouse event.
static REHIDE: Mutex<Option<Instant>> = Mutex::new(None);

/// `SetsCursorInBackground`. Without it macOS draws the cursor again the moment another app or the system shows
/// one (app switch, Dock, notification, Mission Control), so a background app's hide is undone. Synergy/Barrier
/// set the same private connection property; it is per connection, hence the main thread at startup and again
/// from whichever thread hides.
fn allow_background_hide() {
    unsafe {
        let key =
            CFStringCreateWithCString(null(), c"SetsCursorInBackground".as_ptr(), 0x0800_0100);
        if key.is_null() {
            return;
        }
        let cid = _CGSDefaultConnection();
        CGSSetConnectionProperty(cid, cid, key, kCFBooleanTrue);
        CFRelease(key);
    }
}

fn hide_now() {
    allow_background_hide();
    unsafe { CGDisplayHideCursor(CGMainDisplayID()) };
}

fn set_cursor_hidden(hide: bool) {
    let mut st = HIDES.lock().unwrap();
    if hide {
        if st.want_hidden(cursor_visible()) {
            hide_now();
        }
    } else {
        st.want_visible(cursor_visible, || unsafe {
            CGDisplayShowCursor(CGMainDisplayID());
        });
    }
}

/// Is the cursor hidden by us (capture parked it), rather than by the app in front (a video, a game)?
pub fn cursor_hidden() -> bool {
    HIDES.lock().unwrap().want
}

/// Is CoreGraphics drawing the cursor right now?
pub fn cursor_visible() -> bool {
    unsafe { CGCursorIsVisible() }
}

/// While a session runs the system or another app can draw the cursor again (app switch, Dock, notification,
/// Mission Control). Put our hide back; throttled, as this is cheap but not free.
fn keep_cursor_hidden() {
    if !cursor_hidden() {
        return; // not driving: the tracker polls this 60x a second
    }
    let now = Instant::now();
    let mut next = REHIDE.lock().unwrap();
    if next.is_some_and(|t| t > now) {
        return;
    }
    *next = Some(now + Duration::from_millis(200));
    drop(next);
    let mut st = HIDES.lock().unwrap();
    if st.reassert(cursor_visible()) {
        hide_now();
    }
}

/// Give the cursor back: exactly the hides we made, and none once CoreGraphics draws it again. `false` means
/// something else still hides it (a video, a game) — not ours to fight.
pub fn ensure_cursor_visible() -> bool {
    set_cursor_hidden(false);
    let until = Instant::now() + Duration::from_millis(500);
    loop {
        if cursor_visible() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Everything `stop_capture` undoes except the warp; idempotent, any thread.
fn release() {
    *CAPTURE.lock().unwrap() = None;
    stop_multitouch();
    *MOTION.lock().unwrap() = (0.0, 0.0);
    *SCROLL_REST.lock().unwrap() = (0.0, 0.0);
    reset_swipe();
    TAP.store(null_mut(), Ordering::SeqCst);
    let rl = RUN_LOOP.swap(null_mut(), Ordering::SeqCst);
    unsafe {
        if !rl.is_null() {
            CFRunLoopStop(rl);
        }
        CGAssociateMouseAndMouseCursorPosition(1);
    }
    // the user must get the cursor back, balanced with the hides capture made
    journal!(
        "capture stopped, cursor visible: {}",
        ensure_cursor_visible()
    );
}

/// Holds off App Nap for Tenkai's lifetime: with every window hidden or minimized macOS would otherwise defer its
/// timers and network (the tracker, discovery, sessions). The display and the system may still sleep when idle.
pub fn keep_running() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
            | NSActivityOptions::LatencyCritical,
        &NSString::from_str("Tenkai shares this Mac's mouse and keyboard"),
    );
    std::mem::forget(token); // ending the activity would let App Nap back in
}

static SYSTEM_ASLEEP: AtomicBool = AtomicBool::new(false);
static DISPLAY_ASLEEP: AtomicBool = AtomicBool::new(false);

fn displays_asleep() -> bool {
    let mut ids = [0u32; 16];
    let mut count = 0u32;
    let err = unsafe { CGGetOnlineDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) };
    if err != 0 {
        return false;
    }
    let online = &ids[..(count as usize).min(ids.len())];
    !online.is_empty()
        && online
            .iter()
            .all(|&id| unsafe { CGDisplayIsAsleep(id) } != 0)
}

/// True while the Mac is sleeping (including Dark Wake / Power Nap) or all displays are asleep.
pub fn asleep() -> bool {
    SYSTEM_ASLEEP.load(Ordering::SeqCst)
        || DISPLAY_ASLEEP.load(Ordering::SeqCst)
        || displays_asleep()
}

pub fn watch_power(on_change: fn()) {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        use block2::RcBlock;
        use objc2_app_kit::{
            NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
            NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
        };
        use objc2_foundation::{NSNotification, NSNotificationName};
        use std::ptr::NonNull;

        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let observe = |name: &'static NSNotificationName, f: fn()| {
            let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                f();
                on_change();
            });
            // SAFETY: the workspace notification center lives for the process; leaking the token
            // keeps the observer registered until exit.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
            std::mem::forget(token);
        };
        // SAFETY: NSWorkspace notification constants are exported by AppKit for the process lifetime.
        unsafe {
            observe(NSWorkspaceWillSleepNotification, || {
                SYSTEM_ASLEEP.store(true, Ordering::SeqCst);
            });
            // Dark Wake / Power Nap does not post DidWake; clearing both flags here falls back to
            // `displays_asleep()` if the display stayed off.
            observe(NSWorkspaceDidWakeNotification, || {
                SYSTEM_ASLEEP.store(false, Ordering::SeqCst);
                DISPLAY_ASLEEP.store(false, Ordering::SeqCst);
            });
            observe(NSWorkspaceScreensDidSleepNotification, || {
                DISPLAY_ASLEEP.store(true, Ordering::SeqCst);
            });
            observe(NSWorkspaceScreensDidWakeNotification, || {
                DISPLAY_ASLEEP.store(false, Ordering::SeqCst);
                SYSTEM_ASLEEP.store(false, Ordering::SeqCst);
            });
        }
    });
}

/// Password managers mark secrets with this (nspasteboard.org convention).
pub fn clipboard_concealed() -> bool {
    let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
    pb.types().is_some_and(|types| {
        types
            .iter()
            .any(|t| t.to_string() == "org.nspasteboard.ConcealedType")
    })
}

/// Receiver-side state CoreGraphics does not track for synthetic events.
struct Injection {
    at: CGPoint,
    buttons: u8, // bit n = button n+1
    flags: u64,
}
static INJECTION: Mutex<Injection> = Mutex::new(Injection {
    at: CGPoint { x: 0.0, y: 0.0 },
    buttons: 0,
    flags: 0,
});

pub struct MacEngine;

/// Does macOS let this process move the pointer and type? Tenkai captures with an active session
/// event tap and injects with CGEventPost: both are covered by Accessibility. It creates no
/// listen-only tap, so it never needs (or appears under) Input Monitoring. The microphone is a
/// separate, optional permission, asked for only when the user shares this Mac's microphone.
pub fn input_access_granted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// The system prompt. When Tenkai is not in the list yet, macOS adds it (off) and shows the
/// "open System Settings" prompt; it never turns the switch on by itself.
pub fn ask_input_access() {
    ask_accessibility();
}

pub const SETTINGS_ACCESSIBILITY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
pub const SETTINGS_LOCAL_NETWORK: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork";
pub const SETTINGS_MICROPHONE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";
/// Verified against the SecurityPrivacyExtension anchors: this pane is "Screen & System Audio
/// Recording" and has the "System Audio Recording Only" list where Tenkai appears.
pub const SETTINGS_SYSTEM_AUDIO: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture";

/// Opens System Settings → Privacy & Security → Accessibility, where the switch is.
pub fn open_input_access_settings() -> Result<(), String> {
    super::open_settings_url(SETTINGS_ACCESSIBILITY)
}

/// AVFoundation's `authorizationStatusForMediaType:` for audio:
/// 3 = authorized, 2 = denied, 1 = restricted, 0 = not determined (macOS will ask on first use).
pub fn microphone_status() -> super::permissions::PermissionStatus {
    use super::permissions::PermissionStatus;
    let Some(cls) = objc2::runtime::AnyClass::get(c"AVCaptureDevice") else {
        return PermissionStatus::Unknown;
    };
    // SAFETY: AVMediaTypeAudio is an NSString constant exported by the linked framework.
    let Some(media) = (unsafe { AVMediaTypeAudio.as_ref() }) else {
        return PermissionStatus::Unknown;
    };
    // SAFETY: class method `+authorizationStatusForMediaType:` returns an NSInteger enum.
    let raw: isize = unsafe { objc2::msg_send![cls, authorizationStatusForMediaType: media] };
    match raw {
        3 => PermissionStatus::Granted,
        1 | 2 => PermissionStatus::Missing,
        _ => PermissionStatus::Unknown,
    }
}

/// Ask macOS for microphone access (`requestAccessForMediaType:`), which shows the system prompt
/// the first time. Does nothing if the status is not `notDetermined`.
pub fn request_microphone() {
    use block2::RcBlock;
    let Some(cls) = objc2::runtime::AnyClass::get(c"AVCaptureDevice") else {
        return;
    };
    // SAFETY: AVMediaTypeAudio is an NSString constant exported by the linked framework.
    let Some(media) = (unsafe { AVMediaTypeAudio.as_ref() }) else {
        return;
    };
    let done: RcBlock<dyn Fn(objc2::runtime::Bool)> =
        RcBlock::new(|_granted: objc2::runtime::Bool| {});
    // SAFETY: class method `+requestAccessForMediaType:completionHandler:`.
    let _: () = unsafe {
        objc2::msg_send![cls, requestAccessForMediaType: media, completionHandler: &*done]
    };
}

/// About / the access card: prompt (re-adds Tenkai to the list), then the pane itself.
pub fn allow_input() -> Result<(), String> {
    ask_accessibility();
    open_input_access_settings()
}

/// Removes Tenkai's Accessibility entry from the user's TCC database. After an update the ad-hoc
/// signature no longer matches the old entry: the switch still shows on, but the grant belongs to
/// the previous binary. `tccutil` needs no admin rights for the user's own entries.
pub fn reset_input_access() -> Result<(), String> {
    let status = std::process::Command::new("/usr/bin/tccutil")
        .args(["reset", "Accessibility", "id.haonlabs.tenkai"])
        .status()
        .map_err(|e| format!("Couldn't run tccutil: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("tccutil reset Accessibility failed ({status})"))
    }
}

/// True when this process runs from a real `.app` bundle. A `cargo run` binary has no bundle
/// identifier: it is a developer build, not an update of an installed Tenkai, so it must not
/// delete the installed app's (possibly working) Accessibility entry.
pub fn app_is_bundled() -> bool {
    use objc2_foundation::NSBundle;
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// The running app's version plus build (`CFBundleShortVersionString` and `CFBundleVersion`), so a
/// new binary is recognisable even when the marketing version did not change. Falls back to the
/// crate version when the binary is not inside a bundle (a `cargo run` during development).
pub fn app_version_identity() -> String {
    use objc2_foundation::{NSBundle, NSString};

    let bundle = NSBundle::mainBundle();
    let value = |key: &str| {
        bundle
            .objectForInfoDictionaryKey(&NSString::from_str(key))
            .and_then(|v| v.downcast_ref::<NSString>().map(|s| s.to_string()))
    };
    let version =
        value("CFBundleShortVersionString").unwrap_or_else(|| env!("CARGO_PKG_VERSION").into());
    match value("CFBundleVersion") {
        Some(build) => format!("{version} ({build})"),
        None => version,
    }
}

impl SpatialPlatformEngine for MacEngine {
    /// Without Accessibility, CGEventPost is dropped silently: the cursor would cross and do nothing.
    fn can_inject(&self) -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    fn prepare_overlay(&self, window: &dyn OverlayWindow) -> Result<(), String> {
        let handle = window.window_handle()?;
        let view = super::ns_view(&handle)? as *const NSView;
        // SAFETY: called from the setup hook (main thread); the host keeps the view and its window alive.
        let view = unsafe { &*view };
        let ns = view.window().ok_or("the overlay has no NSWindow")?;
        // The portal is drawn, not framed. GPUI opens popups as titled panels (rounded frame,
        // titlebar, drop shadow) and AppKit keeps drawing that chrome around a clear background,
        // which showed up as a boxy tint over the desktop. Strip it so only the glow and pill show.
        ns.setHasShadow(false);
        ns.setOpaque(false);
        ns.setBackgroundColor(Some(&NSColor::clearColor()));
        ns.setLevel(NSMainMenuWindowLevel + 1);
        ns.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ask_accessibility(); // runs once at launch, main thread
        allow_background_hide(); // main thread's connection: capture hides from its own thread too
        window.set_ignore_cursor_events(true)
    }

    fn cursor(&self) -> Option<CursorSample> {
        // the tracker polls this ~60x a second, including while another machine has the mouse: the cheapest
        // moment to put back a hide the system or another app undid
        keep_cursor_hidden();
        unsafe {
            let ev = CGEventCreate(null());
            if ev.is_null() {
                return None;
            }
            // Global points, top-left origin of the main display (already flipped, unlike NSEvent).
            let p = CGEventGetLocation(ev);
            CFRelease(ev);
            let scale = scale_at(p);
            Some(CursorSample {
                x: p.x * scale,
                y: p.y * scale,
                button_down: CGEventSourceButtonState(COMBINED_SESSION_STATE, MOUSE_BUTTON_LEFT),
            })
        }
    }

    fn start_capture(
        &self,
        park: (f64, f64),
        out: UnboundedSender<Captured>,
    ) -> Result<(), String> {
        *CAPTURE.lock().unwrap() = Some(Capture { out });
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let mask = [
                LEFT_DOWN,
                LEFT_UP,
                RIGHT_DOWN,
                RIGHT_UP,
                MOVED,
                LEFT_DRAGGED,
                RIGHT_DRAGGED,
                KEY_DOWN,
                KEY_UP,
                FLAGS_CHANGED,
                SCROLL,
                OTHER_DOWN,
                OTHER_UP,
                OTHER_DRAGGED,
                GESTURE,
                DOCK_CONTROL,
                FLUID_TOUCH_GESTURE,
            ]
            .iter()
            .fold(0u64, |m, t| m | 1 << t);
            let tap = CGEventTapCreate(
                SESSION_TAP,
                HEAD_INSERT,
                TAP_DEFAULT,
                mask,
                tap_callback,
                null_mut(),
            );
            if tap.is_null() {
                let _ = ready_tx.send(false); // no Accessibility permission
                return;
            }
            let source = CFMachPortCreateRunLoopSource(null(), tap, 0);
            let rl = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            TAP.store(tap, Ordering::SeqCst);
            RUN_LOOP.store(rl, Ordering::SeqCst);
            CGWarpMouseCursorPosition(to_points(park.0, park.1));
            CGAssociateMouseAndMouseCursorPosition(0); // freeze the cursor; deltas still arrive
            set_cursor_hidden(true); // parked in the middle of this screen, it would only distract
            let _ = ready_tx.send(true);
            CFRunLoopRun();
            CGEventTapEnable(tap, false);
            CFRelease(source);
            CFRelease(tap);
        });
        if ready_rx.recv() == Ok(true) {
            start_multitouch();
            Ok(())
        } else {
            *CAPTURE.lock().unwrap() = None;
            // ad-hoc signing: an updated Tenkai's old Accessibility entry no longer counts; launch
            // clears it, and the card tells the user to switch it on again
            Err("Tenkai can't take the mouse and keyboard: allow it in Privacy → Accessibility, then try again".into())
        }
    }

    fn stop_capture(&self, warp_to: (f64, f64)) {
        release();
        unsafe { CGWarpMouseCursorPosition(to_points(warp_to.0, warp_to.1)) };
    }

    fn inject(&self, event: Injected) {
        let mut st = INJECTION.lock().unwrap();
        unsafe {
            let ev = match event {
                Injected::MoveTo { x, y } => {
                    st.at = to_points(x, y);
                    // macOS needs *Dragged* while a button is held or apps never see the drag
                    let (ty, button) = match st.buttons {
                        b if b & 1 != 0 => (LEFT_DRAGGED, 0),
                        b if b & 2 != 0 => (RIGHT_DRAGGED, 1),
                        b if b != 0 => (OTHER_DRAGGED, 2),
                        _ => (MOVED, 0),
                    };
                    CGEventCreateMouseEvent(null(), ty, st.at, button)
                }
                Injected::Button { button, down } => {
                    let bit = 1u8 << (button.saturating_sub(1).min(7));
                    if down {
                        st.buttons |= bit
                    } else {
                        st.buttons &= !bit
                    }
                    let (ty, cg_button) = match (button, down) {
                        (1, true) => (LEFT_DOWN, 0),
                        (1, false) => (LEFT_UP, 0),
                        (2, true) => (RIGHT_DOWN, 1),
                        (2, false) => (RIGHT_UP, 1),
                        (n, true) => (OTHER_DOWN, n as u32 - 1),
                        (n, false) => (OTHER_UP, n as u32 - 1),
                    };
                    // where the cursor really is: a carried drag presses or lets go on a cursor we never moved
                    let probe = CGEventCreate(null());
                    if !probe.is_null() {
                        st.at = CGEventGetLocation(probe);
                        CFRelease(probe);
                    }
                    CGEventCreateMouseEvent(null(), ty, st.at, cg_button)
                }
                Injected::Wheel { dx, dy } => {
                    // scroll in pixels (120 wire units = PX_PER_NOTCH px) and flag it continuous, so apps
                    // treat it like a trackpad and can scroll as finely as it is driven; the fraction carries
                    let mut rest = WHEEL_REST.lock().unwrap();
                    let (fx, fy) = (
                        rest.0 + dy as f64 * PX_PER_NOTCH / 120.0,
                        rest.1 + dx as f64 * PX_PER_NOTCH / 120.0,
                    );
                    let (px, py) = (fx.trunc(), fy.trunc());
                    *rest = (fx - px, fy - py);
                    let ev = CGEventCreateScrollWheelEvent(
                        null(),
                        SCROLL_UNIT_PIXEL,
                        2,
                        py as i32,
                        px as i32,
                    );
                    if !ev.is_null() {
                        CGEventSetIntegerValueField(ev, SCROLL_CONTINUOUS, 1);
                    }
                    ev
                }
                Injected::Key { scan, down } => {
                    let Some(code) = mac_key(scan) else { return };
                    if let Some(f) = modifier_flag(code) {
                        if down {
                            st.flags |= f
                        } else {
                            st.flags &= !f
                        }
                    }
                    CGEventCreateKeyboardEvent(null(), code, down)
                }
                Injected::Text { text } => {
                    // the string rides on a key event (macOS reads at most 20 units of it), no modifiers
                    let units: Vec<u16> = text.encode_utf16().collect();
                    for chunk in units.chunks(20) {
                        for down in [true, false] {
                            let ev = CGEventCreateKeyboardEvent(null(), 0, down);
                            if ev.is_null() {
                                return;
                            }
                            CGEventKeyboardSetUnicodeString(ev, chunk.len(), chunk.as_ptr());
                            CGEventSetFlags(ev, 0);
                            CGEventPost(HID_TAP, ev);
                            CFRelease(ev);
                        }
                    }
                    return;
                }
            };
            if ev.is_null() {
                return;
            }
            CGEventSetFlags(ev, st.flags);
            CGEventPost(HID_TAP, ev);
            CFRelease(ev);
        }
    }

    fn lock_key_down(&self) -> bool {
        unsafe { CGEventSourceKeyState(COMBINED_SESSION_STATE, 0x6B) } // F14
    }
}

/// What a key-down types with the current keyboard layout (`kvm::Tune::typed`; `alt` = Option). A dead key
/// (Option+E, ^ …) leaves its state here and composes with the next key.
pub fn key_text(scan: u16, shift: bool, alt: bool, caps: bool) -> Typed {
    struct Ask {
        code: u16,
        modifiers: u32,
        out: Typed,
    }
    extern "C" fn on_main(ctx: *mut c_void) {
        static DEAD: AtomicU32 = AtomicU32::new(0);
        let ask = unsafe { &mut *(ctx as *mut Ask) };
        unsafe {
            let source = TISCopyCurrentKeyboardLayoutInputSource();
            if source.is_null() {
                return;
            }
            let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            let (mut dead, mut len, mut buf) = (DEAD.load(Ordering::Relaxed), 0usize, [0u16; 8]);
            // 0: kUCKeyActionDown; options 0: dead keys on
            let ok = !data.is_null()
                && UCKeyTranslate(
                    CFDataGetBytePtr(data).cast(),
                    ask.code,
                    0,
                    ask.modifiers,
                    LMGetKbdType() as u32,
                    0,
                    &mut dead,
                    8,
                    &mut len,
                    buf.as_mut_ptr(),
                ) == 0;
            CFRelease(source);
            if !ok {
                return;
            }
            DEAD.store(dead, Ordering::Relaxed);
            let text = String::from_utf16_lossy(&buf[..len.min(8)]);
            ask.out = match text {
                _ if len == 0 && dead != 0 => Typed::Nothing,
                // arrows and F-keys come out as control or private-use characters
                t if t.is_empty()
                    || t.chars()
                        .any(|c| c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c)) =>
                {
                    Typed::Key
                }
                t => Typed::Text(t),
            };
        }
    }
    let Some(code) = mac_key(scan) else {
        return Typed::Key;
    };
    // Carbon modifier bits >> 8: shift 2, caps lock 4, option 8
    let modifiers = (shift as u32) << 1 | (caps as u32) << 2 | (alt as u32) << 3;
    let mut ask = Ask {
        code,
        modifiers,
        out: Typed::Key,
    };
    // never called on the main thread itself (a session task), which would deadlock
    unsafe {
        dispatch_sync_f(
            std::ptr::addr_of!(_dispatch_main_q),
            (&mut ask as *mut Ask).cast(),
            on_main,
        )
    };
    ask.out
}

/// Scroll delta in 1/120 notches: `continuous` events (trackpads) use the fixed-point fraction, discrete
/// ones (wheel mice) the integer line count. See the SCROLL arm of `tap_callback`.
fn scroll_delta(continuous: bool, fixed: (f64, f64), lines: (i64, i64)) -> (f64, f64) {
    if continuous {
        (fixed.0 * 120.0, fixed.1 * 120.0)
    } else {
        (lines.0 as f64 * 120.0, lines.1 as f64 * 120.0)
    }
}

unsafe extern "C" fn tap_callback(_proxy: Ref, ty: u32, event: Ref, _info: Ref) -> Ref {
    if ty == TAP_DISABLED_TIMEOUT || ty == TAP_DISABLED_USER {
        let tap = TAP.load(Ordering::SeqCst);
        if !tap.is_null() {
            CGEventTapEnable(tap, true); // macOS disables slow taps; keep capturing
        }
        return event;
    }
    let mut guard = CAPTURE.lock().unwrap();
    if guard
        .as_ref()
        .is_some_and(|c| c.out.is_closed() || super::starved())
    {
        // the session task died or hangs: give input back without it
        let _ = guard.take().unwrap().out.send(Captured::Escape);
        drop(guard);
        release();
        return event;
    }
    let Some(c) = guard.as_ref() else {
        return event;
    };
    let field = |f| CGEventGetIntegerValueField(event, f);
    let flags = CGEventGetFlags(event);
    let input = match ty {
        MOVED | LEFT_DRAGGED | RIGHT_DRAGGED | OTHER_DRAGGED => {
            // a trackpad moves in fractions of a point: the integer field reads 0 for slow strokes, so sum the doubles
            let mut rest = MOTION.lock().unwrap();
            let (fx, fy) = (
                rest.0 + CGEventGetDoubleValueField(event, DELTA_X),
                rest.1 + CGEventGetDoubleValueField(event, DELTA_Y),
            );
            let (dx, dy) = (fx.trunc(), fy.trunc());
            *rest = (fx - dx, fy - dy);
            (dx != 0.0 || dy != 0.0).then_some(InputEvent::Move {
                dx: dx as i32,
                dy: dy as i32,
            })
        }
        LEFT_DOWN => Some(InputEvent::Button {
            button: 1,
            down: true,
        }),
        LEFT_UP => Some(InputEvent::Button {
            button: 1,
            down: false,
        }),
        RIGHT_DOWN => Some(InputEvent::Button {
            button: 2,
            down: true,
        }),
        RIGHT_UP => Some(InputEvent::Button {
            button: 2,
            down: false,
        }),
        OTHER_DOWN => Some(InputEvent::Button {
            button: field(BUTTON_NUMBER) as u8 + 1,
            down: true,
        }),
        OTHER_UP => Some(InputEvent::Button {
            button: field(BUTTON_NUMBER) as u8 + 1,
            down: false,
        }),
        SCROLL => {
            // A trackpad scrolls in fractions of a line, so its fixed-point delta is right. A wheel mouse's
            // fixed-point delta is scaled by pointer acceleration (about 0.1 per slow notch), while its
            // integer field is the notch count: using the fraction there scrolls ~10x too slowly.
            let (fx, fy) = scroll_delta(
                field(SCROLL_CONTINUOUS) != 0,
                (
                    CGEventGetDoubleValueField(event, FIXED_SCROLL_AXIS2),
                    CGEventGetDoubleValueField(event, FIXED_SCROLL_AXIS1),
                ),
                (field(SCROLL_AXIS2), field(SCROLL_AXIS1)),
            );
            let mut rest = SCROLL_REST.lock().unwrap();
            let (fx, fy) = (rest.0 + fx, rest.1 + fy);
            let (dx, dy) = (fx.trunc(), fy.trunc());
            *rest = (fx - dx, fy - dy);
            // Right after a two-finger history swipe fires at lift-off, swallow its horizontal momentum tail
            // so the navigated page doesn't also scroll sideways. Active two-finger scrolls (vertical and
            // horizontal) always pass through untouched.
            if dx != 0.0
                && dx.abs() >= dy.abs()
                && field(SCROLL_MOMENTUM_PHASE) != 0
                && history_recent()
            {
                None
            } else {
                (dx != 0.0 || dy != 0.0).then_some(InputEvent::Wheel {
                    dx: dx as i32,
                    dy: dy as i32,
                })
            }
        }
        KEY_DOWN | KEY_UP => {
            let code = field(KEYCODE) as u16;
            if ty == KEY_DOWN && code == 0x35 && flags & FLAG_CONTROL != 0 && flags & FLAG_ALT != 0
            {
                let _ = c.out.send(Captured::Escape);
                return null_mut();
            }
            scan_of(code).map(|scan| InputEvent::Key {
                scan,
                down: ty == KEY_DOWN,
            })
        }
        FLAGS_CHANGED => {
            let code = field(KEYCODE) as u16;
            match (scan_of(code), modifier_flag(code)) {
                (Some(scan), Some(f)) => Some(InputEvent::Key {
                    scan,
                    down: flags & f != 0,
                }),
                _ => None,
            }
        }
        GESTURE | DOCK_CONTROL | FLUID_TOUCH_GESTURE => gesture(event, field),
        _ => None,
    };
    if let Some(e) = input {
        let _ = c.out.send(Captured::Input(e));
    }
    null_mut() // swallow
}

/// Swipe progress summed over one gesture, its motion, captured finger count, and pinch amount since last zoom step.
struct Swipe {
    progress: f64,
    motion: i64,
    fingers: i32,
    zoom: f64,
}
static SWIPE: Mutex<Swipe> = Mutex::new(Swipe {
    progress: 0.0,
    motion: 0,
    fingers: 0,
    zoom: 0.0,
});

fn reset_swipe() {
    let mut s = SWIPE.lock().unwrap();
    s.progress = 0.0;
    s.motion = 0;
    s.fingers = 0;
    s.zoom = 0.0;
    *HISTORY.lock().unwrap() = None;
}

/// Sub-point motion (x, y) not sent yet.
static MOTION: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

/// Sub-unit scroll (x, y) not sent yet; the fixed-point field is fractional lines.
static SCROLL_REST: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

/// Sub-pixel scroll (x, y) not injected yet; the wire is in 1/120 notches, injection in whole px.
static WHEEL_REST: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));

/// Horizontal swipe direction: macOS "content follows fingers", so fingers moving right go back and
/// fingers moving left go forward. `progress` follows that same sign (positive = fingers left).
fn horizontal_swipe_gesture(progress: f64) -> Option<Gesture> {
    if progress == 0.0 {
        return None;
    }
    Some(if progress > 0.0 {
        Gesture::HistoryForward
    } else {
        Gesture::HistoryBack
    })
}

/// NavigationSwipe / FluidTouchGesture: the page-swipe gesture itself (when macOS delivers it as a gesture).
/// Three-or-more-finger swipes are ignored here so they keep normal system behaviour.
fn swipe_gesture(motion: i64, progress: f64, fingers: i32) -> Option<Gesture> {
    if motion == MOTION_HORIZONTAL && fingers <= 2 {
        horizontal_swipe_gesture(progress)
    } else {
        None
    }
}

/// DockSwipe: horizontal switches Spaces (3- or 4-finger system swipe); vertical is Mission Control,
/// App Exposé, or Show Desktop.
fn dock_swipe_gesture(motion: i64, progress: f64) -> Option<Gesture> {
    if progress == 0.0 {
        return None;
    }
    match (motion, progress > 0.0) {
        (MOTION_HORIZONTAL, true) => Some(Gesture::SpaceRight),
        (MOTION_HORIZONTAL, false) => Some(Gesture::SpaceLeft),
        (2, false) => Some(Gesture::Overview),
        (2, true) => Some(Gesture::AppWindows),
        (3, true) => Some(Gesture::ShowDesktop),
        _ => None,
    }
}

/// A Spaces/Mission Control swipe (when it ends), a page swipe, or a pinch (every step) as a portable gesture.
unsafe fn gesture(event: Ref, field: impl Fn(u32) -> i64) -> Option<InputEvent> {
    let mut s = SWIPE.lock().unwrap();
    let phase = field(GESTURE_PHASE);
    let g = match field(GESTURE_HID_TYPE) {
        HID_DOCK_SWIPE | HID_NAVIGATION_SWIPE | HID_FLUID_TOUCH_GESTURE => {
            let motion = field(SWIPE_MOTION);
            if phase == PHASE_BEGAN {
                s.progress = 0.0;
                s.motion = motion;
                s.fingers = mt_touch_fingers();
            } else if s.motion == 0 && motion != 0 {
                s.motion = motion;
                if s.fingers == 0 {
                    s.fingers = mt_touch_fingers();
                }
            }
            s.progress += CGEventGetDoubleValueField(event, SWIPE_PROGRESS);
            if phase == PHASE_CANCELLED {
                s.progress = 0.0;
                return None;
            }
            if phase != PHASE_ENDED || s.progress == 0.0 {
                return None;
            }
            let progress = std::mem::take(&mut s.progress);
            if field(GESTURE_HID_TYPE) == HID_DOCK_SWIPE {
                dock_swipe_gesture(s.motion, progress)?
            } else {
                swipe_gesture(s.motion, progress, s.fingers)?
            }
        }
        HID_ZOOM => {
            // Pinch-to-zoom is also a two-finger touch; never let it fire history at lift-off.
            mt_reject();
            s.zoom += CGEventGetDoubleValueField(event, GESTURE_ZOOM);
            let step = 0.15;
            let g = if s.zoom >= step {
                Gesture::ZoomIn
            } else if s.zoom <= -step {
                Gesture::ZoomOut
            } else {
                return None;
            };
            s.zoom = 0.0;
            g
        }
        _ => return None,
    };
    drop(s);
    if matches!(g, Gesture::HistoryBack | Gesture::HistoryForward) {
        let g = claim_history(g)?;
        Some(InputEvent::Gesture { gesture: g })
    } else {
        Some(InputEvent::Gesture { gesture: g })
    }
}

/// Last time a HistoryBack/Forward gesture was emitted, so a CGEvent and its raw-contact twin don't double-fire.
static HISTORY: Mutex<Option<Instant>> = Mutex::new(None);

fn claim_history(g: Gesture) -> Option<Gesture> {
    let mut last = HISTORY.lock().unwrap();
    let now = Instant::now();
    if last.is_some_and(|t| now.saturating_duration_since(t) < HISTORY_COOLDOWN) {
        return None;
    }
    *last = Some(now);
    Some(g)
}

fn history_recent() -> bool {
    HISTORY
        .lock()
        .unwrap()
        .is_some_and(|t| t.elapsed() < HISTORY_COOLDOWN)
}

/// Raw trackpad contacts from MultitouchSupport. macOS's standard two-finger "Swipe between pages"
/// arrives as scroll events rather than a navigation gesture while the tap swallows scroll, so exact
/// two-finger travel and finger counts come from here.
type MtContactCallback = unsafe extern "C" fn(i32, *const c_void, i32, f64, i32) -> i32;
type MtDeviceCreateList = unsafe extern "C" fn() -> *mut c_void;
type MtRegister = unsafe extern "C" fn(*mut c_void, MtContactCallback);
type MtUnregister = unsafe extern "C" fn(*mut c_void, MtContactCallback);
type MtStart = unsafe extern "C" fn(*mut c_void, i32);
type MtStop = unsafe extern "C" fn(*mut c_void);

#[derive(Clone, Copy)]
struct MtApi {
    handle: usize,
    create_list: MtDeviceCreateList,
    register: MtRegister,
    unregister: MtUnregister,
    start: MtStart,
    stop: MtStop,
}

struct MtListener {
    api: MtApi,
    list: usize,
    devices: Vec<usize>,
}
static MT_LISTENER: Mutex<Option<MtListener>> = Mutex::new(None);

struct MtState {
    tracking: bool,
    rejected: bool,
    start: (f64, f64),
    last: (f64, f64),
    max_dy: f64,
    start_spread: f64,
    max_dspread: f64,
    peak_count: i32,
    last_touch_fingers: i32,
}

impl MtState {
    const fn new() -> Self {
        Self {
            tracking: false,
            rejected: false,
            start: (0.0, 0.0),
            last: (0.0, 0.0),
            max_dy: 0.0,
            start_spread: 0.0,
            max_dspread: 0.0,
            peak_count: 0,
            last_touch_fingers: 0,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn reject(&mut self) {
        self.rejected = true;
        self.tracking = false;
    }

    fn touch_fingers(&self) -> i32 {
        if self.peak_count > 0 {
            self.peak_count
        } else {
            self.last_touch_fingers
        }
    }

    /// Feed one contact frame (`sample` is `Some((centroid, spread))` when `num == 2`).
    /// Emits `HistoryBack`/`HistoryForward` at lift-off (`num == 0`) only for a clean two-finger swipe.
    fn update(&mut self, num: i32, sample: Option<((f64, f64), f64)>) -> Option<Gesture> {
        if num == 0 {
            let dx = self.last.0 - self.start.0;
            let fire = if self.tracking && !self.rejected && self.max_dspread <= dx.abs() * 0.5 {
                mt_swipe_gesture(dx, self.max_dy)
            } else {
                None
            };
            if self.peak_count > 0 {
                self.last_touch_fingers = self.peak_count;
            }
            self.peak_count = 0;
            self.tracking = false;
            self.rejected = false;
            self.start = (0.0, 0.0);
            self.last = (0.0, 0.0);
            self.max_dy = 0.0;
            self.start_spread = 0.0;
            self.max_dspread = 0.0;
            return fire;
        }
        self.peak_count = self.peak_count.max(num);
        if num > 2 {
            self.reject();
        } else if num == 2 && !self.rejected {
            if let Some((p, spread)) = sample {
                if !self.tracking {
                    self.tracking = true;
                    self.start = p;
                    self.start_spread = spread;
                    self.max_dy = 0.0;
                    self.max_dspread = 0.0;
                } else {
                    self.max_dy = self.max_dy.max((p.1 - self.start.1).abs());
                    self.max_dspread = self.max_dspread.max((spread - self.start_spread).abs());
                }
                self.last = p;
            }
        }
        None
    }
}

static MT_STATE: Mutex<MtState> = Mutex::new(MtState::new());

fn load_mt_api() -> Option<MtApi> {
    unsafe {
        let handle = dlopen(
            c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport"
                .as_ptr(),
            1, // RTLD_LAZY
        );
        if handle.is_null() {
            return None;
        }
        unsafe fn sym<T: Copy>(handle: *mut c_void, name: &std::ffi::CStr) -> Option<T> {
            let p = dlsym(handle, name.as_ptr());
            if p.is_null() {
                None
            } else {
                Some(std::mem::transmute_copy::<*mut c_void, T>(&p))
            }
        }
        let api = (|| {
            Some(MtApi {
                handle: handle as usize,
                create_list: sym(handle, c"MTDeviceCreateList")?,
                register: sym(handle, c"MTRegisterContactFrameCallback")?,
                unregister: sym(handle, c"MTUnregisterContactFrameCallback")?,
                start: sym(handle, c"MTDeviceStart")?,
                stop: sym(handle, c"MTDeviceStop")?,
            })
        })();
        if api.is_none() {
            dlclose(handle);
        }
        api
    }
}

fn reset_mt_state() {
    MT_STATE.lock().unwrap().reset();
}

fn start_multitouch() {
    let mut guard = MT_LISTENER.lock().unwrap();
    if guard.is_some() {
        return;
    }
    let Some(api) = load_mt_api() else {
        return;
    };
    reset_mt_state();
    unsafe {
        let list = (api.create_list)();
        if list.is_null() {
            dlclose(api.handle as *mut c_void);
            return;
        }
        let mut devices = Vec::new();
        for i in 0..CFArrayGetCount(list) {
            let raw = CFArrayGetValueAtIndex(list, i) as *mut c_void;
            if raw.is_null() {
                continue;
            }
            CFRetain(raw);
            (api.register)(raw, mt_contact_callback);
            (api.start)(raw, 0);
            devices.push(raw as usize);
        }
        if devices.is_empty() {
            CFRelease(list);
            dlclose(api.handle as *mut c_void);
            return;
        }
        *guard = Some(MtListener {
            api,
            list: list as usize,
            devices,
        });
    }
}

fn stop_multitouch() {
    let listener = MT_LISTENER.lock().unwrap().take();
    if let Some(l) = listener {
        unsafe {
            for d in l.devices {
                let p = d as *mut c_void;
                (l.api.unregister)(p, mt_contact_callback);
                (l.api.stop)(p);
                CFRelease(p);
            }
            CFRelease(l.list as *const c_void);
            dlclose(l.api.handle as *mut c_void);
        }
    }
    reset_mt_state();
}

fn mt_touch_fingers() -> i32 {
    MT_STATE.lock().unwrap().touch_fingers()
}

fn mt_reject() {
    MT_STATE.lock().unwrap().reject();
}

/// Raw horizontal travel over a two-finger touch: right goes back, left goes forward.
fn mt_swipe_gesture(dx: f64, dy: f64) -> Option<Gesture> {
    if dx.abs() < MT_SWIPE_TRAVEL || dx.abs() < dy.abs() * MT_HORIZONTAL_RATIO {
        return None;
    }
    Some(if dx > 0.0 {
        Gesture::HistoryBack
    } else {
        Gesture::HistoryForward
    })
}

/// Centroid and inter-finger distance for two raw trackpad contacts.
unsafe fn mt_two_finger(contacts: *const c_void, num: i32) -> Option<((f64, f64), f64)> {
    if contacts.is_null() || num < 2 {
        return None;
    }
    // MultitouchSupport's private contact struct is 96 bytes; normalized x/y floats live at offsets 32/36.
    let base = contacts.cast::<u8>();
    let read_f32 = |offset: usize| {
        let mut b = [0u8; 4];
        std::ptr::copy_nonoverlapping(base.add(offset), b.as_mut_ptr(), 4);
        f32::from_ne_bytes(b) as f64
    };
    let (x0, y0) = (read_f32(32), read_f32(36));
    let (x1, y1) = (read_f32(96 + 32), read_f32(96 + 36));
    Some((((x0 + x1) * 0.5, (y0 + y1) * 0.5), (x1 - x0).hypot(y1 - y0)))
}

unsafe extern "C" fn mt_contact_callback(
    _device: i32,
    contacts: *const c_void,
    num: i32,
    _timestamp: f64,
    _frame: i32,
) -> i32 {
    let sample = (num == 2).then(|| mt_two_finger(contacts, num)).flatten();
    let fire = MT_STATE.lock().unwrap().update(num, sample);
    if let Some(g) = fire {
        emit_history_mt(g);
    }
    0
}

fn emit_history_mt(g: Gesture) {
    let Some(g) = claim_history(g) else {
        return;
    };
    let guard = CAPTURE.lock().unwrap();
    if let Some(c) = guard.as_ref() {
        let _ = c
            .out
            .send(Captured::Input(InputEvent::Gesture { gesture: g }));
    }
}

/// Global physical px (tao's space: each display at `origin_points * scale`) → global points.
unsafe fn to_points(x: f64, y: f64) -> CGPoint {
    let (mut ids, mut n) = ([0u32; 16], 0u32);
    if CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) == 0 {
        for &id in &ids[..n as usize] {
            let (b, s) = (CGDisplayBounds(id), display_scale(id));
            let (l, t) = (b.origin.x * s, b.origin.y * s);
            if x >= l && x < l + b.size.width * s && y >= t && y < t + b.size.height * s {
                return CGPoint { x: x / s, y: y / s };
            }
        }
    }
    let s = display_scale(CGMainDisplayID());
    CGPoint { x: x / s, y: y / s }
}

unsafe fn display_scale(id: u32) -> f64 {
    let mode = CGDisplayCopyDisplayMode(id);
    if mode.is_null() {
        return 1.0;
    }
    let px = CGDisplayModeGetPixelWidth(mode) as f64;
    CGDisplayModeRelease(mode);
    let pts = CGDisplayBounds(id).size.width;
    if pts > 0.0 {
        px / pts
    } else {
        1.0
    }
}

/// Backing scale of the display under `p`; matches tao's `position = points * scale`.
unsafe fn scale_at(p: CGPoint) -> f64 {
    // pushed against the right/bottom edge the cursor can sit at x == width (or y == height), just outside every
    // display's bounds: look a point inward there, or the ×1 fallback puts it half a Retina screen from the portal
    for (dx, dy) in [(0.0, 0.0), (-1.0, 0.0), (0.0, -1.0), (-1.0, -1.0)] {
        let (mut id, mut n) = (0u32, 0u32);
        if CGGetDisplaysWithPoint(
            CGPoint {
                x: p.x + dx,
                y: p.y + dy,
            },
            1,
            &mut id,
            &mut n,
        ) == 0
            && n > 0
        {
            return display_scale(id);
        }
    }
    1.0
}

/// Muted elements on macOS's default output device when tap-level muting wasn't used.
pub(crate) struct OutputMute {
    device_id: u32,
    elements: Vec<u32>,
}

/// Switches any unmuted cpal loopback process tap owned by this process to
/// `CATapMuteBehavior::MutedWhenTapped`, so CoreAudio silences local speaker output while the tap
/// is active and automatically restores playback when the stream drops (even on a crash).
///
/// Returns `true` if a tap was updated; `false` triggers the device-mute fallback.
// ponytail: matches cpal 0.18's tap name prefix (`cpal output recorder {pid}.`); if cpal changes
// it or a future macOS hides private taps from `kAudioHardwarePropertyTapList`, `false` falls back
// to muting the default output device.
pub(crate) fn mute_capture_tap() -> bool {
    use objc2::rc::Retained;
    use objc2_core_audio::{
        kAudioHardwarePropertyTapList, kAudioObjectPropertyElementMain,
        kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject, kAudioTapPropertyDescription,
        AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
        AudioObjectPropertyAddress, AudioObjectSetPropertyData, CATapDescription,
        CATapMuteBehavior,
    };
    use std::ptr::NonNull;

    let list_addr = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyTapList,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut bytes = 0u32;
    let status = unsafe {
        AudioObjectGetPropertyDataSize(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&list_addr),
            0,
            null(),
            NonNull::from(&mut bytes),
        )
    };
    if status != 0 || bytes == 0 {
        return false;
    }
    let count = bytes as usize / std::mem::size_of::<AudioObjectID>();
    let mut taps = vec![0 as AudioObjectID; count];
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&list_addr),
            0,
            null(),
            NonNull::from(&mut bytes),
            NonNull::new(taps.as_mut_ptr().cast()).unwrap(),
        )
    };
    if status != 0 {
        return false;
    }
    let actual = bytes as usize / std::mem::size_of::<AudioObjectID>();
    taps.truncate(actual);

    let prefix = format!("cpal output recorder {}.", std::process::id());
    let desc_addr = AudioObjectPropertyAddress {
        mSelector: kAudioTapPropertyDescription,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut muted_any = false;
    for tap_id in taps {
        let mut raw: *mut CATapDescription = null_mut();
        let mut size = std::mem::size_of::<*mut CATapDescription>() as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                tap_id,
                NonNull::from(&desc_addr),
                0,
                null(),
                NonNull::from(&mut size),
                NonNull::from(&mut raw).cast(),
            )
        };
        if status != 0 || raw.is_null() {
            continue;
        }
        // SAFETY: CoreAudio `AudioObjectGetPropertyData` returns a +1 retained object.
        let Some(desc) = (unsafe { Retained::from_raw(raw) }) else {
            continue;
        };
        let name = unsafe { desc.name() }.to_string();
        if !name.starts_with(&prefix) {
            continue;
        }
        if unsafe { desc.isMuted() } != CATapMuteBehavior::Unmuted {
            continue;
        }
        unsafe {
            desc.setMuteBehavior(CATapMuteBehavior::MutedWhenTapped);
        }
        let ptr: *const CATapDescription = Retained::as_ptr(&desc);
        let status = unsafe {
            AudioObjectSetPropertyData(
                tap_id,
                NonNull::from(&desc_addr),
                0,
                null(),
                std::mem::size_of::<*const CATapDescription>() as u32,
                NonNull::from(&ptr).cast(),
            )
        };
        if status == 0 {
            muted_any = true;
        }
    }
    muted_any
}

/// Fallback for macOS when tap-level muting is unavailable: mutes the default output device and
/// records only the elements we flipped from unmuted so [`restore_local_output`] won't unmute a
/// device the user already had muted.
pub(crate) fn mute_local_output() -> Result<OutputMute, String> {
    use objc2_core_audio::{
        kAudioDevicePropertyMute, kAudioHardwarePropertyDefaultOutputDevice,
        kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject, AudioObjectGetPropertyData,
        AudioObjectHasProperty, AudioObjectID, AudioObjectIsPropertySettable,
        AudioObjectPropertyAddress, AudioObjectSetPropertyData,
    };
    use std::ptr::NonNull;

    let dev_addr = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut device_id: AudioObjectID = 0;
    let mut size = std::mem::size_of::<AudioObjectID>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as AudioObjectID,
            NonNull::from(&dev_addr),
            0,
            null(),
            NonNull::from(&mut size),
            NonNull::from(&mut device_id).cast(),
        )
    };
    if status != 0 || device_id == 0 {
        return Err(format!("No default output device (OSStatus {status})"));
    }

    let try_elements = |candidates: &[u32]| -> (bool, Vec<u32>) {
        let mut supported = false;
        let mut flipped = Vec::new();
        for &elem in candidates {
            let addr = AudioObjectPropertyAddress {
                mSelector: kAudioDevicePropertyMute,
                mScope: kAudioObjectPropertyScopeOutput,
                mElement: elem,
            };
            let has = unsafe { AudioObjectHasProperty(device_id, NonNull::from(&addr)) };
            if !has {
                continue;
            }
            let mut settable: u8 = 0;
            let status = unsafe {
                AudioObjectIsPropertySettable(
                    device_id,
                    NonNull::from(&addr),
                    NonNull::from(&mut settable),
                )
            };
            if status != 0 || settable == 0 {
                continue;
            }
            supported = true;
            let mut muted: u32 = 0;
            let mut msize = std::mem::size_of::<u32>() as u32;
            let status = unsafe {
                AudioObjectGetPropertyData(
                    device_id,
                    NonNull::from(&addr),
                    0,
                    null(),
                    NonNull::from(&mut msize),
                    NonNull::from(&mut muted).cast(),
                )
            };
            if status == 0 && muted == 0 {
                let on: u32 = 1;
                let status = unsafe {
                    AudioObjectSetPropertyData(
                        device_id,
                        NonNull::from(&addr),
                        0,
                        null(),
                        std::mem::size_of::<u32>() as u32,
                        NonNull::from(&on).cast(),
                    )
                };
                if status == 0 {
                    flipped.push(elem);
                }
            }
        }
        (supported, flipped)
    };

    let (main_supported, mut elements) = try_elements(&[kAudioObjectPropertyElementMain]);
    if !main_supported {
        // Some output devices expose per-channel mute (1, 2) instead of master element 0.
        elements = try_elements(&[1, 2]).1;
    }
    Ok(OutputMute {
        device_id,
        elements,
    })
}

pub(crate) fn restore_local_output(saved: OutputMute) -> Result<(), String> {
    use objc2_core_audio::{
        kAudioDevicePropertyMute, kAudioObjectPropertyScopeOutput, AudioObjectPropertyAddress,
        AudioObjectSetPropertyData,
    };
    use std::ptr::NonNull;

    let off: u32 = 0;
    for elem in saved.elements {
        let addr = AudioObjectPropertyAddress {
            mSelector: kAudioDevicePropertyMute,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: elem,
        };
        let _ = unsafe {
            AudioObjectSetPropertyData(
                saved.device_id,
                NonNull::from(&addr),
                0,
                null(),
                std::mem::size_of::<u32>() as u32,
                NonNull::from(&off).cast(),
            )
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_is_a_bijection() {
        for (i, (s, m)) in KEYMAP.iter().enumerate() {
            assert!(
                KEYMAP[i + 1..].iter().all(|(s2, m2)| s2 != s && m2 != m),
                "duplicate {s:#x}/{m:#x}"
            );
        }
    }

    /// A wheel notch is one integer line even when acceleration scales its fixed-point delta to ~0.1.
    #[test]
    fn a_wheel_uses_whole_lines() {
        assert_eq!(scroll_delta(false, (0.0, 0.1), (0, 1)), (0.0, 120.0));
        assert_eq!(scroll_delta(false, (-1.0, 0.0), (-1, 0)), (-120.0, 0.0));
    }

    /// A trackpad's slow stroke has no integer line yet and must keep its fraction.
    #[test]
    fn a_trackpad_keeps_the_fraction() {
        assert_eq!(scroll_delta(true, (0.0, 0.25), (0, 0)), (0.0, 30.0));
    }

    #[test]
    fn two_finger_swipes_map_to_history_and_dock_swipes_keep_spaces() {
        // content follows the fingers: moving right goes back, moving left goes forward
        assert_eq!(horizontal_swipe_gesture(-0.5), Some(Gesture::HistoryBack));
        assert_eq!(horizontal_swipe_gesture(0.5), Some(Gesture::HistoryForward));
        assert_eq!(horizontal_swipe_gesture(0.0), None);

        // page-swipe gesture events (NavigationSwipe / FluidTouchGesture): 2 fingers (or unknown) only
        assert_eq!(swipe_gesture(1, -0.2, 2), Some(Gesture::HistoryBack));
        assert_eq!(swipe_gesture(1, 0.2, 2), Some(Gesture::HistoryForward));
        assert_eq!(swipe_gesture(1, -0.2, 0), Some(Gesture::HistoryBack));
        assert_eq!(swipe_gesture(1, -0.2, 3), None);
        assert_eq!(swipe_gesture(1, 0.2, 3), None);
        assert_eq!(swipe_gesture(2, 0.2, 2), None);

        // DockSwipe: 3- and 4-finger horizontal swipes stay Spaces, not browser history
        assert_eq!(dock_swipe_gesture(1, 0.4), Some(Gesture::SpaceRight));
        assert_eq!(dock_swipe_gesture(1, -0.4), Some(Gesture::SpaceLeft));

        // vertical Mission Control / App Exposé / Show Desktop unchanged
        assert_eq!(dock_swipe_gesture(2, 0.5), Some(Gesture::AppWindows));
        assert_eq!(dock_swipe_gesture(2, -0.5), Some(Gesture::Overview));
        assert_eq!(dock_swipe_gesture(3, 0.5), Some(Gesture::ShowDesktop));
    }

    #[test]
    fn raw_two_finger_swipe_ignores_small_and_diagonal_movement() {
        assert_eq!(mt_swipe_gesture(0.2, 0.01), Some(Gesture::HistoryBack));
        assert_eq!(mt_swipe_gesture(-0.2, 0.01), Some(Gesture::HistoryForward));
        assert_eq!(mt_swipe_gesture(0.1, 0.0), None);
        assert_eq!(mt_swipe_gesture(0.2, 0.12), None);
        assert_eq!(mt_swipe_gesture(0.0, 0.3), None);
    }

    #[test]
    fn two_finger_tracker_separates_history_from_scrolls_pinch_and_three_fingers() {
        let mut st = MtState::new();

        // clean two-finger swipe right -> HistoryBack at lift-off
        assert_eq!(st.update(2, Some(((0.30, 0.50), 0.12))), None);
        assert_eq!(st.update(2, Some(((0.55, 0.52), 0.13))), None);
        assert_eq!(st.update(0, None), Some(Gesture::HistoryBack));
        assert_eq!(st.touch_fingers(), 2);

        // clean two-finger swipe left -> HistoryForward at lift-off
        assert_eq!(st.update(2, Some(((0.60, 0.50), 0.12))), None);
        assert_eq!(st.update(2, Some(((0.35, 0.49), 0.12))), None);
        assert_eq!(st.update(0, None), Some(Gesture::HistoryForward));

        // three-finger swipe passes through 2 fingers on touchdown/lift-off: never fires history
        assert_eq!(st.update(2, Some(((0.30, 0.50), 0.12))), None);
        assert_eq!(st.update(3, None), None);
        assert_eq!(st.update(2, Some(((0.65, 0.50), 0.12))), None);
        assert_eq!(st.update(0, None), None);
        assert_eq!(st.touch_fingers(), 3);

        // vertical scroll down-then-up with horizontal drift: max_dy rejects it
        assert_eq!(st.update(2, Some(((0.30, 0.50), 0.12))), None);
        assert_eq!(st.update(2, Some(((0.40, 0.72), 0.12))), None);
        assert_eq!(st.update(2, Some(((0.52, 0.51), 0.12))), None);
        assert_eq!(st.update(0, None), None);

        // two-finger pinch whose centroid drifts horizontally: spread delta rejects it
        assert_eq!(st.update(2, Some(((0.34, 0.50), 0.08))), None);
        assert_eq!(st.update(2, Some(((0.54, 0.50), 0.48))), None);
        assert_eq!(st.update(0, None), None);

        // explicit rejection (HID_ZOOM) suppresses lift-off history
        assert_eq!(st.update(2, Some(((0.30, 0.50), 0.12))), None);
        st.reject();
        assert_eq!(st.update(2, Some(((0.60, 0.50), 0.12))), None);
        assert_eq!(st.update(0, None), None);
    }

    /// Two cursors come from an imbalanced hide count: one hide, one show, and never a show the count cannot pay.
    #[test]
    fn hides_and_shows_stay_balanced() {
        use std::cell::Cell;
        let mut h = Hides::default();
        // fake CoreGraphics: a show decrements the count and draws the cursor when it reaches zero
        let (visible, count, shown) = (Cell::new(true), Cell::new(0u32), Cell::new(0u32));
        assert!(
            h.want_hidden(visible.get()),
            "the first capture hides while it is drawn"
        );
        count.set(count.get() + 1);
        visible.set(false);
        assert!(
            !h.want_hidden(visible.get()),
            "a second start must not hide twice"
        );
        assert_eq!((h.want, h.owned), (true, 1));
        // the system draws it again and our count stays at 1: re-hide, now owed two shows
        visible.set(true);
        assert!(h.reassert(visible.get()));
        count.set(count.get() + 1);
        visible.set(false);
        assert!(
            !h.reassert(visible.get()),
            "still hidden by us: nothing to redo"
        );
        assert_eq!((h.owned, count.get()), (2, 2));
        // give back: show, re-check, show again; stop as soon as it is drawn (the second show reaches zero)
        let shows = h.want_visible(
            || visible.get(),
            || {
                count.set(count.get() - 1);
                visible.set(count.get() == 0);
                shown.set(shown.get() + 1);
            },
        );
        assert_eq!(
            (shows, shown.get(), count.get()),
            (2, 2, 0),
            "never a third show past zero"
        );
        assert_eq!((h.want, h.owned), (false, 0));
    }

    /// The count is one but we owe two (the system spent a hide): show once, see it drawn, stop. Showing twice
    /// would leave the count at -1, and the next session's single hide would then do nothing — duplicate cursor.
    #[test]
    fn a_spent_hide_is_not_shown_twice() {
        use std::cell::Cell;
        let mut h = Hides {
            want: true,
            owned: 2,
        };
        let (visible, count, shown) = (Cell::new(false), Cell::new(1u32), Cell::new(0u32));
        let shows = h.want_visible(
            || visible.get(),
            || {
                count.set(count.get() - 1);
                visible.set(count.get() == 0);
                shown.set(shown.get() + 1);
            },
        );
        assert_eq!(
            (shows, shown.get(), count.get(), visible.get()),
            (1, 1, 0, true)
        );
    }

    /// An already hidden cursor (a video, a game) is not ours to hide, and showing it is not ours either.
    #[test]
    fn someone_elses_hide_is_left_alone() {
        use std::cell::Cell;
        let mut h = Hides::default();
        let (visible, count, shown) = (Cell::new(false), Cell::new(1u32), Cell::new(0u32));
        assert!(
            !h.want_hidden(visible.get()),
            "already invisible: no hide of ours"
        );
        assert_eq!(h.owned, 0);
        let shows = h.want_visible(
            || visible.get(),
            || {
                count.set(count.get() - 1);
                visible.set(count.get() == 0);
                shown.set(shown.get() + 1);
            },
        );
        assert_eq!(
            (shows, shown.get(), count.get()),
            (0, 0, 1),
            "not ours to give back"
        );
    }
}
