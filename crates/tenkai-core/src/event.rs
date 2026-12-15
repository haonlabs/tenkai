// Modified for Tenkai (2026).
//! Everything the app logic tells the UI, in one channel with no UI toolkit in it.
//!
//! The host drains it once and fans it out to its own windows (GPUI's `Entity<AppState>`). Pieces
//! C2b–C2d added their variants here as those domains moved into `Core`.

use crate::{
    carry::Step,
    network::{discovery::Peer, telemetry::SpatialPacket, transfer::TransferEvent},
    platform::Edge,
};

#[derive(Clone, Debug)]
pub enum Event {
    /// this computer, its permissions or the device map changed (React's `device`)
    Device,
    /// a nearby device arrived or changed
    Peer(Peer),
    /// a pairing was made or dropped, either way
    Paired,
    /// a crossing started
    KvmStarted { y: f32, device: String },
    /// the session ended, with why if it failed
    KvmEnded { error: Option<String> },
    /// cursor lock on or off (Scroll Lock / F14)
    Lock(bool),
    /// overlay `window` draws a portal leaving on `edge`
    PortalEdge { window: String, edge: Edge },
    /// the cursor is `proximity` of the way into overlay `window` at `y`
    Hover {
        window: String,
        y: f32,
        proximity: f32,
    },
    /// glow/drop effects for overlay `window`
    Spatial {
        window: String,
        packet: SpatialPacket,
    },
    /// a native notification the user should see
    Notify { title: String, body: String },
    /// file transfer progress or result
    Transfer(TransferEvent),
    /// updater download progress
    Update { done: u64, total: u64 },
    /// files handed to Tenkai (Send to / Open With): the main window asks where to send them
    Outbox,
    /// the clipboard history changed (React's `clip-history`)
    ClipHistory,
    /// playing another device's sound (`mic`: its microphone) stopped on its own
    AudioStopped {
        mic: bool,
        device: String,
        error: String,
    },
    /// mirroring another device's notifications stopped on its own
    MirrorStopped { device: String, error: String },
    /// host-internal: start a native drag from overlay `window`
    Drag { window: String, step: Step },
    /// host-internal: hold the carried drag's button on overlay `window`, then start it
    HoldDrag { window: String, step: Step },
    /// ask this computer's user to pair a nearby device (React's `pair-request`)
    PairRequest { id: u64, peer: Peer, code: String },
    /// that prompt was answered or timed out (React's `pair-request-closed`)
    PairRequestClosed(u64),
    /// the code both screens show while pairing with `fingerprint` (React's `pair-code`)
    PairCode { fingerprint: String, code: String },
    /// Tenkai was paused or resumed (the header switch, the tray, or an automatic watcher)
    Pause {
        paused: bool,
        /// why, while paused: `Manual` (the switch), `Auto` (a full-screen game), or `NoPeer`
        /// (no paired device nearby)
        reason: Option<crate::pause::PauseReason>,
    },
}
