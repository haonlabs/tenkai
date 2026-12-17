// Modified for Tenkai (2026).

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
pub fn on_service(
    core: &Arc<Core>,
    service: kvm::Service,
    fp: String,
    mut stream: crate::network::secure::Stream,
) {
    let folder = core.state.lock().unwrap().settings.sharing.folder.clone();
    let c = core.clone();
    core.spawn(async move {
        let r = match service {
            kvm::Service::Diagnostics => {
                use tokio::io::AsyncWriteExt;
                let text = c.report();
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
            kvm::Service::Sound => audio::serve(stream, false, fp).await,
            kvm::Service::Mic => audio::serve(stream, true, fp).await,
            kvm::Service::Notifications => notify::serve(stream).await,
        };
        if let Err(e) = r {
            // A terminal ends when its viewer closes the pane: EOF on the stream is the normal end.
            if e.kind() != std::io::ErrorKind::UnexpectedEof {
                journal!("{service:?}: {e}");
            }
        }
    });
}

/// The viewer side: what this computer turns on for a paired device (React's `set_listening`,
/// `set_mic`, `set_mirroring` and `open_share`). Audio and mirroring stop on their own through
/// `Event::AudioStopped` / `Event::MirrorStopped`; these calls only start and stop them.
impl Core {
    /// Play `fingerprint`'s sound here (`on`) or stop.
    pub async fn set_listening(
        self: &Arc<Self>,
        fingerprint: String,
        on: bool,
    ) -> Result<(), String> {
        audio::set_listening(self, fingerprint, on).await
    }

    /// Set `fingerprint`'s shared sound volume (0–100%). Applies live to an active playback
    /// stream and persists with the device's settings.
    pub fn set_device_volume(&self, fingerprint: &str, volume: u8) {
        let volume = volume.min(100);
        let mut s = self.state.lock().unwrap();
        audio::set_volume(fingerprint, volume);
        s.settings.set_device_volume(fingerprint, volume);
    }

    /// Use `fingerprint`'s microphone through the virtual cable (`on`) or stop.
    pub async fn set_mic(self: &Arc<Self>, fingerprint: String, on: bool) -> Result<(), String> {
        audio::set_mic(self, fingerprint, on).await
    }

    /// Whether the virtual cable that call apps see as a microphone is installed. The microphone
    /// switch asks this first, so a missing cable is a dialog (offer to install it) rather than a
    /// failed connection.
    pub async fn mic_cable_installed(self: &Arc<Self>) -> Result<bool, String> {
        audio::cable_present().await
    }

    /// Show `fingerprint`'s notifications here (`on`) or stop.
    pub async fn set_mirroring(
        self: &Arc<Self>,
        fingerprint: String,
        on: bool,
    ) -> Result<(), String> {
        notify::set_mirroring(self, fingerprint, on).await
    }

    /// Mount `fingerprint`'s shared folder and reveal it; returns where it was opened.
    pub async fn open_share(self: &Arc<Self>, fingerprint: String) -> Result<String, String> {
        share::open(self, fingerprint).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kvm, settings::Settings, State};
    use std::{
        collections::HashMap,
        path::PathBuf,
        sync::{Arc, Mutex},
    };

    fn state(sharing: crate::settings::Sharing, paired: &str) -> SharedState {
        let mut settings = Settings::default();
        settings.sharing = sharing;
        settings.pair(crate::settings::PairedDevice {
            fingerprint: paired.into(),
            alias: "test".into(),
        });
        Arc::new(Mutex::new(State {
            settings,
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: crate::state::BAND.into(),
            carry_press: None,
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: Vec::<PathBuf>::new(),
        }))
    }

    #[test]
    fn services_follow_the_sharing_settings_and_pairing() {
        let sharing = crate::settings::Sharing {
            terminal: true,
            notifications: true,
            ..Default::default()
        };
        let s = state(sharing, "fp");
        assert!(allow_service(&s, kvm::Service::Shell, "fp"));
        assert!(allow_service(&s, kvm::Service::Notifications, "fp"));
        assert!(
            !allow_service(&s, kvm::Service::Files, "fp"),
            "no folder shared"
        );
        assert!(!allow_service(&s, kvm::Service::Mic, "fp"), "mic off");
        assert!(
            !allow_service(&s, kvm::Service::Shell, "other"),
            "not paired"
        );
        assert!(
            allow_service(&s, kvm::Service::Diagnostics, "fp"),
            "diagnostics need only pairing"
        );
    }
}
