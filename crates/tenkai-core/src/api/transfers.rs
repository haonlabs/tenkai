// Modified for Tenkai (2026).

//! Files and clipboard across devices: receiving, sending, drags, the outbox.

use crate::{
    carry::Step,
    clip,
    event::Event,
    network::transfer,
    platform::{self, Injected},
    settings::Sharing,
    state::PORTS,
    Core,
};
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

/// Where received files go: the folder the user picked, or Downloads/Tenkai.
pub fn received_dir(core: &Core) -> PathBuf {
    let picked = core.state.lock().unwrap().settings.received.clone();
    picked.unwrap_or_else(|| core.host.download_dir().join("Tenkai"))
}

impl Core {
    pub fn set_sharing(&self, sharing: Sharing) {
        let stop_sound = !sharing.sound;
        let mut s = self.state.lock().unwrap();
        s.settings.sharing = sharing;
        s.settings.save();
        drop(s);
        if stop_sound {
            crate::audio::stop_serving_sound(None);
        }
        self.emit(Event::Device);
    }

    /// `None`: back to Downloads/Tenkai.
    pub fn set_received(&self, folder: Option<PathBuf>) {
        let mut s = self.state.lock().unwrap();
        s.settings.received = folder;
        s.settings.save();
        drop(s);
        self.emit(Event::Device);
    }

    /// Send files (from Send to / Open With) to paired device `fingerprint`.
    pub async fn send_paths(
        self: &Arc<Self>,
        fingerprint: String,
        paths: Vec<PathBuf>,
    ) -> Result<(), String> {
        let to = self
            .state
            .lock()
            .unwrap()
            .addr(&fingerprint, |i| i.transfer_port)
            .ok_or("that device isn't on the network")?;
        let files = tokio::task::spawn_blocking(move || transfer::expand(&paths))
            .await
            .unwrap_or_default();
        if files.is_empty() {
            return Err("nothing to send".into());
        }
        send_files(self, to, fingerprint, files, None).await;
        Ok(())
    }

    /// Files waiting for a device to go to (Send to / Open With), emptied by reading.
    pub fn take_outbox(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.state.lock().unwrap().outbox)
    }

    /// Files handed to Tenkai from the file manager: ask the user where to send them.
    pub fn receive_outbox(self: &Arc<Self>, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.exists()).collect();
        if paths.is_empty() {
            return;
        }
        self.state.lock().unwrap().outbox.extend(paths);
        self.host.show_main();
        self.emit(Event::Outbox);
    }

    /// Ctrl+Alt+V / ⌃⌥V: the files that arrived last go onto the clipboard and are pasted into the app in front.
    pub fn paste_recent(self: &Arc<Self>) {
        let files = self.state.lock().unwrap().recent.clone();
        let files: Vec<PathBuf> = files.into_iter().filter(|p| p.exists()).collect();
        if files.is_empty() {
            return;
        }
        platform::set_clipboard_files(&files);
        let engine = self.engine.clone();
        // the shortcut's own modifiers are still held: lift them, then press the OS paste chord
        let (ctrl, alt, paste_mod) = (
            0x1D,
            0x38,
            if cfg!(target_os = "macos") {
                0xE05B
            } else {
                0x1D
            },
        );
        for scan in [alt, 0xE038, ctrl] {
            engine.inject(Injected::Key { scan, down: false });
        }
        for (scan, down) in [
            (paste_mod, true),
            (0x2F, true),
            (0x2F, false),
            (paste_mod, false),
        ] {
            engine.inject(Injected::Key { scan, down });
        }
    }

    pub fn spawn_transfer_server(self: &Arc<Self>) -> Result<(), String> {
        let clip_dir = self.host.cache_dir().join("clipboard");
        let _ = std::fs::remove_dir_all(&clip_dir); // last run's clipboard files are no longer on any clipboard
        let core = self.clone();
        self.spawn(async move {
            let dir_core = core.clone();
            let dir = move || received_dir(&dir_core);
            let hosted = core.state.clone();
            // paired devices only, recognised by certificate
            let allow = move |fp: &str| hosted.lock().unwrap().settings.is_paired(fp);
            let clip_root = clip_dir.clone();
            let h = core.clone();
            let r = transfer::serve(core.tls.clone(), PORTS.1, dir, clip_dir, allow, move |e| {
                match e {
                    transfer::TransferEvent::ClipImage { png } => {
                        h.handle().spawn_blocking(move || clip::apply_image(&png));
                        return;
                    }
                    transfer::TransferEvent::ClipFiles { roots, batch } if batch.drag => {
                        let down = h.engine.cursor().is_some_and(|c| c.button_down);
                        let step = h.state.lock().unwrap().carry.files(batch.id, roots, down);
                        carry_out(&h, step);
                        return;
                    }
                    transfer::TransferEvent::Manifest { batch, files } => {
                        let down = h.engine.cursor().is_some_and(|c| c.button_down);
                        let step = h
                            .state
                            .lock()
                            .unwrap()
                            .carry
                            .manifest(batch.id, files, down);
                        carry_out(&h, step);
                        return;
                    }
                    transfer::TransferEvent::ClipFiles { roots, .. } => {
                        let root = clip_root.clone();
                        h.handle().spawn_blocking(move || {
                            clip::apply_files(&roots);
                            // only the newest copy is on the clipboard; earlier batches can go (drags in flight stay)
                            let keep = roots.first().and_then(|p| {
                                p.strip_prefix(&root)
                                    .ok()?
                                    .components()
                                    .next()
                                    .map(|c| root.join(c))
                            });
                            for old in std::fs::read_dir(&root)
                                .into_iter()
                                .flatten()
                                .flatten()
                                .map(|e| e.path())
                            {
                                if Some(&old) != keep.as_ref()
                                    && !old
                                        .file_name()
                                        .is_some_and(|n| n.to_string_lossy().starts_with("drag-"))
                                {
                                    let _ = std::fs::remove_dir_all(old);
                                }
                            }
                        });
                        return;
                    }
                    // one notification per burst, not one per file of a dropped folder; none for clipboard files
                    transfer::TransferEvent::File { ref path, .. }
                        if !path.starts_with(&clip_root) =>
                    {
                        static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
                        let mut last = LAST.lock().unwrap();
                        let new_burst = last.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                        {
                            let mut s = h.state.lock().unwrap();
                            if new_burst {
                                s.recent.clear();
                            }
                            s.recent.push(path.clone());
                        }
                        if new_burst {
                            let (name, folder) = (
                                transfer::file_name(path),
                                transfer::file_name(&received_dir(&h)),
                            );
                            h.emit(Event::Notify {
                                title: "Tenkai".into(),
                                body: format!("{name} saved to {folder} · Ctrl+Alt+V pastes it"),
                            });
                        }
                        *last = Some(std::time::Instant::now());
                    }
                    _ => {}
                }
                h.emit(Event::Transfer(e));
            })
            .await;
            if let Err(e) = r {
                journal!("transfer server stopped: {e}");
            }
        });
        Ok(())
    }

    /// Hand this computer's clipboard picture or files to device `fp` (where the cursor is going), if they
    /// changed. Runs beside the crossing, never delaying it.
    pub fn sync_clipboard(self: &Arc<Self>, to: SocketAddr, fp: String) {
        let core = self.clone();
        self.spawn(async move {
            match tokio::task::spawn_blocking(clip::outgoing)
                .await
                .ok()
                .flatten()
            {
                Some(clip::Outgoing::Image(png)) => {
                    let tls = core.tls.clone();
                    if let Err(e) =
                        transfer::send_bytes(&tls, to, &fp, transfer::Kind::Image, &png).await
                    {
                        journal!("clipboard picture: {e}");
                    }
                }
                Some(clip::Outgoing::Files(files)) => {
                    let batch = transfer::ClipBatch {
                        id: uuid::Uuid::new_v4().as_u128() as u64,
                        files: files.len() as u32,
                        drag: false,
                    };
                    send_files(&core, to, fp, files, Some(batch)).await;
                }
                None => {}
            }
        });
    }

    /// Hand an OS file drag hovering the edge to device `fp`: end it here (a marked button-up drops it on
    /// our own overlay, ignored as `handoff`), announce its files (manifest) and send them as drag batch,
    /// and return the batch for the cursor to carry along.
    pub fn hand_off_drag(self: &Arc<Self>, to: SocketAddr, fp: String) -> Option<u64> {
        let paths = {
            let mut s = self.state.lock().unwrap();
            let paths = s.hover.take()?;
            s.handoff = true;
            paths
        };
        self.engine.inject(Injected::Button {
            button: 1,
            down: false,
        });
        let id = uuid::Uuid::new_v4().as_u128() as u64;
        let core = self.clone();
        self.spawn(async move {
            let files = tokio::task::spawn_blocking(move || transfer::expand(&paths))
                .await
                .unwrap_or_default();
            let batch = transfer::ClipBatch {
                id,
                files: files.len() as u32,
                drag: true,
            };
            let tls = core.tls.clone();
            // without it the other side just waits for every file
            if let Err(e) = transfer::send_manifest(&tls, to, &fp, batch, &files).await {
                journal!("drag manifest: {e}");
            }
            send_files(&core, to, fp, files, Some(batch)).await;
        });
        Some(id)
    }

    /// The cursor arrived with drag `batch`, its button still held: hold it on this OS too (pressed on our own
    /// overlay `window`, which sits under the cursor at the edge) until the drag can start.
    pub fn hold_drag(self: &Arc<Self>, window: &str, batch: u64) {
        let step = {
            let mut s = self.state.lock().unwrap();
            s.carry_window = window.into();
            s.carry.held(batch)
        };
        // the window and the synthetic button belong to the host: it starts the native drag from here
        self.emit(Event::HoldDrag {
            window: window.into(),
            step,
        });
    }
}

/// Send files to device `fp` at `to` 4 at a time like LocalSend's parallel uploads (small files don't
/// queue behind each other's handshakes), reporting progress as `transfer` events.
pub async fn send_files(
    core: &Arc<Core>,
    to: SocketAddr,
    fp: String,
    files: Vec<(PathBuf, String)>,
    clip: Option<transfer::ClipBatch>,
) {
    let slots = Arc::new(tokio::sync::Semaphore::new(4));
    for (path, name) in files {
        let (c, fp, slot) = (
            core.clone(),
            fp.clone(),
            slots.clone().acquire_owned().await.unwrap(),
        );
        core.spawn(async move {
            let id = transfer::next_id();
            let tls = c.tls.clone();
            let r = transfer::send_file(
                &tls,
                to,
                &fp,
                &path,
                name.clone(),
                clip,
                id,
                |done, total| {
                    c.emit(Event::Transfer(transfer::TransferEvent::Progress {
                        id,
                        outgoing: true,
                        name: name.clone(),
                        done,
                        total,
                    }));
                },
            )
            .await;
            drop(slot);
            c.emit(Event::Transfer(match r {
                Ok(()) => transfer::TransferEvent::Sent { id },
                Err(e) => transfer::TransferEvent::Failed {
                    id,
                    outgoing: true,
                    name,
                    error: c.explain(&fp, &e),
                },
            }));
        });
    }
}

/// Start whatever the carried drag needs on the host (its window is the GPUI one).
fn carry_out(core: &Arc<Core>, step: Step) {
    match step {
        step @ (Step::Start(_) | Step::Stream(_, _)) => {
            let window = core.state.lock().unwrap().carry_window.clone();
            core.emit(Event::Drag { window, step });
        }
        Step::Save(files) => {
            let dir = received_dir(core);
            let _ = std::fs::create_dir_all(&dir);
            for f in &files {
                let name = transfer::file_name(f);
                let dest = (0..1000)
                    .map(|i| {
                        if i == 0 {
                            dir.join(&name)
                        } else {
                            dir.join(format!("{name} ({i})"))
                        }
                    })
                    .find(|p| !p.exists());
                // shortcut: rename only; cache and received folder on different volumes leave the files in the cache
                if let Some(Err(e)) = dest.map(|d| std::fs::rename(f, d)) {
                    journal!("saving dragged {name}: {e}");
                }
            }
            let folder = dir.file_name().map_or_else(
                || dir.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            core.emit(Event::Notify {
                title: "Tenkai".into(),
                body: format!("Let go before the drag could start: saved to {folder}"),
            });
        }
        Step::Wait => {}
    }
}

pub fn cancel(id: u64) {
    transfer::cancel(id);
}

/// Open the file manager with `path` selected.
pub fn reveal(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let r = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("explorer")
            .arg("/select,")
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    r.map(drop).map_err(|e| e.to_string())
}

/// `tenkai --send <files…>` (Windows Send to): the files to send, if launched that way.
pub fn send_args(args: &[String]) -> Vec<PathBuf> {
    args.iter()
        .skip_while(|a| *a != "--send")
        .skip(1)
        .map(PathBuf::from)
        .collect()
}

/// Windows: a "Tenkai" entry in Explorer's Send to menu (a shortcut to `tenkai --send`), refreshed each start
/// so it follows the installed exe.
#[cfg(target_os = "windows")]
pub fn install_send_to() {
    use std::os::windows::process::CommandExt;
    let (Ok(exe), Ok(appdata)) = (std::env::current_exe(), std::env::var("APPDATA")) else {
        return;
    };
    let link = PathBuf::from(appdata).join(r"Microsoft\Windows\SendTo\Tenkai.lnk");
    let q = |p: &std::path::Path| p.display().to_string().replace('\'', "''");
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='--send';$s.IconLocation='{},0';$s.Save()",
        q(&link),
        q(&exe),
        q(&exe)
    );
    // shortcut: the entry outlives an uninstall (harmless: it points at a missing exe)
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(0x0800_0000)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_args_takes_only_what_follows_the_send_flag() {
        let args = [
            "tenkai".into(),
            "--autostart".into(),
            "--send".into(),
            "a.txt".into(),
            "/tmp/b".into(),
        ];
        assert_eq!(
            send_args(&args),
            vec![PathBuf::from("a.txt"), PathBuf::from("/tmp/b")]
        );
        assert!(send_args(&["tenkai".into()]).is_empty());
    }
}
