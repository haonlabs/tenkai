// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Files and clipboard across devices: receiving, sending, drags, the outbox.

use crate::{
    carry,
    device::explain,
    network::{secure::Tls, transfer},
    overlay::Overlay,
    platform::{self, Injected, SpatialPlatformEngine},
    settings::Sharing,
    tray::show_main,
    AppState, DRIVER_UPS, MAIN_WINDOW, PORTS,
};
#[cfg(desktop)]
use crate::clip;
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{
        atomic::Ordering,
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tenkai_core::journal;

/// Where received files go: the folder the user picked, or Downloads/Tenkai.
pub(crate) fn received_dir(app: &AppHandle) -> PathBuf {
    let picked = app.state::<AppState>().lock().unwrap().settings.received.clone();
    picked.unwrap_or_else(|| app.path().download_dir().or_else(|_| app.path().app_data_dir()).unwrap_or_default().join("Tenkai"))
}

#[tauri::command]
pub fn set_sharing(app: AppHandle, state: State<AppState>, sharing: Sharing) {
    let mut s = state.lock().unwrap();
    s.settings.sharing = sharing;
    s.settings.save();
    drop(s);
    let _ = app.emit("device", ());
}

/// `None`: back to Downloads/Tenkai.
#[tauri::command]
pub fn set_received(app: AppHandle, state: State<AppState>, folder: Option<PathBuf>) {
    let mut s = state.lock().unwrap();
    s.settings.received = folder;
    s.settings.save();
    drop(s);
    let _ = app.emit("device", ());
}

/// Send files (from Send to / Open With) to paired device `fingerprint`.
#[tauri::command]
pub async fn send_paths(app: AppHandle, state: State<'_, AppState>, fingerprint: String, paths: Vec<PathBuf>) -> Result<(), String> {
    let to = state.lock().unwrap().addr(&fingerprint, |i| i.transfer_port).ok_or("that device isn't on the network")?;
    let files = tokio::task::spawn_blocking(move || transfer::expand(&paths)).await.unwrap_or_default();
    if files.is_empty() {
        return Err("nothing to send".into());
    }
    send_files(app, to, fingerprint, files, None).await;
    Ok(())
}

/// Files waiting for a device to go to (Send to / Open With), emptied by reading.
#[tauri::command]
pub fn take_outbox(state: State<AppState>) -> Vec<PathBuf> {
    std::mem::take(&mut state.lock().unwrap().outbox)
}

/// Files handed to Tenkai from the file manager: ask the user where to send them.
pub(crate) fn receive_outbox(app: &AppHandle, paths: Vec<PathBuf>) {
    let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.exists()).collect();
    if paths.is_empty() {
        return;
    }
    app.state::<AppState>().lock().unwrap().outbox.extend(paths);
    show_main(app);
    let _ = app.emit_to(MAIN_WINDOW, "outbox", ());
}

/// Ctrl+Alt+V / ⌃⌥V: the files that arrived last go onto the clipboard and are pasted into the app in front.
#[cfg(desktop)]
pub(crate) fn paste_recent(app: &AppHandle) {
    let files = app.state::<AppState>().lock().unwrap().recent.clone();
    let files: Vec<PathBuf> = files.into_iter().filter(|p| p.exists()).collect();
    if files.is_empty() {
        return;
    }
    platform::set_clipboard_files(&files);
    let engine = app.state::<Arc<dyn SpatialPlatformEngine>>().inner().clone();
    // the shortcut's own modifiers are still held: lift them, then press the OS paste chord
    let (ctrl, alt, paste_mod) = (0x1D, 0x38, if cfg!(target_os = "macos") { 0xE05B } else { 0x1D });
    for scan in [alt, 0xE038, ctrl] {
        engine.inject(Injected::Key { scan, down: false });
    }
    for (scan, down) in [(paste_mod, true), (0x2F, true), (0x2F, false), (paste_mod, false)] {
        engine.inject(Injected::Key { scan, down });
    }
}

#[tauri::command]
pub fn cancel_transfer(id: u64) {
    transfer::cancel(id);
}

/// Open the file manager with `path` selected.
#[tauri::command]
pub fn reveal(path: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg("/select,").arg(&path).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(&path).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(&path)).spawn();
    r.map(drop).map_err(|e| e.to_string())
}

/// `tenkai --send <files…>` (Windows Send to): the files to send, if launched that way.
pub(crate) fn send_args(args: &[String]) -> Vec<PathBuf> {
    args.iter().skip_while(|a| *a != "--send").skip(1).map(PathBuf::from).collect()
}

/// Windows: a "Tenkai" entry in Explorer's Send to menu (a shortcut to `tenkai --send`), refreshed each start
/// so it follows the installed exe.
#[cfg(target_os = "windows")]
pub(crate) fn install_send_to() {
    use std::os::windows::process::CommandExt;
    let (Ok(exe), Ok(appdata)) = (std::env::current_exe(), std::env::var("APPDATA")) else { return };
    let link = PathBuf::from(appdata).join(r"Microsoft\Windows\SendTo\Tenkai.lnk");
    let q = |p: &std::path::Path| p.display().to_string().replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='--send';$s.IconLocation='{},0';$s.Save()",
        q(&link),
        q(&exe),
        q(&exe)
    );
    // shortcut: the entry outlives an uninstall (harmless: it points at a missing exe)
    let _ = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).creation_flags(0x0800_0000).spawn();
}

pub(crate) fn spawn_transfer_server(app: &AppHandle, state: AppState, tls: Arc<Tls>) -> tauri::Result<()> {
    let a = app.clone();
    let dir = move || received_dir(&a);
    let clip_dir = app.path().app_cache_dir()?.join("clipboard");
    let _ = std::fs::remove_dir_all(&clip_dir); // last run's clipboard files are no longer on any clipboard
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        // paired devices only, recognised by certificate
        let allow = move |fp: &str| state.lock().unwrap().settings.is_paired(fp);
        let clip_root = clip_dir.clone();
        let r = transfer::serve(tls, PORTS.1, dir, clip_dir, allow, move |e| {
            match e {
                #[cfg(desktop)]
                transfer::TransferEvent::ClipImage { png } => {
                    tauri::async_runtime::spawn_blocking(move || clip::apply_image(&png));
                    return;
                }
                transfer::TransferEvent::ClipFiles { roots, batch } if batch.drag => {
                    let down = h.try_state::<Arc<dyn SpatialPlatformEngine>>().and_then(|e| e.cursor()).is_some_and(|c| c.button_down);
                    let step = h.state::<AppState>().lock().unwrap().carry.files(batch.id, roots, down);
                    carry_out(&h, step);
                    return;
                }
                transfer::TransferEvent::Manifest { batch, files } => {
                    let down = h.try_state::<Arc<dyn SpatialPlatformEngine>>().and_then(|e| e.cursor()).is_some_and(|c| c.button_down);
                    let step = h.state::<AppState>().lock().unwrap().carry.manifest(batch.id, files, down);
                    carry_out(&h, step);
                    return;
                }
                #[cfg(desktop)]
                transfer::TransferEvent::ClipFiles { roots, .. } => {
                    let root = clip_root.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        clip::apply_files(&roots);
                        // only the newest copy is on the clipboard; earlier batches can go (drags in flight stay)
                        let keep = roots.first().and_then(|p| p.strip_prefix(&root).ok()?.components().next().map(|c| root.join(c)));
                        for old in std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()) {
                            if Some(&old) != keep.as_ref() && !old.file_name().is_some_and(|n| n.to_string_lossy().starts_with("drag-")) {
                                let _ = std::fs::remove_dir_all(old);
                            }
                        }
                    });
                    return;
                }
                // one notification per burst, not one per file of a dropped folder; none for clipboard files
                transfer::TransferEvent::File { ref path, .. } if !path.starts_with(&clip_root) => {
                    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
                    let mut last = LAST.lock().unwrap();
                    let new_burst = last.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                    {
                        let state = h.state::<AppState>();
                        let mut s = state.lock().unwrap();
                        if new_burst {
                            s.recent.clear();
                        }
                        s.recent.push(path.clone());
                    }
                    if new_burst {
                        use tauri_plugin_notification::NotificationExt;
                        let (name, folder) = (transfer::file_name(path), transfer::file_name(&received_dir(&h)));
                        let _ = h.notification().builder().title("Tenkai").body(format!("{name} saved to {folder} · Ctrl+Alt+V pastes it")).show();
                    }
                    *last = Some(std::time::Instant::now());
                }
                _ => {}
            }
            let _ = h.emit("transfer", e);
        })
        .await;
        if let Err(e) = r {
            journal!("transfer server stopped: {e}");
        }
    });
    Ok(())
}

/// Send files to device `fp` at `to` 4 at a time like LocalSend's parallel uploads (small files don't
/// queue behind each other's handshakes), reporting progress as `transfer` events.
pub(crate) async fn send_files(app: AppHandle, to: SocketAddr, fp: String, files: Vec<(PathBuf, String)>, clip: Option<transfer::ClipBatch>) {
    let slots = Arc::new(tokio::sync::Semaphore::new(4));
    for (path, name) in files {
        let (h, fp, slot) = (app.clone(), fp.clone(), slots.clone().acquire_owned().await.unwrap());
        tauri::async_runtime::spawn(async move {
            let id = transfer::next_id();
            let tls = h.state::<Arc<Tls>>().inner().clone();
            let r = transfer::send_file(&tls, to, &fp, &path, name.clone(), clip, id, |done, total| {
                let _ = h.emit("transfer", transfer::TransferEvent::Progress { id, outgoing: true, name: name.clone(), done, total });
            })
            .await;
            drop(slot);
            let _ = h.emit("transfer", match r {
                Ok(()) => transfer::TransferEvent::Sent { id },
                Err(e) => transfer::TransferEvent::Failed { id, outgoing: true, name, error: explain(&h, &fp, &e) },
            });
        });
    }
}

/// Hand this computer's clipboard picture or files to device `fp` (where the cursor is going), if they
/// changed. Runs beside the crossing, never delaying it.
#[cfg(desktop)]
pub(crate) fn sync_clipboard(app: AppHandle, to: SocketAddr, fp: String) {
    tauri::async_runtime::spawn(async move {
        match tokio::task::spawn_blocking(clip::outgoing).await.ok().flatten() {
            Some(clip::Outgoing::Image(png)) => {
                let tls = app.state::<Arc<Tls>>().inner().clone();
                if let Err(e) = transfer::send_bytes(&tls, to, &fp, transfer::Kind::Image, &png).await {
                    journal!("clipboard picture: {e}");
                }
            }
            Some(clip::Outgoing::Files(files)) => {
                let batch = transfer::ClipBatch { id: uuid::Uuid::new_v4().as_u128() as u64, files: files.len() as u32, drag: false };
                send_files(app, to, fp, files, Some(batch)).await;
            }
            None => {}
        }
    });
}

/// Hand an OS file drag hovering the edge to device `fp`: end it here (a marked button-up drops it on
/// our own overlay, ignored as `handoff`), announce its files (manifest) and send them as drag batch,
/// and return the batch for the cursor to carry along.
pub(crate) fn hand_off_drag(app: &AppHandle, engine: &Arc<dyn SpatialPlatformEngine>, state: &AppState, to: SocketAddr, fp: String) -> Option<u64> {
    let paths = {
        let mut s = state.lock().unwrap();
        let paths = s.hover.take()?;
        s.handoff = true;
        paths
    };
    engine.inject(Injected::Button { button: 1, down: false });
    let id = uuid::Uuid::new_v4().as_u128() as u64;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let files = tokio::task::spawn_blocking(move || transfer::expand(&paths)).await.unwrap_or_default();
        let batch = transfer::ClipBatch { id, files: files.len() as u32, drag: true };
        let tls = app.state::<Arc<Tls>>().inner().clone();
        // without it the other side just waits for every file
        if let Err(e) = transfer::send_manifest(&tls, to, &fp, batch, &files).await {
            journal!("drag manifest: {e}");
        }
        send_files(app, to, fp, files, Some(batch)).await;
    });
    Some(id)
}

/// The cursor arrived with drag `batch`, its button still held: hold it on this OS too (pressed on our own
/// overlay `window`, which sits under the cursor at the edge) until the drag can start.
pub(crate) fn hold_drag(app: &AppHandle, window: &str, batch: u64) {
    let engine = app.state::<Arc<dyn SpatialPlatformEngine>>().inner().clone();
    let step = {
        let state = app.state::<AppState>();
        let mut s = state.lock().unwrap();
        s.carry_window = window.into();
        s.carry.held(batch)
    };
    let Some(w) = app.get_webview_window(window) else { return };
    // One main-thread closure keeps the order: overlay catches input, the synthetic button goes down, then
    // the drag starts. Posting it keeps the receiving session loop (tokio) free of main-thread waits.
    let pressed_at = DRIVER_UPS.load(Ordering::SeqCst);
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let _ = engine.set_click_through(&Overlay(w), false);
        engine.inject(Injected::Button { button: 1, down: true });
        carry_out(&app, step);
        // the driver let go while this down was waiting for the main thread: its up already ran first
        if released_since(pressed_at) {
            engine.inject(Injected::Button { button: 1, down: false });
        }
    });
}

/// Did the driven session inject a left button-up after `mark` was taken?
fn released_since(mark: u64) -> bool {
    DRIVER_UPS.load(Ordering::SeqCst) != mark
}

fn carry_out(app: &AppHandle, step: carry::Step) {
    match step {
        carry::Step::Start(files) => {
            let label = app.state::<AppState>().lock().unwrap().carry_window.clone();
            let Some(w) = app.get_webview_window(&label) else { return };
            #[cfg(target_os = "windows")]
            {
                // OLE runs on its own STA thread: the tao main thread stays free for the tray and teardown
                if let Err(e) = carry::start_files(&Overlay(w), files) {
                    journal!("drag: {e}");
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                // AppKit/OLE drag sessions belong on the main thread
                let _ = app.run_on_main_thread(move || {
                    let icon = drag::Image::Raw(include_bytes!("../icons/64x64.png").to_vec());
                    if let Err(e) = drag::start_drag(&w, drag::DragItem::Files(files), icon, |_, _| {}, Default::default()) {
                        journal!("drag: {e}");
                    }
                });
            }
        }
        carry::Step::Stream(batch, files) => {
            let label = app.state::<AppState>().lock().unwrap().carry_window.clone();
            let Some(w) = app.get_webview_window(&label) else { return };
            #[cfg(target_os = "windows")]
            {
                if let Err(e) = carry::stream_drag(&Overlay(w), batch, files) {
                    journal!("drag: {e}");
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = app.run_on_main_thread(move || {
                    if let Err(e) = carry::stream_drag(&Overlay(w), batch, files) {
                        journal!("drag: {e}");
                    }
                });
            }
        }
        carry::Step::Save(files) => {
            let dir = received_dir(app);
            let _ = std::fs::create_dir_all(&dir);
            for f in &files {
                let name = transfer::file_name(f);
                let dest = (0..1000).map(|i| if i == 0 { dir.join(&name) } else { dir.join(format!("{name} ({i})")) }).find(|p| !p.exists());
                // shortcut: rename only; cache and received folder on different volumes leave the files in the cache
                if let Some(Err(e)) = dest.map(|d| std::fs::rename(f, d)) {
                    journal!("saving dragged {name}: {e}");
                }
            }
            use tauri_plugin_notification::NotificationExt;
            let folder = dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned());
            let _ = app.notification().builder().title("Tenkai").body(format!("Let go before the drag could start: saved to {folder}")).show();
        }
        carry::Step::Wait => {}
    }
}

#[cfg(test)]
mod drag_release_tests {
    use super::*;

    #[test]
    fn a_quick_release_is_noticed_after_the_button_went_down() {
        let mark = DRIVER_UPS.load(Ordering::SeqCst);
        assert!(!released_since(mark), "nothing released yet: the synthetic down stays");
        DRIVER_UPS.fetch_add(1, Ordering::SeqCst); // the session task injected the driver's up first
        assert!(released_since(mark), "the posted closure must lift the button again");
    }
}

