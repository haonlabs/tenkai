// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! The services a paired device may open here: terminal, files, sound, mic, notifications.

use crate::{
    checks::report,
    kvm,
    network::secure::Stream,
    notify,
    AppState,
};
#[cfg(desktop)]
use crate::{audio, shell, share};
use tenkai_core::journal;

/// Whether `fp` may use `service` here, per the sharing settings.
pub(crate) fn allow_service(state: &AppState, service: kvm::Service, fp: &str) -> bool {
    let s = state.lock().unwrap();
    let sh = &s.settings.sharing;
    s.settings.is_paired(fp)
        && match service {
            kvm::Service::Shell => cfg!(desktop) && sh.terminal,
            kvm::Service::Files => cfg!(desktop) && sh.folder.is_some(),
            kvm::Service::Sound => cfg!(desktop) && sh.sound,
            kvm::Service::Notifications => sh.notifications,
            kvm::Service::Mic => cfg!(desktop) && sh.mic,
            kvm::Service::Diagnostics => true,
        }
}

/// Runs `service` for the paired device on `stream`.
pub(crate) fn on_service(app: &tauri::AppHandle, state: &AppState, service: kvm::Service, mut stream: Stream) {
    let folder = state.lock().unwrap().settings.sharing.folder.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let r = match service {
            kvm::Service::Diagnostics => {
                use tokio::io::AsyncWriteExt;
                let text = report(&app);
                match stream.write_all(text.as_bytes()).await {
                    Ok(()) => stream.shutdown().await,
                    Err(e) => Err(e),
                }
            }
            #[cfg(desktop)]
            kvm::Service::Shell => shell::serve(stream).await,
            #[cfg(desktop)]
            kvm::Service::Files => match folder {
                Some(root) => share::serve(stream, root).await,
                None => Ok(()),
            },
            #[cfg(desktop)]
            kvm::Service::Sound => audio::serve(stream, false).await,
            #[cfg(desktop)]
            kvm::Service::Mic => audio::serve(stream, true).await,
            kvm::Service::Notifications => notify::serve(stream).await,
        };
        if let Err(e) = r {
            journal!("{service:?}: {e}");
        }
    });
}
