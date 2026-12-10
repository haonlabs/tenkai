// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! The services a paired device may open here: terminal, files, sound, mic, notifications.

use crate::{audio, kvm, notify, share, shell, state::SharedState, Core};
use std::sync::Arc;

/// Whether `fp` may use `service` here, per the sharing settings.
pub fn allow_service(state: &SharedState, service: kvm::Service, fp: &str) -> bool {
    let s = state.lock().unwrap();
    let sh = &s.settings.sharing;
    s.settings.is_paired(fp)
        && match service {
            kvm::Service::Shell => sh.terminal,
            kvm::Service::Files => sh.folder.is_some(),
            kvm::Service::Sound => sh.sound,
            kvm::Service::Notifications => sh.notifications,
            kvm::Service::Mic => sh.mic,
            kvm::Service::Diagnostics => true,
        }
}

/// Runs `service` for the paired device on `stream`.
pub fn on_service(core: &Arc<Core>, service: kvm::Service, mut stream: crate::network::secure::Stream) {
    let folder = core.state.lock().unwrap().settings.sharing.folder.clone();
    let c = core.clone();
    core.spawn(async move {
        let r = match service {
            kvm::Service::Diagnostics => {
                use tokio::io::AsyncWriteExt;
                let text = c.host.diagnostics();
                match stream.write_all(text.as_bytes()).await {
                    Ok(()) => stream.shutdown().await,
                    Err(e) => Err(e),
                }
            }
            kvm::Service::Shell => shell::serve(stream).await,
            kvm::Service::Files => match folder {
                Some(root) => share::serve(stream, root).await,
                None => Ok(()),
            },
            kvm::Service::Sound => audio::serve(stream, false).await,
            kvm::Service::Mic => audio::serve(stream, true).await,
            kvm::Service::Notifications => notify::serve(stream).await,
        };
        if let Err(e) = r {
            journal!("{service:?}: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kvm, settings::Settings, State};
    use std::{collections::HashMap, path::PathBuf, sync::{Arc, Mutex}};

    fn state(sharing: crate::settings::Sharing, paired: &str) -> SharedState {
        let mut settings = Settings::default();
        settings.sharing = sharing;
        settings.pair(crate::settings::PairedDevice { fingerprint: paired.into(), alias: "test".into() });
        Arc::new(Mutex::new(State {
            settings,
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: crate::state::BAND.into(),
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: Vec::<PathBuf>::new(),
        }))
    }

    #[test]
    fn services_follow_the_sharing_settings_and_pairing() {
        let mut sharing = crate::settings::Sharing::default();
        sharing.terminal = true;
        sharing.notifications = true;
        let s = state(sharing, "fp");
        assert!(allow_service(&s, kvm::Service::Shell, "fp"));
        assert!(allow_service(&s, kvm::Service::Notifications, "fp"));
        assert!(!allow_service(&s, kvm::Service::Files, "fp"), "no folder shared");
        assert!(!allow_service(&s, kvm::Service::Mic, "fp"), "mic off");
        assert!(!allow_service(&s, kvm::Service::Shell, "other"), "not paired");
        assert!(allow_service(&s, kvm::Service::Diagnostics, "fp"), "diagnostics need only pairing");
    }
}
