//! Tenkai on GPUI: the app shell with the real Core behind it. Pure Rust, no WebView.
//!
//! A2 scope: build `Core`, implement `Host`, drain Core's `Event` channel into `Entity<AppState>`,
//! open the main window on the GPUI view stubs. Session receiver, tray contents and the screens
//! themselves come with their own pieces (S1–S11, I1, T1).
//!
//! Run with `cargo run -p tenkai-app`. Accessory app: no Dock icon, a menu-bar icon instead.
//! Closing the window (red light, Cmd+W, Cmd+Q) only removes the window; Quit in the menu-bar menu
//! is the one exit, and logout/restart/shutdown are never intercepted.

mod autostart;
mod host;
mod hotkey;
mod instance;
mod native;
mod state;
mod views;
// The update prompt (S11) will call this; until then only the debug-only
// TENKAI_UPDATE hook below does, so a release build would call it dead.
#[allow(dead_code)]
mod updater;

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;
use tenkai_core::{
    api::device::alias,
    kvm,
    network::{
        discovery::{DeviceInfo, DeviceType},
        secure::{Identity, Tls},
    },
    platform::{Edge, OverlayWindow, Rect},
    settings::Settings,
    Core, SharedState, State,
};

use host::{GeometryMap, HostLink, HostRequest};
use state::{spawn_event_drain, AppState, Route};
use views::{portal::OverlayView, Shell};

actions!(tenkai, [HideMain]);

thread_local! {
    static MAIN: RefCell<Option<AnyWindowHandle>> = const { RefCell::new(None) };
    static OVERLAYS: RefCell<HashMap<String, Overlay>> = RefCell::new(HashMap::new());
    static TRAY: RefCell<Option<tray_icon::TrayIcon>> = const { RefCell::new(None) };
}

/// A live overlay window and the native handle `tenkai_core::platform` needs for it.
struct Overlay {
    handle: AnyWindowHandle,
    native: native::NativeWindow,
}

fn main() {
    env_logger::init();

    let app = application()
        // macOS headless == ActivationPolicy::Accessory: no Dock icon, no app menu.
        .with_windowing(WindowingRequest::Headless)
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(());

    app.on_reopen(open_main_window);

    // One Tenkai per computer. A second launch hands its files over and never reaches GPUI;
    // trying before `run` also means a duplicate launch cannot flash a window.
    let data = data_dir();
    let Some(inbox) = instance::claim(&app, &data) else {
        return;
    };

    app.run(move |cx| {
        let migration = tenkai_core::settings::migrate_data_dir(&data);
        tenkai_core::journal::init(&data);
        for line in migration {
            tenkai_core::journal!("{line}");
        }
        let autostarted = std::env::args().any(|a| a == "--autostart");
        tenkai_core::journal!(
            "Tenkai app (GPUI A2) starting on {} {}{}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            if autostarted { ", with the computer" } else { "" }
        );

        let settings = Settings::load(&data);
        let manual_start = settings.manual_start;
        let tls = Arc::new(Tls::new(&Identity::load_or_create(&data)));
        let screens = native::screens();
        let aspect_ratio = screens
            .first()
            .map(|s| (s.width / s.height) as f32)
            .unwrap_or(16.0 / 9.0);
        let me = DeviceInfo {
            alias: alias(),
            device_type: DeviceType::Desktop,
            os: std::env::consts::OS.into(),
            fingerprint: tls.me.clone(),
            aspect_ratio,
            telemetry_port: tenkai_core::PORTS.0,
            transfer_port: tenkai_core::PORTS.1,
            kvm_port: tenkai_core::PORTS.2,
            proto: kvm::PROTOCOL,
            // See To / Open With carries the address in I2; discovery then lets paired devices wake this one
            mac: None,
            controllable: true,
            text: true,
        };
        let shared: SharedState = Arc::new(Mutex::new(State {
            settings,
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: tenkai_core::BAND.into(),
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: instance::own_files(),
        }));
        let (me_tx, _me_rx) = tokio::sync::watch::channel(me);

        let (gpui_host, link) = host::new(cache_dir(), download_dir());
        let core = Arc::new(Core::new(Arc::new(gpui_host), shared, me_tx, tls));

        // The host answers monitors and window geometry from these caches, because Core asks on
        // background threads. The first fill happens here, on the main thread.
        let rects: Vec<Rect> = screens.iter().map(|s| s.rect()).collect();
        *link.screens.lock().unwrap() = rects.clone();

        let app_state = cx.new(|_| AppState::new(core.clone(), download_dir(), rects));
        STATE.with(|s| s.borrow_mut().replace(app_state.clone()));

        // A1's theme, fonts and click sound: seed them from settings before any window opens.
        if let Err(e) = tenkai_app::fonts::install(cx) {
            log::warn!("fonts: {e}");
        }
        let (look, sound) = {
            let state = app_state.read(cx);
            (state.look.color.hex(), state.sound)
        };
        tenkai_app::theme::set_accent(cx, views::rgba_from_hex(look));
        tenkai_app::sound::set_enabled(sound);
        // QA hook for screenshots: TENKAI_MODE=light|dark pins the palette without
        // touching the system appearance. Unset means "follow the window".
        if let Ok(mode) = std::env::var("TENKAI_MODE") {
            let mode = match mode.to_ascii_lowercase().as_str() {
                "light" => tenkai_app::theme::Mode::Light,
                "dark" => tenkai_app::theme::Mode::Dark,
                _ => tenkai_app::theme::Mode::System,
            };
            tenkai_app::theme::set_mode(cx, mode);
        }
        // QA hook: TENKAI_ROUTE=mark opens a screen straight away (screenshots).
        if std::env::var("TENKAI_ROUTE").is_ok_and(|route| route.eq_ignore_ascii_case("mark")) {
            app_state.update(cx, |state, cx| {
                state.route = Route::Mark;
                cx.notify();
            });
        }

        // Capture hooks for the terminal piece: force an appearance and/or land
        // straight on Terminal with a local PTY. Both are opt-in environment
        // variables and do nothing in normal use.
        if let Ok(appearance) = std::env::var("TENKAI_APPEARANCE") {
            let mode = match appearance.as_str() {
                "light" => tenkai_app::theme::Mode::Light,
                "dark" => tenkai_app::theme::Mode::Dark,
                _ => tenkai_app::theme::Mode::System,
            };
            tenkai_app::theme::set_mode(cx, mode);
        }
        if std::env::var_os("TENKAI_TERMINAL_DEMO").is_some() {
            app_state.update(cx, |state, cx| {
                state.go(state::Route::Terminal);
                cx.notify();
            });
        }

        spawn_event_drain(cx, app_state.clone(), &core);
        spawn_host_loop(cx, link, app_state.clone(), core.clone());

        // Discovery is what this piece verifies; the session receiver, tracker and overlay boot
        // land with S6/T1, which own the overlay windows' hidden-until-used lifecycle.
        core.start_discovery();
        core.start_watchdog();
        if let Err(e) = core.spawn_transfer_server() {
            tenkai_core::journal!("transfer server: {e}");
            app_state.update(cx, |state, cx| {
                state.notices.push(format!("transfer server: {e}"));
                cx.notify();
            });
        }

        cx.bind_keys([
            KeyBinding::new("cmd-q", HideMain, None),
            KeyBinding::new("cmd-w", HideMain, None),
            KeyBinding::new("ctrl-q", HideMain, None),
        ]);

        match setup_tray() {
            Ok(()) => log::info!("tray-icon + muda menu ready"),
            Err(e) => log::warn!("tray setup failed: {e}"),
        }
        if let Err(e) = hotkey::install() {
            log::warn!("global-hotkey failed: {e}");
        }
        autostart::apply(!manual_start);

        // tray, hotkey and hand-off events arrive on the main run loop; act on them from here
        let core = core.clone();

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

        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;

                let mut open = false;
                let mut quit = false;
                let mut paste = false;
                while let Ok(event) = muda::MenuEvent::receiver().try_recv() {
                    match event.id.as_ref() {
                        "quit" => quit = true,
                        "open" => open = true,
                        _ => {}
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
                if hotkey::take_release() {
                    paste = true;
                }
                // a second launch or Finder's Open With: files go to the Outbox; no files just
                // bring the window back, like reopening the app
                while let Some(files) = inbox.try_recv() {
                    if files.is_empty() {
                        open = true;
                    } else {
                        core.receive_outbox(files);
                    }
                }

                if quit {
                    cx.update(|cx| cx.quit());
                    break;
                }
                if paste {
                    log::info!("Ctrl+Alt+V: pasting the files that arrived last");
                    core.paste_recent();
                }
                if open {
                    cx.update(open_main_window);
                }
            }
        })
        .detach();

        // started with the computer: stay in the menu bar until the tray or a launch shows us
        if !autostarted {
            open_main_window(cx);
        }
    });
}

/// Core's window requests, handled on the main loop. Everything here owns windows; nothing here
/// ever runs on a tokio thread.
fn spawn_host_loop(cx: &mut App, link: HostLink, state: Entity<AppState>, core: Arc<Core>) {
    cx.spawn(async move |cx| {
        let mut last_refresh = Instant::now() - Duration::from_secs(5);
        loop {
            while let Ok(request) = link.requests.try_recv() {
                handle_host_request(cx, &link.geometry, request).await;
            }

            if last_refresh.elapsed() >= Duration::from_secs(2) {
                last_refresh = Instant::now();
                let rects: Vec<Rect> = native::screens().iter().map(|s| s.rect()).collect();
                *link.screens.lock().unwrap() = rects.clone();
                let peers = core.peers();
                state.update(cx, |state, cx| {
                    let changed = state.screens != rects;
                    state.screens = rects;
                    let before: Vec<String> = state.live_peers().iter().map(|p| p.info.fingerprint.clone()).collect();
                    state.refresh_peers(peers);
                    let after: Vec<String> = state.live_peers().iter().map(|p| p.info.fingerprint.clone()).collect();
                    if changed || before != after {
                        cx.notify();
                    }
                });
            }

            cx.background_executor().timer(Duration::from_millis(100)).await;
        }
    })
    .detach();
}

async fn handle_host_request(
    cx: &mut AsyncApp,
    geometry: &Arc<Mutex<GeometryMap>>,
    request: HostRequest,
) {
    match request {
        HostRequest::OpenOverlay { label, to, edge } => open_overlay(cx, label, to, edge).await,
        HostRequest::PlaceOverlay { label, portal } => {
            let band = portal.hit_box();
            let screens = native::screens();
            let Some(screen) = screens.iter().find(|s| {
                let r = s.rect();
                band.x >= r.x && band.x < r.x + r.w && band.y >= r.y && band.y < r.y + r.h
            }) else {
                log::warn!("overlay {label}: its band {:?} is on no screen", band);
                return;
            };
            let (x, y, w, h) = screen.to_logical(band.x, band.y, band.w, band.h);
            place_overlay(cx, &label, x, y, w, h);
            // diagnostics reads this back through Host::window_geometry
            geometry.lock().unwrap().insert(
                label.clone(),
                (band.x as i32, band.y as i32, band.w.max(1.0) as u32, band.h.max(1.0) as u32),
            );
        }
        HostRequest::SetClickThrough { label, ignore } => {
            OVERLAYS.with(|map| {
                if let Some(overlay) = map.borrow().get(&label)
                    && let Err(e) = overlay.native.set_ignore_cursor_events(ignore)
                {
                    log::warn!("overlay {label} click-through: {e}");
                }
            });
        }
        HostRequest::HideWindow(label) | HostRequest::CloseWindow(label) => {
            let overlay = OVERLAYS.with(|map| map.borrow_mut().remove(&label));
            if let Some(overlay) = overlay {
                let handle = overlay.handle;
                let _ = cx.update_window(handle, |_, window, _| window.remove_window());
                geometry.lock().unwrap().remove(&label);
            }
        }
        HostRequest::ShowMain => cx.update(open_main_window),
    }
}

async fn open_overlay(cx: &mut AsyncApp, label: String, to: Option<String>, edge: Edge) {
    if OVERLAYS.with(|map| map.borrow().contains_key(&label)) {
        return;
    }
    let bounds = default_band(edge);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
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
    let shown = label.clone();
    match cx
        .open_window(options, move |_window, cx| {
            let (label, to) = (shown.clone(), to.clone());
            cx.new(|_| OverlayView::new(label, to, edge))
        })
        .await
    {
        Ok(handle) => {
            cx.update(|cx| {
                let _ = handle.update(cx, |_view, window, _cx| {
                    let native = native::NativeWindow::from_window(window).unwrap_or_else(|e| {
                        log::warn!("overlay {label} has no raw handle: {e}");
                        native::NativeWindow::null()
                    });
                    if !native.is_null() {
                        if let Err(e) = tenkai_core::platform::engine().prepare_overlay(&native) {
                            log::warn!("overlay {label}: prepare_overlay failed: {e}");
                        }
                        // a portal band never eats the user's clicks
                        let _ = native.set_ignore_cursor_events(true);
                    }
                    OVERLAYS.with(|map| {
                        map.borrow_mut().insert(label.clone(), Overlay { handle: handle.into(), native });
                    });
                });
            });
        }
        Err(e) => log::warn!("overlay {label} failed: {e}"),
    }
}

fn place_overlay(cx: &mut AsyncApp, label: &str, x: f64, y: f64, w: f64, h: f64) {
    let handle = OVERLAYS.with(|map| map.borrow().get(label).map(|o| o.handle));
    let Some(handle) = handle else { return };
    let _ = cx.update_window(handle, |_, window, _cx| {
        match native::NativeWindow::from_window(window) {
            Ok(native) => native.set_logical_frame(x, y, w, h),
            Err(e) => log::warn!("overlay {label} has no raw handle: {e}"),
        }
    });
}

/// Where an overlay starts before Core places it on its portal band: the middle of the edge, not
/// too wide. Placement then moves it to the real band.
fn default_band(edge: Edge) -> Bounds<Pixels> {
    let screens = native::screens();
    let Some(screen) = screens.first() else {
        return Bounds::new(point(px(0.), px(0.)), size(px(90.), px(600.)));
    };
    let band = 90.0_f32.min(screen.width as f32 / 3.0).max(24.0);
    let (x, y, w, h) = match edge {
        Edge::Left => (screen.origin_x, screen.origin_y, band as f64, screen.height),
        Edge::Right => (screen.origin_x + screen.width - band as f64, screen.origin_y, band as f64, screen.height),
        Edge::Top => (screen.origin_x, screen.origin_y, screen.width, band as f64),
        Edge::Bottom => (screen.origin_x, screen.origin_y + screen.height - band as f64, screen.width, band as f64),
    };
    Bounds::new(point(px(x as f32), px(y as f32)), size(px(w as f32), px(h as f32)))
}

/// Open the shell window, or bring the live one back after a hide.
fn open_main_window(cx: &mut App) {
    if let Some(handle) = MAIN.with(|m| *m.borrow()) {
        let live = handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok();
        if live {
            cx.activate(true);
            return;
        }
        MAIN.with(|m| m.borrow_mut().take());
    }

    let state = STATE
        .with(|s| s.borrow().clone())
        .expect("AppState is created at launch");
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(72.), px(96.)),
            size(px(1000.), px(780.)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Tenkai".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(18.))),
        }),
        window_background: WindowBackgroundAppearance::Transparent,
        window_min_size: Some(size(px(820.), px(560.))),
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    cx.spawn(async move |cx| {
        match cx
            .open_window(options, move |_window, cx| cx.new(|cx| Shell::new(state, cx)))
            .await
        {
            Ok(handle) => {
                MAIN.with(|m| m.borrow_mut().replace(handle.into()));
                cx.update(|cx| {
                    cx.activate(true);
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                });
            }
            Err(e) => eprintln!("main window failed: {e}"),
        }
    })
    .detach();
}

thread_local! {
    static STATE: RefCell<Option<Entity<AppState>>> = const { RefCell::new(None) };
}

fn setup_tray() -> Result<(), String> {
    let menu = muda::Menu::new();
    menu.append_items(&[
        &muda::MenuItem::with_id("open", "Open Tenkai", true, None),
        &muda::PredefinedMenuItem::separator(),
        &muda::MenuItem::with_id("quit", "Quit Tenkai", true, None),
    ])
    .map_err(|e| e.to_string())?;

    // the same template tray PNG the Tauri build ships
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
    TRAY.with(|t| t.borrow_mut().replace(tray));
    Ok(())
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// The same folder the Tauri build uses (`app_data_dir`), so pairings and settings carry over.
fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/id.haonlabs.tenkai")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("id.haonlabs.tenkai")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home_dir().join(".local/share/id.haonlabs.tenkai")
    }
}

fn cache_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Caches/id.haonlabs.tenkai")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("id.haonlabs.tenkai").join("cache")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home_dir().join(".cache/id.haonlabs.tenkai")
    }
}

fn download_dir() -> PathBuf {
    home_dir().join("Downloads")
}

/// The pixel mapping A0 pinned, still the one overlays and KVM space use.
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
        assert_eq!(screen.to_logical(20.0, 40.0, 100.0, 200.0), (10.0, 20.0, 50.0, 100.0));

        let second = native::ScreenInfo {
            origin_x: 1512.0,
            origin_y: 0.0,
            scale: 1.0,
            ..screen
        };
        assert_eq!(second.physical(0.0, 0.0), (1512.0, 0.0, 1512.0, 982.0));
        assert_eq!(second.to_logical(1512.0, 0.0, 100.0, 100.0), (1512.0, 0.0, 100.0, 100.0));
    }
}
