// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
#[cfg(desktop)]
mod checks;
mod commands;
mod device;
mod drag;
mod events;
mod host;
mod overlay;
mod pairing;
mod portals;
mod session;
mod tray;
#[cfg(desktop)]
mod update;

// tenkai-core holds the app logic with no Tauri in it. Re-exported at this crate's root so the code
// still here (lib.rs, transfers.rs, clip.rs…) keeps its `crate::kvm` / `crate::platform` paths.
pub use tenkai_core::{
    carry, journal, kvm, network, platform, portal_label, settings, SharedState, BAND, DRIVER_UPS, DRIVING, MAIN_WINDOW, PORTS,
};
use tenkai_core::{Core, State};

use crate::{
    device::{alias, spawn_discovery, spawn_watchdog},
    host::TauriHost,
    settings::Settings,
    tray::{set_autostart, setup_tray, show_main},
};
#[cfg(target_os = "macos")]
use crate::tray::{hide_to_tray, install_quit_guard};
#[cfg(target_os = "windows")]
use tenkai_core::api::transfers::install_send_to;
#[cfg(target_os = "windows")]
use crate::tray::spawn_hang_watchdog;
use tenkai_core::api::transfers::send_args;
use network::{
    discovery::{DeviceInfo, DeviceType},
    secure::{Identity, Tls},
    telemetry,
};
use platform::SpatialPlatformEngine;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager};
use tokio::sync::watch;

/// The shared state, cloned into every Tauri command as `State<AppState>`; `Core` owns the same `Arc`.
pub(crate) type AppState = SharedState;

/// The event loop is running its exit pass: the Windows hang watchdog must not mistake shutdown for a hang.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// A real quit (the tray's Quit, or the updater restarting): the macOS guard must let the exit through
/// instead of hiding to the tray.
pub(crate) static REAL_QUIT: AtomicBool = AtomicBool::new(false);

pub fn run() {
    // before any monitor query: Windows has to be per-monitor-v2 DPI aware for rects and cursor px to agree
    platform::init();
    #[cfg(target_os = "windows")]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--secure-service") {
            return platform::lockscreen::service();
        }
        if args.iter().any(|a| a == "--secure-helper") {
            return platform::lockscreen::helper();
        }
    }
    let mut builder = tauri::Builder::default();
    #[cfg(desktop)]
    {
        use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};
        let paste = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyV);
        builder = builder
            // one Tenkai per computer; a second launch (Send to) hands its files to the running one
            .plugin(tauri_plugin_single_instance::init(|app, args, _| {
                let files = send_args(&args);
                if files.is_empty() {
                    show_main(app);
                } else if let Some(core) = app.try_state::<Arc<Core>>() {
                    core.inner().receive_outbox(files);
                }
            }))
            .plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_shortcut(paste)
                    .expect("Ctrl+Alt+V")
                    .with_handler(move |app, s, e| {
                        if *s == paste && e.state() == ShortcutState::Released {
                            if let Some(core) = app.try_state::<Arc<Core>>() {
                                core.inner().paste_recent();
                            }
                        }
                    })
                    .build(),
            )
            // signed in-app updates from Tenkai's own GitHub releases (never upstream LOKA's feed)
            .plugin(tauri_plugin_updater::Builder::new().build())
            // started with the computer: straight to the tray (`--autostart`)
            .plugin(tauri_plugin_autostart::Builder::new().arg("--autostart").build());
    }
    let app = builder
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            device::get_device,
            device::peers,
            pairing::pair,
            pairing::answer_pair,
            pairing::unpair,
            portals::set_portal,
            checks::check_device,
            checks::diagnostics,
            #[cfg(desktop)]
            checks::troubleshoot,
            device::set_cursor_prefs,
            commands::cancel_transfer,
            commands::reveal,
            device::add_host,
            device::remove_host,
            checks::allow_firewall,
            checks::firewall_status,
            checks::lock_screen,
            checks::allow_input,
            checks::open_url,
            commands::set_sharing,
            commands::set_received,
            device::wake,
            commands::send_paths,
            commands::take_outbox,
            session::control,
            session::disconnect,
            #[cfg(desktop)]
            commands::clip_history,
            #[cfg(desktop)]
            commands::clip_restore,
            #[cfg(desktop)]
            commands::term_open,
            #[cfg(desktop)]
            commands::term_write,
            #[cfg(desktop)]
            commands::term_resize,
            #[cfg(desktop)]
            commands::term_close,
            #[cfg(desktop)]
            commands::open_share,
            #[cfg(desktop)]
            commands::set_listening,
            #[cfg(desktop)]
            commands::set_mic,
            #[cfg(desktop)]
            update::check_update,
            #[cfg(desktop)]
            update::install_update,
            commands::set_mirroring
        ])
        // closing the window keeps Tenkai sharing from the tray; "Quit Tenkai" there ends it
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN_WINDOW {
                    api.prevent_close();
                    #[cfg(target_os = "macos")]
                    hide_to_tray(window.app_handle());
                    #[cfg(not(target_os = "macos"))]
                    let _ = window.hide();
                }
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let data = app.path().app_data_dir()?;
            // 0.9.10 renamed the bundle id: carry settings and the pairing identity over from the old folder once
            let migration = crate::settings::migrate_data_dir(&data);
            journal::init(&data);
            for line in migration {
                journal!("{line}");
            }
            let autostarted = std::env::args().any(|a| a == "--autostart");
            journal!("Tenkai {} starting on {} {}{}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, if autostarted { ", with the computer" } else { "" });
            let settings = Settings::load(&data);
            #[cfg(desktop)]
            {
                set_autostart(&handle, !settings.manual_start);
                if autostarted {
                    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
                        let _ = w.hide();
                    }
                }
            }
            let tls = Arc::new(Tls::new(&Identity::load_or_create(&data)));
            let aspect_ratio = app
                .primary_monitor()?
                .map(|m| m.size().width as f32 / m.size().height as f32)
                .unwrap_or(16.0 / 9.0);
            let me = DeviceInfo {
                alias: alias(),
                device_type: DeviceType::Desktop,
                os: std::env::consts::OS.into(),
                fingerprint: tls.me.clone(),
                aspect_ratio,
                telemetry_port: PORTS.0,
                transfer_port: PORTS.1,
                kvm_port: PORTS.2,
                proto: kvm::PROTOCOL,
                mac: mac_address::get_mac_address().ok().flatten().map(|m| m.to_string()),
                controllable: true,
                text: true,
            };
            let state: AppState = Arc::new(Mutex::new(State {
                settings,
                peers: HashMap::new(),
                last_y: 0.0,
                session: None,
                hover: None,
                handoff: false,
                carry: Default::default(),
                carry_window: BAND.into(),
                pending: HashMap::new(),
                next_request: 0,
                recent: Vec::new(),
                outbox: send_args(&std::env::args().collect::<Vec<_>>()),
            }));
            let (me_tx, me_rx) = watch::channel(me);
            let core = Arc::new(Core::new(Arc::new(TauriHost(handle.clone())), state.clone(), me_tx.clone(), tls.clone()));
            events::spawn(handle.clone(), &core);
            // the same handles, for the Tauri commands and modules still outside the Core API
            app.manage(core.clone());
            app.manage(state.clone());
            app.manage(tls.clone());
            app.manage(me_tx);
            let engine: Arc<dyn SpatialPlatformEngine> = core.engine();
            app.manage(engine);

            spawn_discovery(handle.clone(), state.clone(), me_rx);
            spawn_watchdog(handle.clone(), state.clone());
            core.spawn_transfer_server()?;
            let h = handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = telemetry::listen(PORTS.0, |p| {
                    let _ = h.emit("spatial-remote", p);
                })
                .await
                {
                    journal!("telemetry listener stopped: {e}");
                }
            });

            #[cfg(desktop)]
            {
                platform::keep_running();
                core.start();
                setup_tray(app)?;
                #[cfg(target_os = "macos")]
                install_quit_guard();
                tenkai_core::clip::watch(core.clone());
                #[cfg(target_os = "windows")]
                spawn_hang_watchdog(handle.clone());
            }
            #[cfg(target_os = "windows")]
            install_send_to();
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Tenkai");
    app.run(|app, e| {
        #[cfg(target_os = "macos")]
        match &e {
            // files dropped on the Dock icon or opened with Tenkai from Finder
            tauri::RunEvent::Opened { urls } => {
                if let Some(core) = app.try_state::<Arc<Core>>() {
                    core.inner().receive_outbox(urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
                }
            }
            // Cmd+Q and the Dock's Quit: stay in the menu bar, like a menu bar app (the tray's Quit sets REAL_QUIT)
            tauri::RunEvent::ExitRequested { api, code, .. }
                if !REAL_QUIT.load(Ordering::SeqCst) && *code != Some(tauri::RESTART_EXIT_CODE) =>
            {
                api.prevent_exit();
                hide_to_tray(app);
            }
            // the Dock icon was clicked with no window showing, or Tenkai was opened again
            tauri::RunEvent::Reopen { .. } => show_main(app),
            _ => {}
        }
        if let tauri::RunEvent::Exit = e {
            QUITTING.store(true, Ordering::SeqCst);
            journal!("Tenkai exiting");
        }
        let _ = (app, e);
    });
}
