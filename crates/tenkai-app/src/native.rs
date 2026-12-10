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
            RawWindowHandle::Win32(h) => Ok(Self {
                hwnd: h.hwnd.get() as isize,
            }),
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
            let _ = self;
            None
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

    /// Move and size the window from a GPUI logical frame (top-left origin, points).
    /// Overlay windows are placed this way because `gpui` 0.3 can set a window's size
    /// but not its position.
    pub fn set_logical_frame(&self, x: f64, y: f64, w: f64, h: f64) {
        if self.is_null() {
            return;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            // AppKit frames are bottom-left, with the primary screen's origin at (0,0)
            let main_height = screens().first().map(|s| s.height).unwrap_or(0.0);
            let frame = objc2_foundation::NSRect::new(
                objc2_foundation::NSPoint::new(x, main_height - (y + h)),
                objc2_foundation::NSSize::new(w, h),
            );
            let ns = self.ns_window as *mut objc2::runtime::AnyObject;
            let _: () = objc2::msg_send![ns, setFrame: frame, display: true];
        }
        #[cfg(not(target_os = "macos"))]
        {
            // Windows overlay placement lands with S6, which enumerates its monitors.
            let _ = (self, x, y, w, h);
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
            const WS_EX_TRANSPARENT: isize = 0x20;
            unsafe extern "system" {
                fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
                fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
            }
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let style = if ignore {
                style | WS_EX_TRANSPARENT
            } else {
                style & !WS_EX_TRANSPARENT
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style);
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
        (self.origin_x + (x - sx) / self.scale, self.origin_y + (y - sy) / self.scale, w / self.scale, h / self.scale)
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
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}
