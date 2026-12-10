// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
#[cfg(desktop)]
mod audio;
mod carry;
#[cfg(desktop)]
mod checks;
mod device;
mod overlay;
mod pairing;
mod portals;
mod remote;
mod session;
mod transfers;
mod tray;
#[cfg(desktop)]
mod clip;
mod notify;

// tenkai-core holds the app logic with no Tauri in it. Re-exported at this crate's root so the code
// still here (lib.rs, carry.rs, clip.rs…) keeps its `crate::kvm` / `crate::platform` paths.
pub use tenkai_core::{journal, kvm, network, platform, settings};
#[cfg(desktop)]
mod share;
#[cfg(desktop)]
mod shell;
#[cfg(desktop)]
mod update;

use crate::{
    device::{alias, spawn_discovery, spawn_watchdog},
    platform::Portal,
    session::setup_overlays,
    settings::Settings,
    transfers::{paste_recent, receive_outbox, send_args, spawn_transfer_server},
    tray::{set_autostart, setup_tray, show_main},
};
#[cfg(target_os = "macos")]
use crate::tray::{hide_to_tray, install_quit_guard};
#[cfg(target_os = "windows")]
use crate::transfers::install_send_to;
#[cfg(target_os = "windows")]
use crate::tray::spawn_hang_watchdog;
// Modules outside the split still call this through `crate::open_service`.
pub(crate) use crate::device::open_service;
use network::{
    discovery::{DeviceInfo, DeviceType, Peer},
    secure::{Identity, Tls},
    telemetry, transfer,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager};
use tokio::sync::{oneshot, watch};

/// While another device drives this one: the band on the edge leading back to it.
const BAND: &str = "edge-overlay";
const MAIN_WINDOW: &str = "main";

/// Telemetry, transfer and kvm ports this device listens on.
const PORTS: (u16, u16, u16) = (telemetry::PORT, transfer::PORT, kvm::PORT);

/// Overlay window of the portal leading to device `fp`.
fn portal_label(fp: &str) -> String {
    format!("portal-{}", &fp[..fp.len().min(24)])
}

struct Shared {
    settings: Settings,
    peers: HashMap<String, Peer>,
    last_y: f32,
    /// while another device drives this one: its fingerprint and our band on the edge leading back to it
    session: Option<(String, Portal)>,
    /// files of an OS drag hovering one of our overlays right now
    hover: Option<Vec<PathBuf>>,
    /// the next Drop on an overlay is our own hand-off of a drag to the other device, not a transfer
    handoff: bool,
    /// file drags carried across the edge, waiting for their files or the held cursor
    carry: carry::Carry,
    /// overlay the carried drag starts from (the one under the cursor)
    carry_window: String,
    /// pairing prompts waiting for the user's answer
    pending: HashMap<u64, oneshot::Sender<bool>>,
    next_request: u64,
    /// files that arrived in the last burst, for Ctrl+Alt+V
    recent: Vec<PathBuf>,
    /// files handed to Tenkai by Send to / Open With, waiting for the user to pick a device
    outbox: Vec<PathBuf>,
}

type AppState = Arc<Mutex<Shared>>;

/// This computer's mouse & keyboard are on another device right now.
static DRIVING: AtomicBool = AtomicBool::new(false);

/// The event loop is running its exit pass: the Windows hang watchdog must not mistake shutdown for a hang.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// A real quit (the tray's Quit, or the updater restarting): the macOS guard must let the exit through
/// instead of hiding to the tray.
static REAL_QUIT: AtomicBool = AtomicBool::new(false);

/// Driver left-button-ups injected by a driven session. A file drag's button-down is posted to the main
/// thread while the up is injected at once by the session task; this lets the closure notice an up that
/// raced past it and lift the button again instead of leaving it stuck.
static DRIVER_UPS: AtomicU64 = AtomicU64::new(0);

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
                } else {
                    receive_outbox(app, files);
                }
            }))
            .plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_shortcut(paste)
                    .expect("Ctrl+Alt+V")
                    .with_handler(move |app, s, e| {
                        if *s == paste && e.state() == ShortcutState::Released {
                            paste_recent(app);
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
            transfers::cancel_transfer,
            transfers::reveal,
            device::add_host,
            device::remove_host,
            checks::allow_firewall,
            checks::firewall_status,
            checks::lock_screen,
            checks::allow_input,
            checks::open_url,
            transfers::set_sharing,
            transfers::set_received,
            device::wake,
            transfers::send_paths,
            transfers::take_outbox,
            session::control,
            session::disconnect,
            #[cfg(desktop)]
            clip::clip_history,
            #[cfg(desktop)]
            clip::clip_restore,
            #[cfg(desktop)]
            shell::term_open,
            #[cfg(desktop)]
            shell::term_write,
            #[cfg(desktop)]
            shell::term_resize,
            #[cfg(desktop)]
            shell::term_close,
            #[cfg(desktop)]
            share::open_share,
            #[cfg(desktop)]
            audio::set_listening,
            #[cfg(desktop)]
            audio::set_mic,
            #[cfg(desktop)]
            update::check_update,
            #[cfg(desktop)]
            update::install_update,
            notify::set_mirroring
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
            let state: AppState = Arc::new(Mutex::new(Shared {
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
            app.manage(state.clone());
            app.manage(tls.clone());
            let (me_tx, me_rx) = watch::channel(me);
            app.manage(me_tx);

            spawn_discovery(handle.clone(), state.clone(), me_rx);
            spawn_watchdog(handle.clone(), state.clone());
            spawn_transfer_server(&handle, state.clone(), tls.clone())?;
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
                setup_overlays(app, state.clone(), tls)?;
                setup_tray(app)?;
                #[cfg(target_os = "macos")]
                install_quit_guard();
                clip::watch(handle.clone());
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
                receive_outbox(app, urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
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
