// A release exe is a GUI app, so Windows never opens a console next to the window. Debug builds
// keep the console for logs.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

//! Tenkai on GPUI: the app shell with the real Core behind it. Pure Rust, no WebView.
//!
//! Builds `Core`, implements `Host`, drains Core's `Event` channel into `Entity<AppState>`, and
//! runs the menu-bar app: the window, the tray menu, native notifications and the overlays.
//!
//! Run with `cargo run -p tenkai-app`. Closing the window (red light, Cmd+W, Cmd+Q) or quitting
//! from the Dock hides it to the menu bar (no Dock icon) while discovery and sessions keep running;
//! Quit in the menu-bar menu is the one exit, and logout/restart/shutdown are never intercepted.

mod autostart;
mod cable;
mod host;
mod hotkey;
mod instance;
mod native;
mod notify;
mod state;
mod tray;
mod updater;
mod views;
mod windows;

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
    Core, PauseReason, SharedState, State,
    api::device::alias,
    kvm,
    network::{
        discovery::{self, DeviceInfo, DeviceType},
        secure::{Identity, Tls},
    },
    platform::Rect,
    settings::Settings,
};

use host::{GeometryMap, HostLink, HostRequest};
use state::{AppState, Place, Sheet, spawn_event_drain};
use views::Shell;

actions!(tenkai, [HideMain, CloseSheet]);

thread_local! {
    static MAIN: RefCell<Option<AnyWindowHandle>> = const { RefCell::new(None) };
}

fn main() {
    // Before any monitor/cursor query or injected input: Windows takes per-monitor-v2 DPI awareness
    // and remembers this (the UI) thread, which a virtual drag must share to see a held button.
    // A no-op on macOS. The Tauri build did the same at the top of `run()`.
    tenkai_core::platform::init();

    // The Windows lock screen runs this exe as a SYSTEM service (`--secure-service`) and as the
    // SYSTEM helper it starts on the winlogon desktop (`--secure-helper`). Neither loads GPUI:
    // dispatch before logging and the app shell, exactly like src-tauri/src/lib.rs:66-74. A
    // service that reaches GPUI instead would fail to answer SCM (error 1053) and each start
    // would leave a second Tenkai holding the ports.
    #[cfg(target_os = "windows")]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--secure-service") {
            return tenkai_core::platform::lockscreen::service();
        }
        if args.iter().any(|a| a == "--secure-helper") {
            return tenkai_core::platform::lockscreen::helper();
        }
    }

    env_logger::init();

    let app = application();
    // macOS headless == ActivationPolicy::Accessory: no Dock icon, no app menu.
    // On Windows the same request makes `connect_initially` skip the GPU, and every later window
    // fails with "cannot open windows while headless", so there the default Windowed connects.
    #[cfg(target_os = "macos")]
    let app = app.with_windowing(WindowingRequest::Headless);
    // Explicit on every OS: closing the last window (X / Alt+F4 on Windows) only hides it to the
    // tray; the tray's Quit, or a system logout/restart/shutdown, is what ends the process.
    let app = app.with_quit_mode(QuitMode::Explicit).with_assets(());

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
            if autostarted {
                ", with the computer"
            } else {
                ""
            }
        );

        let mut settings = Settings::load(&data);
        // macOS keeps an Accessibility entry per code signature: after an update the old one is
        // stale even though its switch still shows on. Clear it (once per version) before the UI.
        #[cfg(target_os = "macos")]
        prepare_input_access(&mut settings);
        // 0.10.0 switch-over: the Tauri build's WebViews are gone, so clear their folders once.
        if !settings.webview_cleanup_done {
            for line in tenkai_core::settings::cleanup_webview_leftovers(&data) {
                tenkai_core::journal!("{line}");
            }
            settings.webview_cleanup_done = true;
            settings.save();
        }
        let manual_start = settings.manual_start;
        let manual_pause = settings.paused;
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
            // discovery announces it so paired computers can wake this one; also how an explicit
            // re-pairing recognises this same machine after a wipe (new certificate). A placeholder
            // like 02:00:00:00:00:00 (some adapters report it) is shared, so it identifies nobody.
            mac: mac_address::get_mac_address()
                .ok()
                .flatten()
                .map(|m| m.to_string())
                .filter(|mac| discovery::usable_mac(mac)),
            controllable: true,
            available: !manual_pause,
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
            carry_press: None,
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: instance::own_files(),
        }));
        let (me_tx, _me_rx) = tokio::sync::watch::channel(me);

        let (gpui_host, link) = host::new(cache_dir(), download_dir());
        let core = Arc::new(Core::new(Arc::new(gpui_host), shared, me_tx, tls));
        // A manual pause survives restarts; restore it before the tracker and receiver start.
        if manual_pause {
            core.set_paused(true, PauseReason::Manual);
        }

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

        // Debug-only QA hooks. Release builds ignore the environment: a normal launch always
        // follows the system appearance and starts on Home (or the Outbox).
        //   TENKAI_APPEARANCE=light|dark|system  pin the palette for screenshots
        //   TENKAI_ROUTE=<screen>                open one screen straight away
        #[cfg(debug_assertions)]
        {
            if let Ok(appearance) = std::env::var("TENKAI_APPEARANCE") {
                let mode = match appearance.to_ascii_lowercase().as_str() {
                    "light" => tenkai_app::theme::Mode::Light,
                    "dark" => tenkai_app::theme::Mode::Dark,
                    _ => tenkai_app::theme::Mode::System,
                };
                tenkai_app::theme::set_mode(cx, mode);
            }
            let place = std::env::var("TENKAI_ROUTE")
                .ok()
                .and_then(|name| Place::parse(&name))
                .or_else(|| {
                    std::env::var_os("TENKAI_TERMINAL_DEMO")
                        .is_some()
                        .then_some(Place::Sheet(Sheet::Terminal))
                });
            if let Some(place) = place {
                app_state.update(cx, |state, cx| {
                    match place {
                        Place::Tab(tab) => state.show(tab),
                        Place::Sheet(sheet) => state.open(sheet),
                    }
                    cx.notify();
                });
            }
            if std::env::var_os("TENKAI_S4_FAIL").is_some() {
                views::devices::demo_failure(&app_state, cx);
            }
        }

        spawn_event_drain(cx, app_state.clone(), &core);
        spawn_host_loop(cx, link, app_state.clone(), core.clone());
        spawn_update_watch(cx, app_state.clone());
        spawn_permission_watch(cx, app_state.clone());

        // Discovery and the watchdog run beside the session receiver and the screen tracker. Core
        // opens the band and one overlay per saved portal; `windows::overlay` builds their windows
        // only once Core places them.
        core.start_discovery();
        core.start_watchdog();
        if let Err(e) = core.spawn_transfer_server() {
            tenkai_core::journal!("transfer server: {e}");
            app_state.update(cx, |state, cx| {
                state.notices.push(format!("transfer server: {e}"));
                cx.notify();
            });
        }
        core.start();
        // Clipboard history and sync are always on, as in the Tauri build: watch from launch
        // instead of waiting for the user to open Clip history.
        tenkai_core::clip::watch(core.clone());

        #[cfg(debug_assertions)]
        if std::env::var_os("TENKAI_OVERLAY_DEMO").is_some() {
            windows::overlay::demo(cx, app_state.clone());
        }

        cx.bind_keys([
            KeyBinding::new("cmd-q", HideMain, None),
            KeyBinding::new("cmd-w", HideMain, None),
            KeyBinding::new("ctrl-q", HideMain, None),
            KeyBinding::new("escape", CloseSheet, Some("TENKAI_SHEET")),
        ]);

        match tray::setup(app_state.read(cx)) {
            Ok(()) => log::info!("tray-icon + muda menu ready"),
            Err(e) => log::warn!("tray setup failed: {e}"),
        }
        tray::install_quit_guard();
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

        // tray, hotkey and hand-off callbacks arrive on the main run loop; act on them from here
        let loop_state = app_state.clone();
        let loop_core = core.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;

                let mut open = false;
                let mut about = false;
                let mut quit = false;
                let mut disconnect = false;
                let mut toggle_pause = false;
                let mut control = None;
                let mut paste = false;
                while let Ok(event) = muda::MenuEvent::receiver().try_recv() {
                    match tray::action(event.id.as_ref()) {
                        Some(tray::Action::Open) => open = true,
                        Some(tray::Action::About) => about = true,
                        Some(tray::Action::Disconnect) => disconnect = true,
                        Some(tray::Action::Pause) => toggle_pause = true,
                        Some(tray::Action::Quit) => quit = true,
                        Some(tray::Action::Control(fingerprint)) => control = Some(fingerprint),
                        None => {}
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

                // Cmd+Q and the Dock's Quit: AppKit asked to terminate, we hide instead
                if tray::take_hide_requested() {
                    cx.update(hide_main_window);
                }
                // the red light, Cmd+W and Cmd+Q only close the window: stay in the menu bar
                cx.update(sync_visibility_policy);
                if host::take_tray_dirty() {
                    cx.update(|cx| tray::refresh(loop_state.read(cx)));
                }

                if disconnect {
                    loop_core.disconnect();
                }
                if toggle_pause {
                    loop_core.set_paused(!loop_core.paused(), PauseReason::Manual);
                }
                if let Some(fingerprint) = control {
                    let (core, state) = (loop_core.clone(), loop_state.clone());
                    cx.spawn(async move |cx| {
                        let call = core.clone();
                        let fp = fingerprint.clone();
                        match views::pairing::on_core(&core, async move { call.control(fp).await })
                            .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(error)) | Err(error) => {
                                state.update(cx, |state, cx| {
                                    state.notices.push(format!("Control: {error}"));
                                    cx.notify();
                                });
                            }
                        }
                    })
                    .detach();
                }
                if about {
                    loop_state.update(cx, |state, cx| {
                        state.open(Sheet::About);
                        cx.notify();
                    });
                    open = true;
                }

                if quit {
                    tray::request_quit();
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

        // Screenshot hook (A0 style): `TENKAI_DEMO=tray|tray-light|tray-dark|notify|hidden|close|
        // cycle|dock-quit|quit` exercises one visible state a few seconds after launch, so a capture
        // does not need to fight the window manager. Debug builds only.
        #[cfg(debug_assertions)]
        if let Ok(demo) = std::env::var("TENKAI_DEMO") {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                match demo.as_str() {
                    "tray" => cx.update(|_| tray::open_menu()),
                    // capture-only: force the appearance so the native menu is drawn light or dark
                    // even when the desktop wallpaper tints it (otherwise both look the same)
                    "tray-light" | "tray-dark" => {
                        let appearance = if demo.ends_with("light") {
                            WindowAppearance::Light
                        } else {
                            WindowAppearance::Dark
                        };
                        cx.update(|cx| {
                            cx.set_window_appearance(Some(appearance));
                            tray::open_menu();
                        });
                    }
                    // a menu-bar app is hidden when a notification arrives: hide first, then show
                    "notify" => {
                        cx.update(hide_main_window);
                        cx.background_executor()
                            .timer(Duration::from_millis(600))
                            .await;
                        notify::show("Tenkai", "Bintik found your iPad on the desk network");
                    }
                    "hidden" => cx.update(hide_main_window),
                    // exactly what the red light / Cmd+W does: remove the window, let the loop
                    // notice and drop the Dock icon
                    "close" => cx.update(close_main_window),
                    // hide, then bring the window and Dock icon back after a moment
                    "cycle" => {
                        cx.update(hide_main_window);
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        cx.update(open_main_window);
                    }
                    // what the Dock's Quit (or Cmd+Q with no keybinding) sends AppKit: the guard
                    // must cancel it and hide instead of ending the process
                    "dock-quit" => cx.update(|cx| cx.quit()),
                    // the tray's Quit: the one path that really exits
                    "quit" => cx.update(|cx| {
                        tray::request_quit();
                        cx.quit();
                    }),
                    _ => {}
                }
            })
            .detach();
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
                handle_host_request(cx, &link.geometry, request, state.clone()).await;
            }

            if last_refresh.elapsed() >= Duration::from_secs(2) {
                last_refresh = Instant::now();
                let rects: Vec<Rect> = native::screens().iter().map(|s| s.rect()).collect();
                *link.screens.lock().unwrap() = rects.clone();
                let peers = core.peers();
                state.update(cx, |state, cx| {
                    let changed = state.screens != rects;
                    state.screens = rects;
                    let before: Vec<String> = state
                        .live_peers()
                        .iter()
                        .map(|p| p.info.fingerprint.clone())
                        .collect();
                    state.refresh_peers(peers);
                    let after: Vec<String> = state
                        .live_peers()
                        .iter()
                        .map(|p| p.info.fingerprint.clone())
                        .collect();
                    if changed || before != after {
                        cx.notify();
                    }
                });
            }

            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
        }
    })
    .detach();
}

/// Keep the OS permission checklist current at launch and while the app runs. macOS checks are
/// cheap and run every second so the Home card clears as soon as a switch is turned on; Windows
/// firewall checks spawn PowerShell, so they run in the background every 15 s.
fn spawn_permission_watch(cx: &mut App, state: Entity<AppState>) {
    let every = if cfg!(target_os = "windows") {
        Duration::from_secs(15)
    } else {
        Duration::from_secs(1)
    };
    cx.spawn(async move |cx| {
        loop {
            let mut list = cx
                .background_spawn(async { tenkai_core::platform::permissions() })
                .await;
            // TENKAI_ACCESS_DEMO=denied keeps the Accessibility card up for screenshots even when
            // the developer's terminal already has Accessibility (the usual case on a Mac).
            #[cfg(debug_assertions)]
            if std::env::var("TENKAI_ACCESS_DEMO").ok().as_deref() == Some("denied")
                && let Some(p) = list
                    .iter_mut()
                    .find(|p| p.id == tenkai_core::platform::PermissionId::Accessibility)
            {
                p.status = tenkai_core::platform::PermissionStatus::Missing;
            }
            state.update(cx, |state, cx| {
                if state.permissions != list {
                    state.permissions = list;
                    cx.notify();
                }
            });
            cx.background_executor().timer(every).await;
        }
    })
    .detach();
}

/// Check for updates in the background at launch and then every six hours. A newer release opens
/// the same Update sheet About opens, and brings the window back from the tray; a failed check or
/// "up to date" stays quiet, an open sheet or live input session is never taken over, and "Later"
/// keeps that version quiet for the rest of the run.
fn spawn_update_watch(cx: &mut App, state: Entity<AppState>) {
    /// Long enough that the first window is painted and a login is not competing with the network.
    const FIRST_CHECK: Duration = Duration::from_secs(6);
    /// A tray install can stay open for days; this is often enough to notice a release.
    const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_CHECK).await;
        loop {
            let found = cx
                .background_spawn(async { updater::available_version(updater::check()) })
                .await;
            let mut prompt = false;
            state.update(cx, |state, cx| {
                let busy = state.busy_for_update();
                if state.auto_update.should_prompt(found.as_deref(), busy) {
                    state.open(Sheet::Update);
                    cx.notify();
                    prompt = true;
                }
            });
            if prompt {
                cx.update(open_main_window);
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

async fn handle_host_request(
    cx: &mut AsyncApp,
    geometry: &Arc<Mutex<GeometryMap>>,
    request: HostRequest,
    state: Entity<AppState>,
) {
    match request {
        HostRequest::OpenOverlay { label, to, edge } => windows::overlay::open(&label, to, edge),
        HostRequest::PlaceOverlay { label, portal } => {
            let band = portal.hit_box();
            windows::overlay::place(cx, &label, &portal, state).await;
            // diagnostics reads this back through Host::window_geometry
            geometry.lock().unwrap().insert(
                label,
                (
                    band.x as i32,
                    band.y as i32,
                    band.w.max(1.0) as u32,
                    band.h.max(1.0) as u32,
                ),
            );
        }
        HostRequest::SetClickThrough { label, ignore } => {
            windows::overlay::set_click_through(cx, &label, ignore);
        }
        HostRequest::HideWindow(label) => {
            windows::overlay::hide(cx, &label);
            geometry.lock().unwrap().remove(&label);
        }
        HostRequest::CloseWindow(label) => {
            windows::overlay::close(cx, &label);
            geometry.lock().unwrap().remove(&label);
        }
        HostRequest::ShowMain => cx.update(open_main_window),
    }
}

/// Open the shell window, or bring the live one back after a hide.
fn open_main_window(cx: &mut App) {
    // a menu bar app: opening the window brings its Dock icon back too
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(ActivationPolicy::Regular);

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
            size(px(1100.), px(720.)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Tenkai".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(7.))),
        }),
        window_background: WindowBackgroundAppearance::Transparent,
        window_min_size: Some(size(px(820.), px(560.))),
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    cx.spawn(async move |cx| {
        match cx
            .open_window(options, move |_window, cx| {
                cx.new(|cx| Shell::new(state, cx))
            })
            .await
        {
            Ok(handle) => {
                MAIN.with(|m| m.borrow_mut().replace(handle.into()));
                cx.update(|cx| {
                    cx.activate(true);
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                });
            }
            Err(e) => log::error!("main window failed: {e}"),
        }
    })
    .detach();
}

thread_local! {
    static STATE: RefCell<Option<Entity<AppState>>> = const { RefCell::new(None) };
}

/// Hide the main window to the menu bar. The window is removed (its state lives in `AppState`, so
/// reopening rebuilds the same view) and the Dock icon goes with it.
fn hide_main_window(cx: &mut App) {
    let handle = MAIN.with(|m| m.borrow_mut().take());
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(ActivationPolicy::Accessory);
}

/// Close the main window the way the close light / Cmd+W does: just remove it. The event loop's
/// [`sync_visibility_policy`] sees it gone and drops the Dock icon.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
fn close_main_window(cx: &mut App) {
    if let Some(handle) = MAIN.with(|m| *m.borrow()) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

/// The window closed on its own (red light, Cmd+W, Cmd+Q): drop the stale handle and, on macOS,
/// the Dock icon, so the app is a menu bar app until the tray or the hotkey brings it back.
fn sync_visibility_policy(cx: &mut App) {
    let mut closed = false;
    MAIN.with(|m| {
        if let Some(handle) = *m.borrow() {
            closed = handle.update(cx, |_, _, _| ()).is_err();
        }
    });
    if closed {
        MAIN.with(|m| m.borrow_mut().take());
        #[cfg(target_os = "macos")]
        cx.set_activation_policy(ActivationPolicy::Accessory);
    }
}

/// After an update macOS keeps the Accessibility entry for the old ad-hoc signature: the switch
/// still shows on, but the grant belongs to the previous binary. When the binary changed and access
/// does not work, delete the stale entry so the system prompt re-adds this build. Never while access
/// works, and at most once per version (recorded so a relaunch does not reset the user's choice).
#[cfg(target_os = "macos")]
fn prepare_input_access(settings: &mut Settings) {
    // Only an installed `.app` is an update of Tenkai; a developer's `cargo run` binary shares the
    // bundle id but is not the app the user granted, so it must not clear their working entry.
    if !tenkai_core::platform::app_is_bundled() {
        return;
    }
    let version = tenkai_core::platform::app_version_identity();
    let trusted = tenkai_core::platform::input_access_granted();
    if settings.stale_permission_after_update(&version, trusted) {
        match tenkai_core::platform::reset_input_access() {
            Ok(()) => tenkai_core::journal!("cleared the stale Accessibility entry for {version}"),
            Err(e) => tenkai_core::journal!("clearing the stale Accessibility entry failed: {e}"),
        }
        // Re-adds Tenkai to the list and shows the system prompt; the user must switch it on.
        tenkai_core::platform::ask_input_access();
    }
    if settings.permission_version.as_deref() != Some(version.as_str()) {
        settings.permission_version = Some(version);
        settings.save();
    }
}

/// The same folder the Tauri build uses (`app_data_dir`), so pairings and settings carry over.
fn data_dir() -> PathBuf {
    // `dirs` reads USERPROFILE on Windows, HOME (or XDG_DATA_HOME) elsewhere, like Tauri did.
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("id.haonlabs.tenkai")
}

fn cache_dir() -> PathBuf {
    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("id.haonlabs.tenkai");
    if cfg!(target_os = "windows") {
        dir.join("cache")
    } else {
        dir
    }
}

/// Where received files go when the user hasn't picked a folder: Downloads/Tenkai. `dirs` finds the
/// shell's known Downloads folder (`FOLDERID_Downloads` on Windows), so files keep the 0.9.12 place.
fn download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(|| {
            let data = data_dir();
            tenkai_core::journal!(
                "no Downloads folder found; received files go to {}",
                data.display()
            );
            data
        })
}

/// The pixel mapping A0 pinned, still the one overlays and KVM space use.
#[cfg(test)]
mod tests {
    use super::{cache_dir, data_dir, download_dir};
    use crate::native;

    #[test]
    fn folders_for_received_files_are_absolute() {
        // An empty HOME used to make "Downloads" relative, so files landed in the process cwd.
        for dir in [download_dir(), data_dir(), cache_dir()] {
            assert!(dir.is_absolute(), "not absolute: {}", dir.display());
            assert!(!dir.as_os_str().is_empty());
        }
    }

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
        assert_eq!(
            screen.to_logical(20.0, 40.0, 100.0, 200.0),
            (10.0, 20.0, 50.0, 100.0)
        );

        let second = native::ScreenInfo {
            origin_x: 1512.0,
            origin_y: 0.0,
            scale: 1.0,
            ..screen
        };
        assert_eq!(second.physical(0.0, 0.0), (1512.0, 0.0, 1512.0, 982.0));
        assert_eq!(
            second.to_logical(1512.0, 0.0, 100.0, 100.0),
            (1512.0, 0.0, 100.0, 100.0)
        );
    }
}
