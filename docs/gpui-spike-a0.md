# Tenkai GPUI A0 spike: go/no-go

Date: 2026-12-10. Machine: MacBook Pro (M3 Pro, built-in Liquid Retina XDR, one display), macOS with Xcode 27.2. Rust 1.100.1. Run from `crates/tenkai-app` in the `ghostex/64f4de7b` worktree.

**Verdict: GO.** Every A0 seam works on this Mac. The Windows target compiles (`cargo xwin check`, exit 0); the Windows-only behaviour is unverified because there is no Windows device here.

Screenshots are under `~/.local/share/ghostex/i/` (the exact paths are in each section below).

## What the skeleton contains

`crates/tenkai-app` is a single GPUI binary, no WebView:

- `main.rs`: Application, Accessory policy, actions/keybindings, tray, hotkey, event poll, overlay creation, demo-only capture hooks (`A0_DEMO=...`).
- `native.rs`: `tenkai_core::platform::OverlayWindow` implemented from GPUI's `raw_window_handle`, native drag-out, muda context menu, NSScreen geometry.
- `ui.rs`: the main window, the edge overlay, and Bintik.
- `assets/bintik-ready.png`: rasterized from `docs/mascot/ready.svg` (the SVG stays the source; see below).

Pins: `gpui =0.3.0`, `gpui_platform =0.3.0` (also required), `tray-icon 0.28`, `muda 0.22`, `global-hotkey 0.11`, `raw-window-handle 0.6`.

## Proof points

### 1. Main window, close-to-menu-bar, Quit

- `WindowOptions { titlebar: transparent, window_background: Transparent, window_decorations: Some(Client) }`, an Accessory app (`Application::with_windowing(WindowingRequest::Headless)`), native traffic lights at `traffic_light_position`.
- Custom title strip is `WindowControlArea::Drag`; the close light, the Hide button, `Cmd+W` and `Cmd+Q` all remove the window (`window.remove_window()`), not the app. The tray/hotkey recreates it.
- Accessory means no Dock icon: `System Events` lists `tenkai-app` as background-only, and the menu bar keeps the previous app's menus.
- **Dock Quit:** an Accessory app has no Dock icon, so there is no Dock Quit to intercept. The Regular-policy demo used for automation would show a Dock icon; we deliberately do **not** intercept `applicationShouldTerminate`, so logout/restart/shutdown are never blocked.
- The only exit is **Quit Tenkai** in the tray menu. Verified by clicking it: the process exited.
- `Cmd+Q` verified with a real key event: the window disappeared, the process stayed alive, and the hotkey reopened it.

Screenshots: `A0-01-main-top.png` (transparent window, custom title, Bintik), `A0-02-hidden.png` (window gone, overlay still there, no Dock icon).

### 2. Edge PopUp overlay, click-through

- A second window: `WindowKind::PopUp`, `focus: false`, `show: true`, `window_background: Transparent`, placed at the right edge of the target display (a second display is used when one exists; none is connected here).
- After creation, `NativeWindow::from_window` reads the AppKit pointer via `raw_window_handle`, implements `tenkai_core::platform::OverlayWindow`, and calls `platform::engine().prepare_overlay(...)`.
- The click-through flag is read back from the NSWindow in the UI: `ignoresMouseEvents = Some(true)`.
- The overlay survives the main window closing and is created with `NonactivatingPanel`, so it does not take focus.
- **Multi-monitor finding:** GPUI 0.3.0's macOS `PlatformDisplay::bounds()` returns origin `(0,0)` for every display, and `CGDisplayBounds` sizes in points. For S6, place overlays from `NSScreen` frames (as `native::screens()` does), not `cx.displays()`. A second display was not available, so mixed-display placement is unverified.

Screenshots: `A0-03-overlay.png`, `A0-02-hidden.png`.

### 3. Tray icon + muda menu

- `tray-icon` 0.28 with the existing `crates/tenkai-app/assets/icons/tray@2x.png` as a template image, and a `muda` menu: **Open Tenkai**, separator, **Quit Tenkai**.
- Menu events are drained on the GPUI main loop every 100 ms; there is no cross-thread app-state access from Cocoa callbacks.
- Verified both by opening the menu through the status item and by the demo hook; Quit exits.
- **Notch caveat on this Mac:** the status item's frame is `x ≈ 2060 physical (1028 pt), y = 0`, which lands under the notch/Dynamic Island overlay on this display, so the glyph is not visible in the menu-bar screenshot. The menu still opens from that rect. On a Mac without that overlay it should be visible; the app-level evidence is `TrayIcon::rect()`.

Screenshots: `A0-04-tray-menu.png` (menu anchored in the menu bar), `A0-04-tray-menu-window.png` (close-up), `A0-02-menubar.png` (full menu bar).

### 4. Global hotkey

- `global-hotkey` 0.11, `Ctrl+Alt+V`, registered on the main thread.
- Exercised with a synthetic HID key event from another process: the counter went to 1 and the window reopened.

Screenshot: `A0-05-hotkey-full.png` (also shows the transparent window over the desktop and the "pressed 1 time(s)" state).

### 5. File picker

- `cx.prompt_for_paths(PathPromptOptions { files, directories, multiple, prompt })` opens the native NSOpenPanel. Cancel returns `Ok(None)`; the result is written to the window state.

Screenshot: `A0-06-picker-window.png`.

### 6. Native drag-out

- The "Drag this file out (native promise)" tile calls `tenkai_core::platform::drag_start(&NativeWindow, batch, [Promised])` from `on_mouse_down`; the macOS path builds an `NSFilePromiseProvider` from the GPUI `NSView` and the current mouse event.
- A real drag from the GPUI window to a Finder Desktop window wrote `~/Desktop/Tenkai A0 drag.txt` (59 bytes, afterwards deleted). The drag image is visible mid-flight.

Screenshots: `A0-08-drag.png` (native drag session in flight), `A0-08-drag-dropped.png` (file written on the Desktop).

### 7. Physical vs logical pixels on this Mac

Measured by the app (also shown in the window):

| Space | Value |
|---|---|
| AppKit / GPUI logical display | 1800 × 1169 pt, origin (0,0), backing scale 2.0 |
| KVM physical (primary top-left = 0,0) | 3600 × 2338 px |
| Main window, logical | 940 × 800 at (72,96) pt |
| Main window, physical | 1880 × 1600 at (144,192) px |

Mapping: `physical = logical × backingScaleFactor`, with AppKit's bottom-left frame flipped to a top-left origin over the primary display height. `native::screens()` does the flip and `ScreenInfo::physical()` does the multiply; a unit test (`cargo test -p tenkai-app`) pins the arithmetic.

Screenshots: `A0-01-main.png` (display card and KVM note), `A0-01-main-top.png` (window scale/transparency).

## Bintik

`docs/mascot/ready.svg` is the source. GPUI's `svg()` element paints only a monochrome alpha mask, so the coloured mascot is rasterized to `crates/tenkai-app/assets/bintik-ready.png` with `crates/tenkai-app/assets/rasterize-mascot.swift` (AppKit/NSImage) and drawn with `img()`. The PNG is checked in so the build has no rasterizer dependency; regenerate with:

```sh
swift crates/tenkai-app/assets/rasterize-mascot.swift docs/mascot/ready.svg crates/tenkai-app/assets/bintik-ready.png
```

## Workarounds and findings

1. **`gpui_platform` is required.** The plan says "gpui only", but 0.3.0's `Application` has no platform constructor; use `gpui_platform::application()` as the examples do. It is the same published release.
2. **Metal Toolchain was missing** (`xcodebuild -downloadComponent MetalToolchain` is the fix). A0 builds with `gpui_platform`'s `runtime_shaders` feature, which compiles the shaders at runtime. For shipping, install the Metal toolchain in CI/release and drop `runtime_shaders`, so a shader compile cannot fail at launch.
3. **SVG is monochrome.** `svg()` renders an alpha mask tinted by `text_color`; it cannot draw multi-colour artwork. Rasterize Bintik (above) or draw primitives.
4. **`Window::window_handle()` is ambiguous.** The inherent method returns `AnyWindowHandle`; use `HasWindowHandle::window_handle(window)` for the raw handle.
5. **macOS display bounds origin is lost** in `PlatformDisplay::bounds()` (always 0,0). Use NSScreen.
6. **Accessory windows and synthetic clicks:** an inactive Accessory window does not become key from an automated click, so the screenshots that need real clicks (picker, context menu, drag) run through the demo-only `A0_DEMO=context|drag|interactive` hook, which flips to `ActivationPolicy::Regular` for the capture. Normal use goes through the tray/hotkey and is unaffected. This is a capture workaround, not a product decision.
7. **muda context menu needs an active app.** It works once the demo hook activates the window; no failure in normal user-driven use.
8. **No `Window::hide()`.** Hide is `remove_window()`; the app, tray, hotkey and overlay keep running. The main view's state is lost on reopen in A0; A2 will keep state in the Core/`AppState` entity.

## Windows

`cargo xwin check -p tenkai-app --target x86_64-pc-windows-msvc` exits 0 (cargo-xwin, brew llvm). Verified only that the target compiles; **not** verified on a Windows device:

- transparent PopUp window on a second monitor, mixed DPI;
- click-through (the Win32 implementation sets `WS_EX_TRANSPARENT`; tenkai-core's Windows engine also toggles its own styles);
- tray icon/menu rendering and the no-taskbar PopUp;
- global hotkey;
- file picker;
- native drag-out (`tenkai-core::platform::drag_start_files` / `vdrag_windows`);
- the physical↔logical mapping on a Windows desktop, and `WindowControlArea` Snap Layouts.

The tray-menu screenshot hook (`performClick` on `NSStatusItem`) is macOS-only; on Windows the user clicks the notification-area icon, which opens the same muda menu.

## Blockers

None for A0. Go for A1/A2/S6, with the display-origin and SVG findings above folded into S6/S3.

## Commands used

```sh
cargo build -p tenkai-app
cargo clippy -p tenkai-app --all-targets
cargo test -p tenkai-app
cargo xwin check -p tenkai-app --target x86_64-pc-windows-msvc
```

`cargo` is not on this machine's PATH; it lives in `~/.rustup/toolchains/stable-aarch64-apple-darwin/bin/` and `cargo-xwin` in `~/.cargo/bin/`.
