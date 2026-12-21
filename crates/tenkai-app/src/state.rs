//! The one place the UI state lives: Core's `Event` channel is drained here into
//! `Entity<AppState>`, and every view observes that entity.
//!
//! Rule: views never poll Core. They read this snapshot and call a Core method for actions;
//! Core tells them what changed through [`AppState::apply`].

use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Instant};

use gpui::{App, Entity};
use tenkai_core::{
    Core, Event,
    api::device::Device,
    network::{
        discovery::{Peer, STALE},
        transfer::TransferEvent,
    },
    platform::{Edge, Rect},
    settings::Look,
};

/// The three tabs in the header. Every old sidebar page now lives in one of these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Devices,
    Feel,
    Sharing,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Devices, Tab::Feel, Tab::Sharing];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Devices => "Devices",
            Tab::Feel => "Feel",
            Tab::Sharing => "Sharing",
        }
    }
}

/// A sheet over the tabs. Terminal takes the window instead of drawing a sheet frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    About,
    Update,
    Outbox,
    Terminal,
    #[cfg(debug_assertions)]
    Marks,
}

impl Sheet {
    /// The sheet's title, for the shell's frame and tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn label(self) -> &'static str {
        match self {
            Sheet::About => "About",
            Sheet::Update => "Update",
            Sheet::Outbox => "Outbox",
            Sheet::Terminal => "Terminal",
            #[cfg(debug_assertions)]
            Sheet::Marks => "Marks",
        }
    }
}

/// Where `TENKAI_ROUTE` starts the window: a tab, or a sheet over the default tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Tab(Tab),
    Sheet(Sheet),
}

impl Place {
    /// A place name from the shell's route hook (`TENKAI_ROUTE`), tolerant of case,
    /// spaces, dashes and underscores. Old page names map onto their new home.
    /// Debug builds only; release builds ignore the hook.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    pub fn parse(name: &str) -> Option<Self> {
        let name = name
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-', '_'], "");
        Some(match name.as_str() {
            "home" | "devices" | "pairing" | "checks" | "calibrate" | "remote" | "addbyip"
            | "addhost" => Self::Tab(Tab::Devices),
            "feel" | "pointer" | "portal" => Self::Tab(Tab::Feel),
            "sharing" | "clip" | "cliphistory" | "transfers" => Self::Tab(Tab::Sharing),
            "about" => Self::Sheet(Sheet::About),
            "update" | "updateprompt" => Self::Sheet(Sheet::Update),
            "outbox" => Self::Sheet(Sheet::Outbox),
            "terminal" => Self::Sheet(Sheet::Terminal),
            #[cfg(debug_assertions)]
            "mark" | "marks" => Self::Sheet(Sheet::Marks),
            _ => return None,
        })
    }
}

/// Debug builds can open straight on a screen (`TENKAI_ROUTE=pairing|checks`), for screenshots
/// without a second device to click through the tabs. Release builds always take the normal route.
#[cfg(debug_assertions)]
fn demo_route() -> Option<Place> {
    std::env::var("TENKAI_ROUTE")
        .ok()
        .and_then(|name| Place::parse(&name))
}

#[cfg(not(debug_assertions))]
fn demo_route() -> Option<Place> {
    None
}

/// One pairing prompt waiting for this user's answer (`Event::PairRequest`).
#[derive(Clone, Debug)]
pub struct PairPrompt {
    pub id: u64,
    pub alias: String,
    pub os: String,
    /// the address the request came from, quoted in the sheet
    pub addr: String,
    pub code: String,
}

/// What the overlay windows have been told, per window label. S6 renders from this.
#[derive(Clone, Debug, Default)]
pub struct OverlayState {
    pub edge: Option<Edge>,
    pub hover: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferState {
    Active,
    Sent,
    Saved(PathBuf),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct TransferRow {
    pub id: u64,
    pub outgoing: bool,
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub state: TransferState,
    /// when the row first appeared, for the speed and time-left estimate
    pub start: Instant,
    /// when it finished; the card fades it out.
    pub ended: Option<Instant>,
}

/// A crossing in progress, for the title bar and Home.
#[derive(Clone, Debug)]
pub struct Kvm {
    pub y: f32,
    pub device: String,
}

/// The Remote panel's own state (React's `Remote.tsx` useStates): which paired device it acts on
/// and what this computer has turned on for it. Core stops sound, mic and mirroring by itself when
/// the link drops or the other side stops sharing, so those stops land here and put the switches back.
#[derive(Clone, Debug, Default)]
pub struct RemotePanel {
    /// the paired device the panel acts on; `None` until the first action or pick
    pub device: Option<String>,
    pub sound: bool,
    pub mic: bool,
    pub mirror: bool,
    /// a Core call for this panel is still running
    pub busy: bool,
    pub error: Option<String>,
}

impl RemotePanel {
    /// Point the panel at `device`. A different device starts with everything off and no error.
    pub fn select(&mut self, device: &str) {
        if self.device.as_deref() != Some(device) {
            *self = Self::default();
            self.device = Some(device.to_string());
        }
    }

    /// Core stopped sound or the microphone on its own (`Event::AudioStopped`).
    pub fn audio_stopped(&mut self, device: &str, mic: bool, error: &str) {
        if self.device.as_deref() == Some(device) {
            if mic {
                self.mic = false;
            } else {
                self.sound = false;
            }
            self.error = Some(error.to_string());
        }
    }

    /// Core stopped mirroring on its own (`Event::MirrorStopped`).
    pub fn mirror_stopped(&mut self, device: &str, error: &str) {
        if self.device.as_deref() == Some(device) {
            self.mirror = false;
            self.error = Some(error.to_string());
        }
    }
}

pub struct AppState {
    /// actions call Core through this; the snapshot below is only for rendering
    pub core: Arc<Core>,
    /// where received files go, quoted in views and passed to `Core::device`
    pub downloads: PathBuf,
    /// this computer, its pairings, portals, sharing and cursor prefs
    pub device: Device,
    pub peers: HashMap<String, Peer>,
    pub screens: Vec<Rect>,
    /// the tab in the header
    pub tab: Tab,
    /// the sheet over the tabs; `None` when the tab is in front
    pub sheet: Option<Sheet>,
    pub overlays: HashMap<String, OverlayState>,
    pub prompts: Vec<PairPrompt>,
    pub pair_codes: HashMap<String, String>,
    pub transfers: Vec<TransferRow>,
    pub kvm: Option<Kvm>,
    pub locked: bool,
    pub notices: Vec<String>,
    pub update: Option<(u64, u64)>,
    /// bumped on every clipboard-history event; S9 refetches when it changes
    pub clip_revision: u64,
    /// files handed to Tenkai, waiting for a device
    pub outbox: Vec<PathBuf>,
    pub look: Look,
    pub sound: bool,
    /// Tenkai is paused for any reason (manual switch, tray, or an automatic watcher)
    pub paused: bool,
    /// why it is paused, so the pill can say why instead of just "Paused"
    pub pause_reason: Option<tenkai_core::PauseReason>,
    /// Pause automatically while a full-screen game runs (part 2 uses it)
    pub auto_pause_for_games: bool,
    /// Pause automatically while no paired device is reachable on the network
    pub auto_pause_without_device: bool,
    /// the Remote panel's target and switches (S10)
    pub remote: RemotePanel,
    /// the virtual-cable install the microphone switch is waiting on, when its cable is missing
    pub cable: Option<crate::cable::CableSetup>,
    /// the automatic update check's memory for this run: "Later" keeps that version quiet
    pub auto_update: crate::updater::AutoUpdate,
    /// The OS permissions this computer needs, refreshed while the app runs (see
    /// `spawn_permission_watch`). Empty until the first check finishes.
    pub permissions: Vec<tenkai_core::platform::Permission>,
    /// Set when the user tried to turn on a sharing feature whose permission is reliably missing;
    /// Sharing shows an inline card with Open Settings instead of saving the switch.
    pub permission_block: Option<tenkai_core::platform::PermissionId>,
    /// Last error from a permission fix button (UAC declined, settings failed to open).
    pub permission_notice: Option<String>,
}

impl AppState {
    pub fn new(core: Arc<Core>, downloads: PathBuf, screens: Vec<Rect>) -> Self {
        let device = core.device(downloads.clone());
        let (look, sound, outbox, auto_pause_for_games, auto_pause_without_device) = {
            let s = core.state.lock().unwrap();
            (
                s.settings.look,
                s.settings.sound,
                s.outbox.clone(),
                s.settings.auto_pause_for_games,
                s.settings.auto_pause_without_device,
            )
        };
        // a launch that was handed files (`--send`) opens the Outbox sheet, like the Tauri build
        let (tab, sheet) = match demo_route() {
            Some(Place::Tab(tab)) => (tab, None),
            Some(Place::Sheet(sheet)) => (Tab::default(), Some(sheet)),
            None if outbox.is_empty() => (Tab::default(), None),
            None => (Tab::default(), Some(Sheet::Outbox)),
        };
        Self {
            core,
            downloads,
            device,
            peers: HashMap::new(),
            screens,
            tab,
            sheet,
            overlays: HashMap::new(),
            prompts: Vec::new(),
            pair_codes: HashMap::new(),
            transfers: Vec::new(),
            kvm: None,
            locked: false,
            notices: Vec::new(),
            update: None,
            clip_revision: 0,
            outbox,
            look,
            sound,
            paused: tenkai_core::pause::paused(),
            pause_reason: tenkai_core::pause::reason(),
            auto_pause_for_games,
            auto_pause_without_device,
            remote: RemotePanel::default(),
            cable: None,
            auto_update: Default::default(),
            permissions: Vec::new(),
            permission_block: None,
            permission_notice: None,
        }
    }

    /// One Core event, applied. The caller notifies the views once per batch.
    pub fn apply(&mut self, event: Event) {
        match event {
            // pairings, portals, sharing, hosts and the outbox are all in `Core::device`
            Event::Device | Event::Paired => self.sync(),
            Event::Peer(peer) => {
                self.peers.insert(peer.info.fingerprint.clone(), peer);
            }
            Event::KvmStarted { y, device } => self.kvm = Some(Kvm { y, device }),
            Event::KvmEnded { error } => {
                self.kvm = None;
                if let Some(error) = error {
                    self.notice(error);
                }
            }
            Event::Lock(locked) => self.locked = locked,
            Event::PortalEdge { window, edge } => self.overlay(&window).edge = Some(edge),
            Event::Hover {
                window,
                y,
                proximity,
            } => self.overlay(&window).hover = Some((y, proximity)),
            Event::Spatial { window, .. } => {
                self.overlay(&window);
            }
            Event::Notify { title, body } => {
                // the window may be hidden in the menu bar: this is how the user actually sees it
                crate::notify::show(&title, &body);
                self.notice(format!("{title}: {body}"));
            }
            Event::Transfer(event) => self.transfer(event),
            Event::Update { done, total } => self.update = Some((done, total)),
            Event::Pause { paused, reason } => {
                self.paused = paused;
                self.pause_reason = reason;
            }
            Event::Outbox => {
                self.sync();
                self.open(Sheet::Outbox);
            }
            Event::ClipHistory => self.clip_revision = self.clip_revision.wrapping_add(1),
            Event::AudioStopped { mic, device, error } => {
                self.remote.audio_stopped(&device, mic, &error);
                self.notice(format!(
                    "{} on {device} stopped: {error}",
                    if mic { "Microphone" } else { "Sound" }
                ))
            }
            Event::MirrorStopped { device, error } => {
                self.remote.mirror_stopped(&device, &error);
                self.notice(format!("Mirroring to {device} stopped: {error}"))
            }
            // a carried drag: hold the button where the cursor came back, or start what arrived after
            Event::Drag { window, step } => {
                self.overlay(&window);
                crate::windows::overlay::carry_out(&window, step);
            }
            Event::HoldDrag { window, step } => {
                self.overlay(&window);
                crate::windows::overlay::hold_drag(&self.core, &window, step);
            }
            Event::PairRequest { id, peer, code } => {
                self.prompts.retain(|p| p.id != id);
                self.prompts.push(PairPrompt {
                    id,
                    alias: peer.info.alias,
                    os: peer.info.os,
                    addr: peer.addr.to_string(),
                    code,
                });
                // the modal covers the window wherever the user is; no page changes
            }
            Event::PairRequestClosed(id) => self.prompts.retain(|p| p.id != id),
            Event::PairCode { fingerprint, code } => {
                self.pair_codes.insert(fingerprint, code);
            }
        }
    }

    /// Refresh everything that lives in `Core`'s shared state rather than in an event payload.
    pub fn sync(&mut self) {
        self.device = self.core.device(self.downloads.clone());
        // a code that finished pairing is no longer shown as waiting
        let paired: Vec<String> = self
            .device
            .paired
            .iter()
            .map(|p| p.fingerprint.clone())
            .collect();
        self.pair_codes.retain(|fp, _| !paired.contains(fp));
        let s = self.core.state.lock().unwrap();
        self.look = s.settings.look;
        self.sound = s.settings.sound;
        self.auto_pause_for_games = s.settings.auto_pause_for_games;
        self.auto_pause_without_device = s.settings.auto_pause_without_device;
        self.paused = tenkai_core::pause::paused();
        self.pause_reason = tenkai_core::pause::reason();
        self.outbox = s.outbox.clone();
    }

    /// Replace the cached list with Core's current one. Core emits `Peer` only on an arrival or a
    /// change, so heartbeats (`seen`) are refreshed from `Core::peers()` on the display tick.
    pub fn refresh_peers(&mut self, peers: Vec<Peer>) {
        self.peers = peers
            .into_iter()
            .map(|peer| (peer.info.fingerprint.clone(), peer))
            .collect();
    }

    /// Peers heard within `STALE`, newest name order.
    pub fn live_peers(&self) -> Vec<&Peer> {
        let mut peers: Vec<&Peer> = self
            .peers
            .values()
            .filter(|p| p.seen.elapsed() < STALE)
            .collect();
        peers.sort_by_key(|p| p.info.alias.to_lowercase());
        peers
    }

    pub fn is_paired(&self, fingerprint: &str) -> bool {
        self.device
            .paired
            .iter()
            .any(|p| p.fingerprint == fingerprint)
    }

    /// Switch tabs; a sheet in front closes, because the user asked for the tab.
    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.sheet = None;
    }

    /// Open a sheet over the current tab.
    pub fn open(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
    }

    pub fn close_sheet(&mut self) {
        self.sheet = None;
    }

    /// An automatic update prompt must not take the window from the user: a sheet is open, a
    /// pairing prompt is waiting, or an input session is live in either direction.
    pub fn busy_for_update(&self) -> bool {
        self.sheet.is_some()
            || !self.prompts.is_empty()
            || self.kvm.is_some()
            || tenkai_core::DRIVING.load(std::sync::atomic::Ordering::SeqCst)
            || self.core.state.lock().unwrap().session.is_some()
    }

    /// The click tick; persisted with the rest of the settings.
    pub fn set_sound(&mut self, on: bool) {
        self.sound = on;
        let mut s = self.core.state.lock().unwrap();
        s.settings.sound = on;
        s.settings.save();
    }

    /// The header switch and the tray's Pause/Resume: a manual pause, saved across restarts.
    /// Core ends any running input session and tells every window through `Event::Pause`.
    pub fn set_paused(&mut self, on: bool) {
        self.paused = on;
        self.core.set_paused(on, tenkai_core::PauseReason::Manual);
    }

    /// Whether the full-screen-game watcher may pause Tenkai (part 2 reads this setting).
    pub fn set_auto_pause_for_games(&mut self, on: bool) {
        self.auto_pause_for_games = on;
        let mut s = self.core.state.lock().unwrap();
        s.settings.auto_pause_for_games = on;
        s.settings.save();
    }

    /// Whether the no-paired-device watcher may pause Tenkai. Turning it off lifts that watcher's
    /// pause on its next sample (a manual pause stays).
    pub fn set_auto_pause_without_device(&mut self, on: bool) {
        self.auto_pause_without_device = on;
        let mut s = self.core.state.lock().unwrap();
        s.settings.auto_pause_without_device = on;
        s.settings.save();
    }

    /// Accent, motion and glow strength (Calibrate's controls).
    pub fn set_look(&mut self, look: Look) {
        self.look = look;
        let mut s = self.core.state.lock().unwrap();
        s.settings.look = look;
        s.settings.save();
    }

    fn overlay(&mut self, window: &str) -> &mut OverlayState {
        self.overlays.entry(window.to_string()).or_default()
    }

    fn notice(&mut self, text: String) {
        self.notices.push(text);
        if self.notices.len() > 40 {
            self.notices.remove(0);
        }
    }

    fn transfer(&mut self, event: TransferEvent) {
        match event {
            TransferEvent::Progress {
                id,
                outgoing,
                name,
                done,
                total,
            } => {
                let row = self.row(id);
                let start = row.start;
                *row = TransferRow {
                    id,
                    outgoing,
                    name,
                    done,
                    total,
                    state: TransferState::Active,
                    start,
                    ended: None,
                };
            }
            TransferEvent::Sent { id } => {
                if let Some(row) = self.transfers.iter_mut().find(|r| r.id == id) {
                    row.state = TransferState::Sent;
                    row.ended = Some(Instant::now());
                }
            }
            TransferEvent::File { id, path } => {
                if let Some(row) = self.transfers.iter_mut().find(|r| r.id == id) {
                    row.state = TransferState::Saved(path);
                    row.ended = Some(Instant::now());
                }
            }
            TransferEvent::Failed {
                id,
                outgoing,
                name,
                error,
            } => {
                let row = self.row(id);
                let (done, total, start) = (row.done, row.total, row.start);
                *row = TransferRow {
                    id,
                    outgoing,
                    name,
                    done,
                    total,
                    state: TransferState::Failed(error),
                    start,
                    ended: Some(Instant::now()),
                };
            }
            // clipboard payloads and drag manifests are for other pieces
            TransferEvent::Text { .. }
            | TransferEvent::ClipImage { .. }
            | TransferEvent::ClipFiles { .. }
            | TransferEvent::Manifest { .. } => {}
        }
    }

    fn row(&mut self, id: u64) -> &mut TransferRow {
        let at = match self.transfers.iter().position(|r| r.id == id) {
            Some(at) => at,
            None => {
                self.transfers.push(TransferRow {
                    id,
                    outgoing: true,
                    name: String::new(),
                    done: 0,
                    total: 0,
                    state: TransferState::Active,
                    start: Instant::now(),
                    ended: None,
                });
                // the Transfers screen is a short stack, as the React panel was
                if self.transfers.len() > 4 {
                    self.transfers.remove(0);
                }
                self.transfers.len() - 1
            }
        };
        &mut self.transfers[at]
    }

    /// Drop a finished (or cancelled) row: the ✕ on the Transfers screen.
    pub fn dismiss_transfer(&mut self, id: u64) {
        self.transfers.retain(|row| row.id != id);
    }
}

/// One task drains Core's channel into the state entity; order is the order Core emitted it.
pub fn spawn_event_drain(cx: &mut App, state: Entity<AppState>, core: &Arc<Core>) {
    let Some(mut events) = core.take_events() else {
        return;
    };
    cx.spawn(async move |cx| {
        while let Some(event) = events.recv().await {
            state.update(cx, |state, cx| {
                state.apply(event);
                cx.notify();
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Mutex, time::Instant};
    use tenkai_core::{
        Host, SharedState, State, kvm,
        network::{discovery::DeviceType, secure::Identity},
        platform::{Portal, Rect},
        settings::Settings,
    };
    use tokio::sync::watch;

    struct TestHost;

    impl Host for TestHost {
        fn screens(&self) -> Vec<Rect> {
            Vec::new()
        }
        fn open_overlay(&self, _: &str, _: Option<String>, _: Edge) -> Result<(), String> {
            Ok(())
        }
        fn place_overlay(&self, _: &str, _: &Portal) -> Result<(), String> {
            Ok(())
        }
        fn set_click_through(&self, _: &str, _: bool) {}
        fn hide_window(&self, _: &str) {}
        fn show_main(&self) {}
        fn refresh_tray(&self) {}
        fn close_window(&self, _: &str) {}
    }

    fn harness() -> AppState {
        let tls = Arc::new(tenkai_core::network::secure::Tls::new(&Identity::generate()));
        let me = tenkai_core::network::discovery::DeviceInfo {
            alias: "this mac".into(),
            device_type: DeviceType::Desktop,
            os: "macos".into(),
            fingerprint: tls.me.clone(),
            aspect_ratio: 1.6,
            telemetry_port: 1,
            transfer_port: 2,
            kvm_port: 3,
            proto: kvm::PROTOCOL,
            mac: None,
            controllable: true,
            available: true,
            text: true,
        };
        let state: SharedState = Arc::new(Mutex::new(State {
            settings: Settings::default(),
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: String::new(),
            carry_press: None,
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: Vec::new(),
        }));
        let (me, _) = watch::channel(me);
        let core = Arc::new(Core::new(Arc::new(TestHost), state, me, tls));
        AppState::new(core, std::env::temp_dir(), Vec::new())
    }

    fn peer(alias: &str, seen: Instant) -> Peer {
        Peer {
            info: tenkai_core::network::discovery::DeviceInfo {
                alias: alias.into(),
                device_type: DeviceType::Desktop,
                os: "macos".into(),
                fingerprint: format!("fp-{alias}"),
                aspect_ratio: 1.6,
                telemetry_port: 1,
                transfer_port: 2,
                kvm_port: 3,
                proto: kvm::PROTOCOL,
                mac: None,
                controllable: true,
                available: true,
                text: true,
            },
            addr: "127.0.0.1".parse().unwrap(),
            seen,
        }
    }

    #[test]
    fn peer_events_are_live_until_stale_and_prompts_route() {
        let mut app = harness();
        app.apply(Event::Peer(peer("beta", Instant::now())));
        app.apply(Event::Peer(peer("alpha", Instant::now())));
        assert_eq!(
            app.live_peers()
                .iter()
                .map(|p| p.info.alias.as_str())
                .collect::<Vec<_>>(),
            vec!["alpha", "beta"]
        );

        app.apply(Event::Peer(peer(
            "gone",
            Instant::now() - STALE - std::time::Duration::from_secs(1),
        )));
        assert_eq!(
            app.live_peers().len(),
            2,
            "a peer silent past STALE disappears from the list"
        );

        app.apply(Event::PairRequest {
            id: 7,
            peer: peer("alpha", Instant::now()),
            code: "123456".into(),
        });
        assert_eq!(app.prompts.len(), 1, "an incoming prompt is queued");
        assert_eq!(app.prompts[0].code, "123456");
        app.apply(Event::PairRequestClosed(7));
        assert!(app.prompts.is_empty());
    }

    #[test]
    fn pause_events_update_the_switch() {
        let mut app = harness();
        assert!(!app.paused);
        app.apply(Event::Pause {
            paused: true,
            reason: Some(tenkai_core::PauseReason::Auto),
        });
        assert!(app.paused);
        assert_eq!(app.pause_reason, Some(tenkai_core::PauseReason::Auto));
        app.apply(Event::Pause {
            paused: false,
            reason: None,
        });
        assert!(!app.paused);
        assert_eq!(app.pause_reason, None);
    }

    #[test]
    fn tabs_replace_the_sheet_and_the_outbox_opens_it() {
        let mut app = harness();
        app.show(Tab::Feel);
        assert_eq!(app.tab, Tab::Feel);
        app.open(Sheet::About);
        assert_eq!(app.sheet, Some(Sheet::About));
        app.show(Tab::Sharing);
        assert_eq!(app.tab, Tab::Sharing);
        assert_eq!(app.sheet, None, "switching tabs closes the sheet");

        app.apply(Event::Outbox);
        assert_eq!(app.sheet, Some(Sheet::Outbox));
        app.close_sheet();
        assert_eq!(app.sheet, None);
    }

    #[test]
    fn transfers_update_one_row_per_id() {
        let mut app = harness();
        app.apply(Event::Transfer(TransferEvent::Progress {
            id: 1,
            outgoing: true,
            name: "a.bin".into(),
            done: 10,
            total: 100,
        }));
        app.apply(Event::Transfer(TransferEvent::Progress {
            id: 1,
            outgoing: true,
            name: "a.bin".into(),
            done: 60,
            total: 100,
        }));
        assert_eq!(
            app.transfers.len(),
            1,
            "progress for the same transfer updates its row"
        );
        assert_eq!(app.transfers[0].done, 60);
        app.apply(Event::Transfer(TransferEvent::Sent { id: 1 }));
        assert_eq!(app.transfers[0].state, TransferState::Sent);
        assert!(
            app.transfers[0].ended.is_some(),
            "a finished row starts its fade clock"
        );
        app.apply(Event::Transfer(TransferEvent::Failed {
            id: 2,
            outgoing: false,
            name: "b.bin".into(),
            error: "no room".into(),
        }));
        assert_eq!(app.transfers.len(), 2);
        assert!(matches!(app.transfers[1].state, TransferState::Failed(_)));
    }

    #[test]
    fn remote_panel_belongs_to_one_device_and_follows_stops() {
        let mut app = harness();
        app.remote.select("fp-a");
        app.remote.sound = true;
        app.remote.mic = true;
        app.remote.mirror = true;

        app.apply(Event::AudioStopped {
            mic: false,
            device: "fp-b".into(),
            error: "other".into(),
        });
        assert!(
            app.remote.sound,
            "a stop on another device leaves this panel alone"
        );

        app.apply(Event::AudioStopped {
            mic: true,
            device: "fp-a".into(),
            error: "link lost".into(),
        });
        assert!(!app.remote.mic, "the microphone switch follows the stop");
        assert!(app.remote.sound, "sound keeps playing");
        assert_eq!(app.remote.error.as_deref(), Some("link lost"));

        app.remote.error = None;
        app.apply(Event::MirrorStopped {
            device: "fp-a".into(),
            error: "owner stopped sharing".into(),
        });
        assert!(!app.remote.mirror);
        assert_eq!(app.remote.error.as_deref(), Some("owner stopped sharing"));

        app.remote.select("fp-b");
        assert!(
            !app.remote.sound
                && !app.remote.mic
                && !app.remote.mirror
                && app.remote.error.is_none(),
            "a new device starts clean"
        );
        app.remote.select("fp-b");
        app.remote.sound = true;
        assert!(
            app.remote.sound,
            "picking the same device keeps the switches"
        );
    }

    #[test]
    fn old_screen_names_parse_to_their_new_place() {
        for name in [
            "home",
            "devices",
            "pairing",
            "checks",
            "calibrate",
            "Add by IP",
            "remote",
        ] {
            assert_eq!(
                Place::parse(name),
                Some(Place::Tab(Tab::Devices)),
                "{name} lives on Devices"
            );
        }
        for name in ["pointer", "portal"] {
            assert_eq!(Place::parse(name), Some(Place::Tab(Tab::Feel)));
        }
        for name in ["sharing", "clip-history", "CLIP_HISTORY", "transfers"] {
            assert_eq!(Place::parse(name), Some(Place::Tab(Tab::Sharing)));
        }
        assert_eq!(Place::parse("about"), Some(Place::Sheet(Sheet::About)));
        assert_eq!(Place::parse("update"), Some(Place::Sheet(Sheet::Update)));
        assert_eq!(
            Place::parse("update-prompt"),
            Some(Place::Sheet(Sheet::Update))
        );
        assert_eq!(Place::parse("outbox"), Some(Place::Sheet(Sheet::Outbox)));
        assert_eq!(
            Place::parse("terminal"),
            Some(Place::Sheet(Sheet::Terminal))
        );
        assert_eq!(Place::parse("not-a-screen"), None);
    }

    #[test]
    fn every_tab_and_sheet_has_a_name() {
        for tab in Tab::ALL {
            assert_eq!(Place::parse(tab.label()), Some(Place::Tab(tab)));
            assert!(!tab.label().is_empty());
        }
        for sheet in [Sheet::About, Sheet::Update, Sheet::Outbox, Sheet::Terminal] {
            assert_eq!(
                Place::parse(sheet.label()),
                Some(Place::Sheet(sheet)),
                "{} parses back to its sheet",
                sheet.label()
            );
        }
        #[cfg(debug_assertions)]
        assert_eq!(
            Place::parse(Sheet::Marks.label()),
            Some(Place::Sheet(Sheet::Marks))
        );
    }
}
