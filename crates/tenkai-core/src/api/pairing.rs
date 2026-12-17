// Modified for Tenkai (2026).

//! Pairing prompts, answers, and forgetting a device. The prompt is UI-side: the UI listens for
//! `Event::PairRequest` and answers through [`Core::answer_pair`].

use crate::{
    event::Event,
    kvm,
    network::discovery::{self, Peer},
    settings::PairedDevice,
    state::portal_label,
    Core,
};
use std::net::SocketAddr;
use tokio::sync::oneshot;

impl Core {
    /// Ask a nearby device's user to pair. Emits `Event::PairCode` once the code both screens show is
    /// known; resolves with their answer (`accepted`, `declined`, `noAnswer`, `unknown`). An error is
    /// already a message for the user (and is logged with the raw cause).
    pub async fn pair(&self, fingerprint: String) -> Result<kvm::PairAnswer, String> {
        let peer = self
            .state
            .lock()
            .unwrap()
            .live_peers()
            .find(|p| p.info.fingerprint == fingerprint)
            .cloned()
            .ok_or("device is no longer on the network")?;
        // the connection only goes through if the device there holds the certificate discovery announced
        let show = |code: String| {
            self.emit(Event::PairCode {
                fingerprint: fingerprint.clone(),
                code,
            })
        };
        let answer = match kvm::request_pair(
            &self.tls,
            SocketAddr::new(peer.addr, peer.info.kvm_port),
            &fingerprint,
            show,
        )
        .await
        {
            Ok(answer) => answer,
            Err(e) => {
                let reason = self.explain_pair(&fingerprint, &e);
                journal!(
                    "pairing with {} ({}) failed: {e}",
                    peer.info.alias,
                    &fingerprint[..fingerprint.len().min(12)]
                );
                return Err(reason);
            }
        };
        if answer == kvm::PairAnswer::Accepted {
            self.paired(&fingerprint, &peer.info.alias, peer.info.mac.as_deref());
            // a new device starts on the right, full height; the other side follows on its opposite edge
            self.place_new(&fingerprint).await;
        } else {
            journal!(
                "pairing with {} ({}) ended: {answer:?}",
                peer.info.alias,
                &fingerprint[..fingerprint.len().min(12)]
            );
        }
        Ok(answer)
    }

    /// The UI's answer to `Event::PairRequest`.
    pub fn answer_pair(&self, id: u64, accept: bool) {
        if let Some(tx) = self.state.lock().unwrap().pending.remove(&id) {
            let _ = tx.send(accept);
        }
    }

    pub fn unpair(&self, fingerprint: String) {
        // tell it first (its address goes with the pairing), so it drops this one and its glow too
        if let Some(to) = self
            .state
            .lock()
            .unwrap()
            .addr(&fingerprint, |i| i.kvm_port)
        {
            let (tls, fp) = (self.tls.clone(), fingerprint.clone());
            self.spawn(async move {
                let _ = kvm::unpair(&tls, to, &fp).await;
            });
        }
        self.forget(&fingerprint);
    }

    /// Drop a paired device here: pairing, portal and its overlay.
    pub fn forget(&self, fingerprint: &str) {
        crate::audio::stop_serving_sound(Some(fingerprint));
        self.state.lock().unwrap().settings.unpair(fingerprint);
        self.host.close_window(&portal_label(fingerprint));
        self.emit(Event::Paired);
        self.host.refresh_tray();
    }

    /// `e` from pairing with device `fp`, as a message the user can act on (`kvm::explain_pair`).
    pub fn explain_pair(&self, fp: &str, e: &std::io::Error) -> String {
        let (alias, os, heard) = self.state.lock().unwrap().who(fp);
        kvm::explain_pair(
            e,
            &alias,
            &os,
            &kvm::hint(std::env::consts::OS, &os, &alias, heard),
        )
    }

    /// The KVM receiver's incoming request: ask this computer's user to pair `fp` and show `code`.
    pub(crate) async fn ask_pair(&self, fp: &str, code: String) -> kvm::PairAnswer {
        // the fingerprint is proven by the connection; its address may differ from the one discovery
        // heard (several interfaces, VPN, vEthernet), and a peer a few heartbeats stale still counts
        let from = self.state.lock().unwrap().peers.get(fp).cloned();
        let Some(from) = from else {
            journal!(
                "pairing request from {} ({fp}) ignored: not heard on the network",
                fp.get(..12).unwrap_or(fp)
            );
            return kvm::PairAnswer::Unknown;
        };
        // a prompt hidden in the tray would just time out
        self.host.show_main();
        self.emit(Event::Notify {
            title: "Tenkai".into(),
            body: format!("{} wants to pair · open Tenkai to answer", from.info.alias),
        });
        let answer = self.ask_user(&from, code).await;
        if answer == kvm::PairAnswer::Accepted {
            self.paired(fp, &from.info.alias, from.info.mac.as_deref());
        } else {
            journal!(
                "pairing request from {} ({fp}) ended: {answer:?}",
                from.info.alias
            );
        }
        answer
    }

    /// Show a pairing prompt (with the `code` both screens show) and wait for the user (or time out →
    /// no answer). The UI closes the sheet with `Event::PairRequestClosed`.
    async fn ask_user(&self, from: &Peer, code: String) -> kvm::PairAnswer {
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut s = self.state.lock().unwrap();
            s.next_request += 1;
            let id = s.next_request;
            s.pending.insert(id, tx);
            id
        };
        self.emit(Event::PairRequest {
            id,
            peer: from.clone(),
            code,
        });
        let answer = match tokio::time::timeout(kvm::PAIR_TIMEOUT, rx).await {
            Ok(Ok(true)) => kvm::PairAnswer::Accepted,
            Ok(Ok(false)) => kvm::PairAnswer::Declined,
            _ => kvm::PairAnswer::NoAnswer,
        };
        self.state.lock().unwrap().pending.remove(&id);
        self.emit(Event::PairRequestClosed(id));
        answer
    }

    /// Record an explicit, accepted pairing. A stale record for the same computer (wiped or
    /// reinstalled, so a new certificate) is replaced only if its name and self-reported hardware
    /// address match this peer and no other live peer claims that address right now; otherwise both
    /// records stay (the user can forget the old one). A placeholder address (`usable_mac`) is no
    /// identity and is dropped before any of this.
    pub(crate) fn paired(&self, fingerprint: &str, alias: &str, mac: Option<&str>) {
        let mac = mac.filter(|mac| discovery::usable_mac(mac));
        let mac_live_elsewhere =
            mac.is_some_and(|mac| {
                self.state.lock().unwrap().live_peers().any(|p| {
                    p.info.fingerprint != fingerprint && p.info.mac.as_deref() == Some(mac)
                })
            });
        let mut s = self.state.lock().unwrap();
        let old = s
            .settings
            .replace_old_identity(fingerprint, alias, mac, mac_live_elsewhere);
        if let Some(mac) = mac {
            s.settings.macs.insert(fingerprint.into(), mac.into());
        }
        s.settings.pair(PairedDevice {
            fingerprint: fingerprint.into(),
            alias: alias.into(),
        });
        drop(s);
        if let Some(old) = old {
            journal!(
                "pairing with {alias} replaced its old identity {}… (same hardware, explicit pairing)",
                &old[..old.len().min(12)]
            );
            // the old identity's portal/overlay belongs to a certificate that no longer exists
            self.host.close_window(&portal_label(&old));
        }
        self.emit(Event::Paired);
        self.host.refresh_tray();
    }
}
