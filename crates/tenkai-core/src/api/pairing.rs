// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Pairing prompts, answers, and forgetting a device. The prompt is UI-side: the UI listens for
//! `Event::PairRequest` and answers through [`Core::answer_pair`].

use crate::{
    event::Event, kvm, network::discovery::Peer, settings::PairedDevice, state::portal_label, Core,
};
use std::net::SocketAddr;
use tokio::sync::oneshot;

impl Core {
    /// Ask a nearby device's user to pair. Emits `Event::PairCode` once the code both screens show is
    /// known; resolves with their answer (`accepted`, `declined`, `noAnswer`, `unknown`).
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
        let answer = kvm::request_pair(
            &self.tls,
            SocketAddr::new(peer.addr, peer.info.kvm_port),
            &fingerprint,
            show,
        )
        .await
        .map_err(|e| self.explain(&fingerprint, &e))?;
        if answer == kvm::PairAnswer::Accepted {
            self.paired(&fingerprint, &peer.info.alias);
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
        self.state.lock().unwrap().settings.unpair(fingerprint);
        self.host.close_window(&portal_label(fingerprint));
        self.emit(Event::Paired);
        self.host.refresh_tray();
    }

    /// The KVM receiver's incoming request: ask this computer's user to pair `fp` and show `code`.
    pub(crate) async fn ask_pair(&self, fp: &str, code: String) -> kvm::PairAnswer {
        // the fingerprint is proven by the connection; its address may differ from the one discovery
        // heard (several interfaces, VPN, vEthernet), and a peer a few heartbeats stale still counts
        let from = self.state.lock().unwrap().peers.get(fp).cloned();
        let Some(from) = from else {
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
            self.paired(fp, &from.info.alias);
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

    fn paired(&self, fingerprint: &str, alias: &str) {
        self.state.lock().unwrap().settings.pair(PairedDevice {
            fingerprint: fingerprint.into(),
            alias: alias.into(),
        });
        self.emit(Event::Paired);
        self.host.refresh_tray();
    }
}
