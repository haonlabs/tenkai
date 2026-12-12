//! The OS seams A0 has to prove: raw window handles for tenkai-core's
//! `OverlayWindow`, native drag-out, a muda context menu, and the screen
//! geometry needed to map GPUI logical pixels onto KVM physical pixels.

use std::ffi::c_void;
use std::path::Path;

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tenkai_core::platform::{OverlayWindow, drag_start};

/// One GPUI window's native handles, captured once at creation. tenkai-core's
/// platform layer only ever needs these pointers, exactly like the Tauri host
/// passes its `WebviewWindow`'s.
#[derive(Clone, Copy)]
pub struct NativeWindow {
    #[cfg(target_os = "macos")]
    ns_view: *mut c_void,
    #[cfg(target_os = "macos")]
    ns_window: *mut c_void,
    #[cfg(target_os = "windows")]
    hwnd: isize,
}

// The handles stay on the main thread with the window that owns them.

// The rest (`describe`, the click-through read-back, drag-out, the context menu) is proven by A0 and
// used by S6/I1/S9; keeping it here avoids re-deriving the ObjC calls when those land.
#[allow(dead_code)]
impl NativeWindow {
    pub fn null() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            ns_view: std::ptr::null_mut(),
            #[cfg(target_os = "macos")]
            ns_window: std::ptr::null_mut(),
            #[cfg(target_os = "windows")]
            hwnd: 0,
        }
    }

    pub fn is_null(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.ns_view.is_null()
        }
        #[cfg(target_os = "windows")]
        {
            self.hwnd == 0
        }
    }

    pub fn describe(&self) -> String {
        #[cfg(target_os = "macos")]
        {
            format!("NSWindow {:p}", self.ns_window)
        }
        #[cfg(target_os = "windows")]
        {
            format!("HWND {:#x}", self.hwnd)
        }
    }

    pub fn from_window(window: &Window) -> Result<Self, String> {
        let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
        match handle.as_raw() {
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(h) => {
                let ns_view = h.ns_view.as_ptr();
                let ns_window: *mut objc2::runtime::AnyObject =
                    unsafe { objc2::msg_send![ns_view as *mut objc2::runtime::AnyObject, window] };
                if ns_window.is_null() {
                    return Err("GPUI's NSView has no NSWindow yet".into());
                }
                Ok(Self {
                    ns_view,
                    ns_window: ns_window as *mut c_void,
                })
            }
            #[cfg(target_os = "windows")]
            RawWindowHandle::Win32(h) => Ok(Self { hwnd: h.hwnd.get() }),
            other => Err(format!("unsupported raw window handle: {other:?}")),
        }
    }

    /// Read back what the OS thinks, so a screenshot can prove the flag and
    /// not only our own bookkeeping.
    pub fn ignores_mouse_events(&self) -> Option<bool> {
        if self.is_null() {
            return None;
        }
        #[cfg(target_os = "macos")]
        {
            let ns = self.ns_window as *mut objc2::runtime::AnyObject;
            let yes: objc2::runtime::Bool = unsafe { objc2::msg_send![ns, ignoresMouseEvents] };
            Some(yes.as_bool())
        }
        #[cfg(target_os = "windows")]
        {
            const GWL_EXSTYLE: i32 = -20;
            unsafe extern "system" {
                fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
            }
            let style = unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) };
            Some(
                (style & (WS_EX_LAYERED | WS_EX_TRANSPARENT))
                    == (WS_EX_LAYERED | WS_EX_TRANSPARENT),
            )
        }
    }

    /// Start tenkai-core's native file-promise drag. Must run from a mouse-down
    /// event: macOS builds the drag session from the current NSEvent.
    pub fn start_drag(&self, file: &Path) -> Result<(), String> {
        if self.is_null() {
            return Err("no native window handle".into());
        }
        let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
        let promised = tenkai_core::network::transfer::Promised {
            name: file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: file.to_path_buf(),
            size,
        };
        drag_start(self, u64::MAX, vec![promised])
    }

    pub fn show_context_menu_at(&self, menu: &muda::Menu, x: f32, y: f32) -> bool {
        if self.is_null() {
            return false;
        }
        let position =
            muda::dpi::Position::Logical(muda::dpi::LogicalPosition::new(x as f64, y as f64));
        #[cfg(target_os = "macos")]
        unsafe {
            use muda::ContextMenu as _;
            menu.show_context_menu_for_nsview(self.ns_view, Some(position))
        }
        #[cfg(target_os = "windows")]
        unsafe {
            use muda::ContextMenu as _;
            menu.show_context_menu_for_hwnd(self.hwnd, Some(position))
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (self, menu, position);
            false
        }
    }

    pub fn show_context_menu(&self, menu: &muda::Menu) -> bool {
        if self.is_null() {
            return false;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            use muda::ContextMenu as _;
            menu.show_context_menu_for_nsview(self.ns_view, None)
        }
        #[cfg(target_os = "windows")]
        unsafe {
            use muda::ContextMenu as _;
            menu.show_context_menu_for_hwnd(self.hwnd, None)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (self, menu);
            false
        }
    }
}

/// Windows extended styles for a click-through overlay: the transparent bit alone only changes
/// painting order, and hit testing still delivers clicks to a top-level window that is not also
/// layered ("Layered Windows", Win32). The layer is added only while click-through is on, so an
/// overlay that catches a dragged file draws through its normal DirectComposition path.
#[allow(dead_code)]
const WS_EX_TRANSPARENT: isize = 0x20;
#[allow(dead_code)]
const WS_EX_LAYERED: isize = 0x0008_0000;

#[allow(dead_code)]
fn click_through_exstyle(style: isize, ignore: bool) -> isize {
    let style = style & !(WS_EX_LAYERED | WS_EX_TRANSPARENT);
    if ignore {
        style | WS_EX_LAYERED | WS_EX_TRANSPARENT
    } else {
        style
    }
}

impl OverlayWindow for NativeWindow {
    fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        unsafe {
            let ns = self.ns_window as *mut objc2::runtime::AnyObject;
            let _: () = objc2::msg_send![ns, setIgnoresMouseEvents: ignore];
        }
        #[cfg(target_os = "windows")]
        unsafe {
            const GWL_EXSTYLE: i32 = -20;
            const LWA_ALPHA: u32 = 0x02;
            unsafe extern "system" {
                fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
                fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
                fn SetLayeredWindowAttributes(
                    hwnd: isize,
                    color_key: u32,
                    alpha: u8,
                    flags: u32,
                ) -> i32;
            }
            let before = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let after = click_through_exstyle(before, ignore);
            if after != before {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, after);
                // A window that just became layered is invisible until it has an alpha; 255
                // keeps the DirectComposition content exactly as drawn.
                if ignore
                    && after & WS_EX_LAYERED != 0
                    && SetLayeredWindowAttributes(self.hwnd, 0, 255, LWA_ALPHA) == 0
                {
                    tenkai_core::journal!(
                        "overlay {}: layered window has no alpha: {}",
                        self.describe(),
                        std::io::Error::last_os_error()
                    );
                }
                // once per change, so a user's log proves what Windows actually has
                tenkai_core::journal!(
                    "overlay {}: click-through {ignore}, exstyle {:#x}",
                    self.describe(),
                    GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE)
                );
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn ns_window(&self) -> Result<*mut c_void, String> {
        Ok(self.ns_window)
    }

    #[cfg(target_os = "macos")]
    fn ns_view(&self) -> Result<*mut c_void, String> {
        Ok(self.ns_view)
    }

    #[cfg(target_os = "windows")]
    fn hwnd(&self) -> Result<*mut c_void, String> {
        Ok(self.hwnd as *mut c_void)
    }
}

/// A display as both AppKit and GPUI see it. AppKit frames are logical points
/// with the origin at the primary screen's bottom-left; GPUI windows use a
/// top-left origin, so the frame here is already flipped.
#[derive(Clone, Debug)]
// `name`, `index` and `main` are printed by the display card in Home/About; placement needs only the frame.
#[allow(dead_code)]
pub struct ScreenInfo {
    pub index: usize,
    pub name: String,
    pub origin_x: f64,
    pub origin_y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub main: bool,
}

impl ScreenInfo {
    /// KVM space is physical pixels with the primary display's top-left at
    /// (0,0). AppKit's logical points multiply by the backing scale.
    pub fn physical(&self, origin_x: f64, origin_y: f64) -> (f64, f64, f64, f64) {
        (
            (self.origin_x + origin_x) * self.scale,
            (self.origin_y + origin_y) * self.scale,
            self.width * self.scale,
            self.height * self.scale,
        )
    }

    /// This display's frame in global physical px, as `Rect` (KVM space).
    pub fn rect(&self) -> tenkai_core::platform::Rect {
        let (x, y, w, h) = self.physical(0.0, 0.0);
        tenkai_core::platform::Rect { x, y, w, h }
    }

    /// A physical rect on this display, in the logical points GPUI windows use.
    pub fn to_logical(&self, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
        let (sx, sy, _, _) = self.physical(0.0, 0.0);
        (
            self.origin_x + (x - sx) / self.scale,
            self.origin_y + (y - sy) / self.scale,
            w / self.scale,
            h / self.scale,
        )
    }
}

pub fn screens() -> Vec<ScreenInfo> {
    #[cfg(target_os = "macos")]
    unsafe {
        use objc2::runtime::AnyObject;
        let screens: *mut AnyObject = objc2::msg_send![objc2::class!(NSScreen), screens];
        let count: usize = objc2::msg_send![screens, count];
        let mut raw = Vec::new();
        for i in 0..count {
            let screen: *mut AnyObject = objc2::msg_send![screens, objectAtIndex: i];
            let frame: objc2_foundation::NSRect = objc2::msg_send![screen, frame];
            let scale: f64 = objc2::msg_send![screen, backingScaleFactor];
            let name: *mut AnyObject = objc2::msg_send![screen, localizedName];
            let name_ptr: *const std::os::raw::c_char = if name.is_null() {
                std::ptr::null()
            } else {
                objc2::msg_send![name, UTF8String]
            };
            let name = if name_ptr.is_null() {
                format!("Display {i}")
            } else {
                std::ffi::CStr::from_ptr(name_ptr)
                    .to_string_lossy()
                    .into_owned()
            };
            raw.push((frame, scale, name));
        }
        let primary_height = raw.first().map(|(f, _, _)| f.size.height).unwrap_or(0.0);
        raw.into_iter()
            .enumerate()
            .map(|(index, (frame, scale, name))| ScreenInfo {
                index,
                name,
                origin_x: frame.origin.x,
                origin_y: primary_height - (frame.origin.y + frame.size.height),
                width: frame.size.width,
                height: frame.size.height,
                scale,
                main: index == 0,
            })
            .collect()
    }
    #[cfg(target_os = "windows")]
    {
        screens_windows()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Vec::new()
    }
}

/// Windows monitors in physical pixels (`EnumDisplayMonitors`) plus each one's effective DPI.
/// Coordinates from `rcMonitor` are already KVM space (primary top-left at 0,0), which is what
/// `ScreenInfo::physical` should hand back; the logical fields divide by the per-monitor scale.
#[cfg(target_os = "windows")]
fn screens_windows() -> Vec<ScreenInfo> {
    use windows_sys::Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    };

    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> windows_sys::core::BOOL {
        unsafe {
            let out = &mut *(data as *mut Vec<(i32, i32, i32, i32, u32)>);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return 1;
            }
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            let dpi = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0
                && dpi_x > 0
            {
                dpi_x
            } else {
                96
            };
            let r = info.rcMonitor;
            out.push((r.left, r.top, r.right, r.bottom, dpi));
        }
        1
    }

    let mut raw: Vec<(i32, i32, i32, i32, u32)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            &mut raw as *mut _ as LPARAM,
        );
    }
    // primary (origin 0,0) first, then left-to-right, top-to-bottom: `screens()[0]` is the main one
    raw.sort_by_key(|(l, t, ..)| ((*l != 0 || *t != 0) as u8, *l, *t));
    raw.into_iter()
        .enumerate()
        .map(|(index, (left, top, right, bottom, dpi))| {
            let scale = (dpi as f64 / 96.0).max(0.1);
            ScreenInfo {
                index,
                name: format!("Display {}", index + 1),
                origin_x: left as f64 / scale,
                origin_y: top as f64 / scale,
                width: (right - left).max(1) as f64 / scale,
                height: (bottom - top).max(1) as f64 / scale,
                scale,
                main: index == 0,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{WS_EX_LAYERED, WS_EX_TRANSPARENT, click_through_exstyle};

    const WS_EX_TOPMOST: isize = 0x8;
    const WS_EX_NOREDIRECTIONBITMAP: isize = 0x20_0000;

    #[test]
    fn click_through_sets_layered_with_transparent() {
        let style = click_through_exstyle(WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, true);
        assert_eq!(
            style & (WS_EX_LAYERED | WS_EX_TRANSPARENT),
            WS_EX_LAYERED | WS_EX_TRANSPARENT
        );
        // unrelated bits (topmost, GPUI's DirectComposition swapchain) survive untouched
        assert_eq!(
            style & (WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP),
            WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP
        );
    }

    #[test]
    fn catching_input_clears_both_bits_again() {
        let click_through = click_through_exstyle(0, true);
        assert_eq!(
            click_through_exstyle(click_through, false) & (WS_EX_LAYERED | WS_EX_TRANSPARENT),
            0
        );
        assert_eq!(click_through_exstyle(0, false), 0);
    }
}
