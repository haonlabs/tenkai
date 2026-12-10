//! Tenkai A0: a go/no-go GPUI skeleton. Pure Rust, no WebView.
//!
//! Run with `cargo run -p tenkai-app`. It is an Accessory app: no Dock icon,
//! a menu-bar icon instead. Closing the window (red light, Cmd+W, Cmd+Q) only
//! removes the window; Quit in the menu-bar menu is the one exit. Logout,
//! restart and shutdown are never intercepted.

mod native;
mod spike;
// The update prompt (S11) will call this; until then only the debug-only
// TENKAI_UPDATE hook below does, so a release build would call it dead.
#[allow(dead_code)]
mod updater;

use std::cell::RefCell;
use std::time::Duration;

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;

use spike::{MainView, OverlayView, SpikeState};

actions!(tenkai, [HideMain, OpenTray, ShowContext]);

thread_local! {
    static STATE: RefCell<Option<Entity<SpikeState>>> = const { RefCell::new(None) };
    static TRAY: RefCell<Option<tray_icon::TrayIcon>> = const { RefCell::new(None) };
    static HOTKEY: RefCell<Option<global_hotkey::GlobalHotKeyManager>> = const { RefCell::new(None) };
    static CONTEXT_MENU: RefCell<Option<muda::Menu>> = const { RefCell::new(None) };
    static MAIN_NATIVE: RefCell<Option<native::NativeWindow>> = const { RefCell::new(None) };
}

fn state() -> Entity<SpikeState> {
    STATE
        .with(|s| s.borrow().clone())
        .expect("SpikeState is created at launch")
}

pub fn with_context_menu<R>(f: impl FnOnce(&muda::Menu) -> R) -> R {
    CONTEXT_MENU.with(|m| {
        let m = m.borrow();
        f(m.as_ref().expect("context menu is created at launch"))
    })
}

fn note(cx: &mut App, text: impl Into<String>) {
    let state = state();
    let text = text.into();
    state.update(cx, |s, cx| {
        s.last_event = text;
        cx.notify();
    });
}

fn main() {
    env_logger::init();

    let app = application()
        // macOS headless == ActivationPolicy::Accessory: no Dock icon, no app
        // menu. The GPUI run loop is still windowed, so windows work.
        .with_windowing(WindowingRequest::Headless)
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(());

    app.on_reopen(open_main_window);
    app.on_open_urls(|urls| {
        log::info!("open urls: {urls:?}");
    });

    app.run(|cx| {
        let state = cx.new(|_| SpikeState::default());
        STATE.with(|s| s.borrow_mut().replace(state.clone()));
        state.update(cx, |s, _| {
            s.screens = native::screens();
        });

        cx.bind_keys([
            KeyBinding::new("cmd-q", HideMain, None),
            KeyBinding::new("cmd-w", HideMain, None),
            KeyBinding::new("ctrl-q", HideMain, None),
            KeyBinding::new("cmd-shift-t", OpenTray, None),
            KeyBinding::new("ctrl-shift-t", OpenTray, None),
            KeyBinding::new("cmd-shift-m", ShowContext, None),
            KeyBinding::new("ctrl-shift-m", ShowContext, None),
        ]);

        if let Err(e) = setup_context_menu() {
            note(cx, format!("context menu setup failed: {e}"));
        }
        match setup_tray() {
            Ok(rect) => note(cx, format!("tray-icon ready (muda menu); rect {rect:?}")),
            Err(e) => note(cx, format!("tray setup failed: {e}")),
        }
        match setup_hotkey() {
            Ok(()) => note(cx, "global-hotkey Ctrl+Alt+V registered"),
            Err(e) => note(cx, format!("global-hotkey failed: {e}")),
        }

        // U1 only wires the updater to the environment so a local feed can
        // drive a real update before S11 adds the prompt. Debug builds only:
        // a release build must not accept update configuration from its
        // environment. The download is blocking, hence the thread.
        #[cfg(debug_assertions)]
        if let Ok(mode) = std::env::var("TENKAI_UPDATE") {
            std::thread::spawn(move || {
                let result = match mode.as_str() {
                    "check" => updater::check().map(|update| {
                        match update {
                            Some(update) => eprintln!(
                                "update available: {} ({})",
                                update.version,
                                update.notes.as_deref().unwrap_or("no notes")
                            ),
                            None => eprintln!("up to date"),
                        }
                        None
                    }),
                    "install" => updater::check_and_install(|done, total| {
                        eprintln!(
                            "update: {done} bytes{}",
                            total.map(|t| format!(" / {t}")).unwrap_or_default()
                        );
                    }),
                    other => Err(format!("unknown TENKAI_UPDATE={other}")),
                };
                if let Err(e) = result {
                    eprintln!("update failed: {e}");
                }
            });
        }

        // One main-thread poll loop forwards Cocoa menu/tray/hotkey callbacks
        // into GPUI. tray-icon and muda deliver on the main run loop, so this
        // avoids touching app state from inside a platform callback.
        let state_for_poll = state.clone();
        cx.spawn(async move |cx| {
            let mut last_hotkey = 0u32;
            let mut last_frame: Option<String> = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;

                let mut open = false;
                let mut quit = false;
                let mut events = Vec::new();

                while let Ok(event) = muda::MenuEvent::receiver().try_recv() {
                    let id = event.id.as_ref().to_string();
                    match id.as_str() {
                        "quit" => quit = true,
                        "open" => open = true,
                        other => events.push(format!("muda: {other}")),
                    }
                }
                while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                    if let tray_icon::TrayIconEvent::Click {
                        button: tray_icon::MouseButton::Left,
                        button_state: tray_icon::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        open = true;
                    }
                }
                while let Ok(event) = global_hotkey::GlobalHotKeyEvent::receiver().try_recv() {
                    if event.state == global_hotkey::HotKeyState::Pressed {
                        last_hotkey = last_hotkey.wrapping_add(1);
                        open = true;
                        events.push(format!("global-hotkey Ctrl+Alt+V; press #{last_hotkey}"));
                    }
                }

                let tray_rect = TRAY.with(|t| t.borrow().as_ref().and_then(|t| t.rect()));
                let tray_rect = tray_rect.map(|r| format!("{:?}", r.position));

                let changed = !events.is_empty() || last_frame != tray_rect;
                if changed {
                    last_frame = tray_rect.clone();
                    let events = events.clone();
                    state_for_poll.update(cx, |s, cx| {
                        s.hotkey_presses = last_hotkey.max(s.hotkey_presses);
                        if let Some(rect) = tray_rect {
                            s.tray_rect = rect;
                        }
                        if !events.is_empty() {
                            s.last_event = events.join(" · ");
                        }
                        if open {
                            s.app_hidden_once = true;
                        }
                        cx.notify();
                    });
                }

                if quit {
                    cx.update(|cx| cx.quit());
                    break;
                }
                if open {
                    cx.update(open_main_window);
                }
            }
        })
        .detach();

        // Spike-only screenshot hooks: A0_DEMO=tray|context|picker opens one
        // proof a few seconds after launch, so a capture does not need to fight
        // the window manager for focus.
        if let Ok(demo) = std::env::var("A0_DEMO") {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                match demo.as_str() {
                    "tray" => cx.update(|_cx| open_tray_menu()),
                    "context" | "drag" | "interactive" => {
                        // Demo only: an Accessory app's window does not take key
                        // focus from an automated click, so flip to Regular
                        // for the interactive capture.
                        cx.update(|cx| {
                            cx.set_activation_policy(ActivationPolicy::Regular);
                            cx.activate(true);
                            if let Some(handle) = cx
                                .windows()
                                .into_iter()
                                .find(|h| h.root_entity_type_name().contains("MainView"))
                            {
                                handle
                                    .update(cx, |_, window, _| window.activate_window())
                                    .ok();
                            }
                        });
                        cx.background_executor()
                            .timer(Duration::from_millis(600))
                            .await;
                        if demo == "interactive" {
                            // activated only: used by the drag-out capture
                        } else if demo == "context" {
                            MAIN_NATIVE.with(|main| {
                                if let Some(main) = main.borrow().as_ref() {
                                    let shown = with_context_menu(|menu| {
                                        main.show_context_menu_at(menu, 420.0, 300.0)
                                    });
                                    eprintln!("demo context menu returned {shown}");
                                }
                            });
                        } else {
                            MAIN_NATIVE.with(|main| {
                                if let Some(main) = main.borrow().as_ref() {
                                    let file = native::drag_demo_file();
                                    if let Err(e) = main.start_drag(&file) {
                                        eprintln!("demo drag failed: {e}");
                                    }
                                }
                            });
                        }
                    }
                    "hide" => {
                        cx.update(|cx| {
                            if let Some(handle) = cx
                                .windows()
                                .into_iter()
                                .find(|h| h.root_entity_type_name().contains("MainView"))
                            {
                                handle
                                    .update(cx, |_, window, _| window.remove_window())
                                    .ok();
                            }
                        });
                    }
                    "picker" => {
                        let receiver = cx.update(|cx| {
                            cx.prompt_for_paths(PathPromptOptions {
                                files: true,
                                directories: true,
                                multiple: true,
                                prompt: Some("A0 picker (env hook)".into()),
                            })
                        });
                        cx.spawn(async move |_cx| {
                            let _ = receiver.await;
                        })
                        .detach();
                    }
                    _ => {}
                }
            })
            .detach();
        }

        // The overlay is a separate PopUp window; place it after the first
        // frame so NSScreen geometry is final.
        cx.spawn(async move |cx| {
            let screens = native::screens();
            let target = screens.iter().find(|s| !s.main).or_else(|| screens.first());
            let (x, y, h) = match target {
                Some(s) => (s.origin_x + s.width - 230.0, s.origin_y, s.height),
                None => (1200.0, 0.0, 900.0),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(x as f32), px(y as f32)),
                    size(px(230.), px(h as f32)),
                ))),
                titlebar: None,
                focus: false,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };
            let result = cx
                .open_window(options, |_window, cx| cx.new(|_| OverlayView::new()))
                .await;
            match result {
                Ok(handle) => {
                    cx.update(|cx| {
                        handle
                            .update(cx, |_view, window, cx| {
                                let native = match native::NativeWindow::from_window(window) {
                                    Ok(native) => native,
                                    Err(e) => {
                                        note(cx, format!("overlay raw handle failed: {e}"));
                                        return;
                                    }
                                };
                                let engine = tenkai_core::platform::engine();
                                let prepared = engine.prepare_overlay(&native);
                                let click_through = native.ignores_mouse_events();
                                state_update(cx, |s| {
                                    s.overlay_click_through = click_through;
                                    s.overlay_handles = native.describe();
                                    if let Err(e) = prepared {
                                        s.last_event = format!("prepare_overlay failed: {e}");
                                    }
                                });
                            })
                            .ok();
                    });
                }
                Err(e) => cx.update(|cx| note(cx, format!("overlay window failed: {e}"))),
            }

            cx.update(open_main_window);
        })
        .detach();
    });
}

/// Open the tray's own muda menu without needing a visible menu bar. This is
/// the same `NSStatusBarButton` click the OS performs; it proves the tray menu
/// works even when another app covers the menu bar.
pub fn open_tray_menu() {
    #[cfg(target_os = "macos")]
    TRAY.with(|tray| {
        let tray = tray.borrow();
        let Some(tray) = tray.as_ref() else { return };
        let Some(item) = tray.ns_status_item() else { return };
        let item_ptr: *mut objc2::runtime::AnyObject = (&**item as *const _ as *mut std::ffi::c_void).cast();
        unsafe {
            let button: *mut objc2::runtime::AnyObject = objc2::msg_send![item_ptr, button];
            if !button.is_null() {
                let _: () = objc2::msg_send![button, performClick: std::ptr::null_mut::<objc2::runtime::AnyObject>()];
            }
        }
    });
    #[cfg(target_os = "windows")]
    {
        // On Windows the menu is attached to the notification-area icon; the
        // tray-icon crate exposes no programmatic click, so the A0 action is a
        // no-op there. Clicking the icon opens the same menu.
    }
}

fn state_update(cx: &mut App, f: impl FnOnce(&mut SpikeState)) {
    let state = state();
    state.update(cx, |s, cx| {
        f(s);
        cx.notify();
    });
}

fn open_main_window(cx: &mut App) {
    let existing = cx
        .windows()
        .into_iter()
        .find(|h| h.root_entity_type_name().contains("MainView"));
    if let Some(handle) = existing {
        cx.activate(true);
        handle
            .update(cx, |_, window, _| window.activate_window())
            .ok();
        return;
    }
    state_update(cx, |s| s.app_hidden_once = true);

    let state = state();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(72.), px(96.)),
            size(px(940.), px(800.)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Tenkai".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(18.))),
        }),
        window_background: WindowBackgroundAppearance::Transparent,
        window_min_size: Some(size(px(760.), px(560.))),
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    cx.spawn(async move |cx| {
        let opened = cx
            .open_window(options, move |window, cx| {
                let native = native::NativeWindow::from_window(window).unwrap_or_else(|e| {
                    eprintln!("main window has no raw handle: {e}");
                    native::NativeWindow::null()
                });
                MAIN_NATIVE.with(|main| {
                    *main.borrow_mut() = Some(
                        native::NativeWindow::from_window(window)
                            .unwrap_or_else(|_| native::NativeWindow::null()),
                    );
                });
                let bounds = window.bounds();
                let scale = window.scale_factor();
                cx.new(|cx| MainView::new(state.clone(), native, bounds, scale, window, cx))
            })
            .await;
        match opened {
            Ok(handle) => {
                cx.update(|cx| cx.activate(true));
                handle
                    .update(cx, |_, window, _| window.activate_window())
                    .ok();
            }
            Err(e) => eprintln!("main window failed: {e}"),
        }
    })
    .detach();
}

fn setup_context_menu() -> Result<(), String> {
    let menu = muda::Menu::new();
    menu.append_items(&[
        &muda::MenuItem::with_id("ctx-copy", "Copy device name", true, None),
        &muda::MenuItem::with_id("ctx-forget", "Forget device…", true, None),
    ])
    .map_err(|e| e.to_string())?;
    CONTEXT_MENU.with(|m| m.borrow_mut().replace(menu));
    Ok(())
}

fn setup_tray() -> Result<Option<String>, String> {
    let menu = muda::Menu::new();
    menu.append_items(&[
        &muda::MenuItem::with_id("open", "Open Tenkai", true, None),
        &muda::PredefinedMenuItem::separator(),
        &muda::MenuItem::with_id("quit", "Quit Tenkai", true, None),
    ])
    .map_err(|e| e.to_string())?;

    let image = image::load_from_memory(include_bytes!("../../../src-tauri/icons/tray@2x.png"))
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (width, height) = image.dimensions();
    let icon = tray_icon::Icon::from_rgba_with_scale(image.into_raw(), width, height, 2.0)
        .map_err(|e| e.to_string())?;

    let builder = tray_icon::TrayIconBuilder::new()
        .with_tooltip("Tenkai")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(true);
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon);
    let tray = builder.build().map_err(|e| e.to_string())?;
    let rect = tray.rect().map(|r| format!("{:?}", r.position));
    TRAY.with(|t| t.borrow_mut().replace(tray));
    Ok(rect)
}

fn setup_hotkey() -> Result<(), String> {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    let manager = global_hotkey::GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    let hotkey = HotKey::new(Some(Modifiers::ALT | Modifiers::CONTROL), Code::KeyV);
    manager.register(hotkey).map_err(|e| e.to_string())?;
    HOTKEY.with(|h| h.borrow_mut().replace(manager));
    Ok(())
}

/// A cheap check that the pixel mapping used by the docs is the one the code
/// uses: logical points times the backing scale, with the primary origin.
#[cfg(test)]
mod tests {
    use crate::native;

    #[test]
    fn logical_to_kvm_physical() {
        let screen = native::ScreenInfo {
            index: 0,
            name: "test".into(),
            origin_x: 0.0,
            origin_y: 0.0,
            width: 1512.0,
            height: 982.0,
            scale: 2.0,
            main: true,
        };
        assert_eq!(screen.physical(10.0, 20.0), (20.0, 40.0, 3024.0, 1964.0));

        let second = native::ScreenInfo {
            origin_x: 1512.0,
            origin_y: 0.0,
            scale: 1.0,
            ..screen
        };
        assert_eq!(second.physical(0.0, 0.0), (1512.0, 0.0, 1512.0, 982.0));
    }
}
