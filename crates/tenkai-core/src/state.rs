// Modified for Tenkai (2026).
//! The shared state every Core method locks: settings, peers, the live session, pending prompts.

use crate::{
    carry::Carry,
    kvm,
    network::{
        discovery::{self, DeviceInfo, Peer},
        telemetry, transfer,
    },
    platform::Portal,
    settings::Settings,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64},
        Arc, Mutex,
    },
};
use tokio::sync::oneshot;

/// While another device drives this one: the band on the edge leading back to it.
pub const BAND: &str = "edge-overlay";
pub const MAIN_WINDOW: &str = "main";

/// Telemetry, transfer and kvm ports this device listens on.
pub const PORTS: (u16, u16, u16) = (telemetry::PORT, transfer::PORT, kvm::PORT);

/// Overlay window of the portal leading to device `fp`.
pub fn portal_label(fp: &str) -> String {
    format!("portal-{}", &fp[..fp.len().min(24)])
}

/// This computer's mouse & keyboard are on another device right now.
pub static DRIVING: AtomicBool = AtomicBool::new(false);

/// Driver left-button-ups injected by a driven session. A file drag's button-down is posted to the main
/// thread while the up is injected at once by the session task; this lets the closure notice an up that
/// raced past it and lift the button again instead of leaving it stuck.
pub static DRIVER_UPS: AtomicU64 = AtomicU64::new(0);

/// Everything the app logic knows, behind one lock.
pub struct State {
    pub settings: Settings,
    pub peers: HashMap<String, Peer>,
    pub last_y: f32,
    /// while another device drives this one: its fingerprint and our band on the edge leading back to it
    pub session: Option<(String, Portal)>,
    /// files of an OS drag hovering one of our overlays right now
    pub hover: Option<Vec<PathBuf>>,
    /// the next Drop on an overlay is our own hand-off of a drag to the other device, not a transfer
    pub handoff: bool,
    /// file drags carried across the edge, waiting for their files or the held cursor
    pub carry: Carry,
    /// overlay the carried drag starts from (the one under the cursor)
    pub carry_window: String,
    /// overlay that caught the synthetic press of a drag coming back with the cursor. The tracker
    /// gives it back to click-through once that button is up; the app sets it, the tracker clears it.
    pub carry_press: Option<String>,
    /// pairing prompts waiting for the user's answer
    pub pending: HashMap<u64, oneshot::Sender<bool>>,
    pub next_request: u64,
    /// files that arrived in the last burst, for Ctrl+Alt+V
    pub recent: Vec<PathBuf>,
    /// files handed to Tenkai by Send to / Open With, waiting for the user to pick a device
    pub outbox: Vec<PathBuf>,
}

/// The one handle every task, command and window callback clones.
pub type SharedState = Arc<Mutex<State>>;

/// Whether a live peer can be controlled right now: matching protocol, input permission granted,
/// and currently available (awake, not locally paused, not behind an unreachable lock/UAC screen).
pub fn peer_controllable(peer: &Peer) -> bool {
    peer.info.proto == kvm::PROTOCOL && peer.info.controllable && peer.info.available
}

impl State {
    pub fn live_peers(&self) -> impl Iterator<Item = &Peer> {
        self.peers
            .values()
            .filter(|p| p.seen.elapsed() < discovery::STALE)
    }

    /// Whether any paired device is live on the network and can currently be controlled.
    pub fn has_live_paired_peer(&self) -> bool {
        self.live_peers()
            .any(|p| self.settings.is_paired(&p.info.fingerprint) && peer_controllable(p))
    }

    /// A paired device we know an address for (not only live ones: a few lost heartbeats must not
    /// lock it out mid-use).
    pub fn paired_peer(&self, fp: &str) -> Option<&Peer> {
        self.peers.get(fp).filter(|_| self.settings.is_paired(fp))
    }

    pub fn addr(&self, fp: &str, port: impl Fn(&DeviceInfo) -> u16) -> Option<SocketAddr> {
        self.paired_peer(fp)
            .map(|p| SocketAddr::new(p.addr, port(&p.info)))
    }

    /// Name and OS of device `fp` for messages, and whether its announcements still arrive.
    pub fn who(&self, fp: &str) -> (String, String, bool) {
        if let Some(p) = self.peers.get(fp) {
            return (
                p.info.alias.clone(),
                p.info.os.clone(),
                p.seen.elapsed() < discovery::STALE,
            );
        }
        let alias = self
            .settings
            .paired
            .iter()
            .find(|d| d.fingerprint == fp)
            .map_or_else(|| "The other device".into(), |d| d.alias.clone());
        (alias, String::new(), false)
    }
}
