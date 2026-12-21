// Modified for Tenkai (2026).

//! Driving another device and being driven: crossings, sessions, the receiver, the tracker.

use super::remote;
use crate::{
    event::Event,
    kvm,
    network::{
        discovery::DeviceInfo,
        secure::{self},
        telemetry::{self, PacketType, PayloadKind, SpatialPacket},
    },
    pause,
    platform::{self, CursorSample, Edge, Injected, Portal, Rect, SpatialPlatformEngine},
    state::{portal_label, BAND, DRIVER_UPS, DRIVING, PORTS},
    Core,
};
use std::{
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::{watch, Notify};

/// Wakes `watch_controllable` immediately on local pause or OS power transitions.
static AVAILABILITY: Notify = Notify::const_new();

pub(crate) fn notify_availability() {
    AVAILABILITY.notify_one();
}

/// Whether this device can accept input right now: awake, not locally paused, and not behind a
/// lock/UAC screen Tenkai cannot type on.
pub(crate) fn local_available(asleep: bool, locally_paused: bool, blocked_secure: bool) -> bool {
    !asleep && !locally_paused && !blocked_secure
}

/// The last crossing that failed and when, for diagnostics and troubleshoot (`api::session::last_crossing`).
static LAST_CROSSING: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

/// `troubleshoot`'s live test: while set, the tracker sees the cursor at this point (button up) instead of
/// the real one.
pub static PROBE: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// The last failed crossing, as (reason, how long ago).
pub fn last_crossing() -> Option<(String, Duration)> {
    LAST_CROSSING
        .lock()
        .unwrap()
        .as_ref()
        .map(|(e, at)| (e.clone(), at.elapsed()))
}

/// Forget the last failed crossing, so troubleshoot's own attempt only reports its own failure.
pub(crate) fn reset_last_crossing() {
    *LAST_CROSSING.lock().unwrap() = None;
}

/// The reason a crossing failed, as a notification: the main window showing it is usually hidden.
/// The same reason again within 30 s stays quiet (the cursor keeps pushing the edge).
pub(crate) fn crossing_failed(core: &Core, error: String) {
    let mut last = LAST_CROSSING.lock().unwrap();
    if last
        .as_ref()
        .is_some_and(|(e, at)| *e == error && at.elapsed() < Duration::from_secs(30))
    {
        return;
    }
    journal!("couldn't cross: {error}");
    core.emit(Event::Notify {
        title: "Tenkai couldn't move over".into(),
        body: error.clone(),
    });
    *last = Some((error, std::time::Instant::now()));
}

impl Core {
    /// Clears a driven session (a stuck one holds the cursor: only the way back counts). The driver's alias, if any.
    pub fn free_driven(&self) -> Option<String> {
        let (fp, _) = self.state.lock().unwrap().session.take()?;
        kvm::end_sessions();
        self.engine.show_cursor(false);
        self.emit(band_hover(None));
        self.host.hide_window(BAND);
        self.host.refresh_tray();
        Some(self.state.lock().unwrap().who(&fp).0)
    }

    /// Hand mouse & keyboard to paired device `fingerprint` now, as if the cursor had crossed into its
    /// portal (in the middle). The tray's "Control …".
    pub async fn control(self: &Arc<Self>, fingerprint: String) -> Result<(), String> {
        if DRIVING.load(Ordering::SeqCst) {
            kvm::end_sessions();
            // let the current session give input back first
            for _ in 0..20 {
                tokio::time::sleep(Duration::from_millis(50)).await;
                if !DRIVING.load(Ordering::SeqCst) {
                    break;
                }
            }
        }
        let portal = self
            .state
            .lock()
            .unwrap()
            .settings
            .portals
            .get(&fingerprint)
            .copied();
        let portal = portal.ok_or("place that device next to a screen first")?;
        self.start_session(portal_label(&fingerprint), fingerprint, portal, 0.5, None)
    }

    /// End whatever session runs: give this computer's input back, or hand the cursor back to whoever drives it.
    pub fn disconnect(&self) {
        kvm::end_sessions();
    }

    /// The band (for being driven) and one overlay per saved portal; then the receiver and the tracker.
    pub fn start(self: &Arc<Self>) {
        if let Err(e) = self.host.open_overlay(BAND, None, Edge::Left) {
            journal!("overlay: {e}");
        }
        // paused at launch: a paused Tenkai has no portals on screen, so it builds no overlay
        // windows; resuming places them from the saved settings
        self.show_portal_windows(!pause::paused());
        platform::watch_power(notify_availability);
        self.spawn_kvm_receiver();
        self.start_auto_pause();
        self.start_pause_without_peer();
        let core = self.clone();
        self.spawn(async move { track(core).await });
    }

    /// Answers pairing requests and accepts input sessions from paired devices.
    fn spawn_kvm_receiver(self: &Arc<Self>) {
        let core = self.clone();
        self.spawn(async move {
            let (st, e) = (core.state.clone(), core.engine.clone());
            let allow = move |fp: &str| {
                if !pause::input_allowed() {
                    return Err(kvm::Refusal::Paused);
                }
                match (st.lock().unwrap().settings.is_paired(fp), e.can_inject()) {
                    (false, _) => Err(kvm::Refusal::NotPaired),
                    (_, false) => Err(kvm::Refusal::NoInput),
                    // a lock screen or UAC prompt has the input: the driver stays home and is told why
                    _ if platform::secure_desktop() && !platform::secure_input() => {
                        Err(kvm::Refusal::Secure)
                    }
                    _ => Ok(()),
                }
            };
            let c = core.clone();
            core.spawn(watch_controllable(
                core.engine.clone(),
                core.me.clone(),
                move || c.emit(Event::Device),
            ));
            // the other device moved this one to its `edge` of its screens: it goes on the opposite edge here;
            // or it unpaired: forget it here too
            let c = core.clone();
            let on_place = move |fp: &str, l: kvm::Layout| match l {
                kvm::Layout::Place(edge) => c.mirror_portal(fp, edge.map(Edge::opposite)),
                kvm::Layout::Unpair => {
                    c.forget(fp);
                    true
                }
            };
            let c = core.clone();
            let ask = move |_: IpAddr, fp: String, code: String| {
                let core = c.clone();
                async move { core.ask_pair(&fp, code).await }
            };
            let c = core.clone();
            let allow_service =
                move |service: kvm::Service, fp: &str| remote::allow_service(&c.state, service, fp);
            let c = core.clone();
            let on_service = move |service: kvm::Service, fp: String, stream: secure::Stream| {
                remote::on_service(&c, service, fp, stream)
            };
            let c = core.clone();
            let make = move |fp: &str, edge: Edge| {
                let screens = c.host.screens();
                if screens.is_empty() {
                    return None;
                }
                // the whole entry edge leads back to the driver: files dragged there and dropped go to it (reach = Calibrate's REACH)
                let band = Portal {
                    edge,
                    monitor: kvm::bounds(&screens),
                    start: 0.0,
                    end: 1.0,
                    reach: 120.0,
                };
                let placed = {
                    let mut s = c.state.lock().unwrap();
                    s.session = Some((fp.to_string(), band));
                    journal!(
                        "driven by {}, entering at the {edge:?} edge of {screens:?}",
                        s.who(fp).0
                    );
                    s.settings.portals.contains_key(fp)
                };
                // no way to the driver yet: it goes on the entry edge, editable in the layout
                if !placed {
                    c.mirror_portal(fp, Some(edge));
                }
                c.host.refresh_tray();
                c.emit(Event::PortalEdge {
                    window: BAND.into(),
                    edge,
                });
                if let Err(e) = c.host.place_overlay(BAND, &band) {
                    journal!("overlay: {e}");
                }
                c.engine.show_cursor(true);
                Some(EngineSink {
                    core: c.clone(),
                    engine: c.engine.clone(),
                    screens,
                    state: c.state.clone(),
                    host: c.host.clone(),
                })
            };
            if let Err(e) = kvm::serve(
                core.tls.clone(),
                PORTS.2,
                allow,
                ask,
                allow_service,
                on_service,
                on_place,
                make,
            )
            .await
            {
                journal!("kvm receiver stopped: {e}");
            }
        });
    }

    fn start_session(
        self: &Arc<Self>,
        label: String,
        fp: String,
        portal: Portal,
        y: f32,
        drag: Option<u64>,
    ) -> Result<(), String> {
        // the one way out of this computer: no crossing, tray Control or drag hand-off when paused
        if !pause::input_allowed() {
            return Err("Tenkai is paused: resume it to use another computer".into());
        }
        let (to, transfer_to, prefs, peer) = {
            let s = self.state.lock().unwrap();
            let to = s
                .addr(&fp, |i| i.kvm_port)
                .ok_or("that device isn't on the network")?;
            let peer = s.peers.get(&fp);
            // it says it can't be driven (phone not set up, Linux without input access): don't even try
            if let Some(p) = peer.filter(|p| !p.info.controllable) {
                return Err(kvm::not_controllable(&p.info.alias, &p.info.os));
            }
            (
                to,
                s.addr(&fp, |i| i.transfer_port),
                s.settings.cursor,
                peer.map(|p| (p.info.os.clone(), p.info.text)),
            )
        };
        if DRIVING.swap(true, Ordering::SeqCst) {
            return Err("already controlling another device".into());
        }
        if let Some(t) = transfer_to {
            self.sync_clipboard(t, fp.clone());
        }
        let (os, text) = peer.unwrap_or_default();
        // an Android keymap is US only: characters go as text in this keyboard's layout; computers map keys themselves
        let layout = platform::key_text().filter(|_| os == "android");
        let mut tune = kvm::Tune::new(
            prefs.speed,
            prefs.scroll_speed,
            prefs.swap_ctrl_cmd && (os == "macos") != cfg!(target_os = "macos"),
        )
        .text(text, layout);
        tune.dwell = prefs.edge_delay_ms.min(u16::MAX.into()) as u16;
        tune.smooth = prefs.smooth_scroll;
        let core = self.clone();
        self.spawn(async move {
            core.emit(Event::KvmStarted { y, device: fp.clone() });
            let alias = core.state.lock().unwrap().who(&fp).0;
            journal!("crossing to {alias} ({to}) at {y:.2} along its {:?} portal{}", portal.edge, if drag.is_some() { ", carrying a file drag" } else { "" });
            let r = kvm::send_session(&core.tls, core.engine.clone(), to, &fp, portal, y, tune, drag).await;
            match &r {
                Ok(_) => journal!("back from {alias}"),
                Err(e) => journal!("session with {alias} ended: {e} ({:?})", e.kind()),
            }
            if let Ok(Some(batch)) = r {
                core.hold_drag(&label, batch); // a drag came back with the cursor
            }
            // another app's input hook got in front of ours this session: say which, once per launch
            if let Some(apps) = platform::LEAKED.lock().unwrap().take() {
                static TOLD: AtomicBool = AtomicBool::new(false);
                if !TOLD.swap(true, Ordering::SeqCst) {
                    let body = if apps.is_empty() {
                        "Another app on this computer also grabs the mouse and keyboard, so some input slipped through. Close input, macro or remote tools if crossings misbehave.".to_string()
                    } else {
                        format!("{apps} also grabs the mouse and keyboard, so some input slipped through. Close it if crossings misbehave.")
                    };
                    core.emit(Event::Notify { title: "Tenkai".into(), body });
                }
            }
            let error = r.as_ref().err().map(|e| core.explain(&fp, e));
            core.emit(Event::KvmEnded { error: error.clone() });
            // it unpaired while this one was away (its certificate is pinned, so it really is that device)
            if r.as_ref().err().and_then(|e| e.get_ref()?.downcast_ref::<kvm::Refusal>()) == Some(&kvm::Refusal::NotPaired) {
                core.forget(&fp);
            }
            if let Some(e) = &error {
                crossing_failed(&core, e.clone());
            }
            if error.is_some() {
                tokio::time::sleep(Duration::from_secs(1)).await; // no reconnect storm at the edge
            }
            DRIVING.store(false, Ordering::SeqCst);
        });
        Ok(())
    }
}

/// Keeps `controllable` and `available` in what discovery announces current: input permission,
/// sleep/display power, local pause, or secure desktop can flip while Tenkai runs. `on_change`
/// runs when either changes.
async fn watch_controllable(
    engine: Arc<dyn SpatialPlatformEngine>,
    me: watch::Sender<DeviceInfo>,
    on_change: impl Fn() + Send,
) {
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = AVAILABILITY.notified() => {}
        }
        let e = engine.clone();
        let (controllable, available) = tokio::task::spawn_blocking(move || {
            let controllable = e.can_inject();
            let asleep = platform::asleep();
            let blocked_secure = platform::secure_desktop() && !platform::secure_input();
            let available = local_available(asleep, pause::locally_paused(), blocked_secure);
            (controllable, available)
        })
        .await
        .unwrap_or((false, false));
        if me.send_if_modified(|i| {
            let c = std::mem::replace(&mut i.controllable, controllable) != controllable;
            let a = std::mem::replace(&mut i.available, available) != available;
            c || a
        }) {
            journal!("controllable: {controllable}, available: {available}");
            on_change();
        }
    }
}

/// The receiving band has no own pointer while driven, so the incoming session lights it right
/// away at its entry spot; the tracker then follows the driver's cursor until the session ends.
fn band_hover(y: Option<f32>) -> Event {
    Event::Hover {
        window: BAND.into(),
        y: y.unwrap_or(0.5),
        proximity: y.map_or(0.0, |_| 1.0),
    }
}

/// Whether the edge light follows the cursor sample for the surface in use: this computer's own
/// pointer at home, or the driver's injected pointer on the band while driven.
fn glow_follows(driven: bool, ours: bool) -> bool {
    driven || ours
}

/// Received mouse/keyboard goes to this OS, across all of its monitors.
struct EngineSink {
    core: Arc<Core>,
    engine: Arc<dyn SpatialPlatformEngine>,
    screens: Vec<Rect>,
    state: crate::state::SharedState,
    host: Arc<dyn crate::host::Host>,
}

/// Session over: no band back to the driver any more; a picture or files copied here go to it.
impl Drop for EngineSink {
    fn drop(&mut self) {
        self.engine.show_cursor(false);
        // Every way a driven session ends comes through here: the edge Return, Ctrl+Alt+Esc / Leave, a
        // dropped link, another driver taking over. The cursor is still where the driver left it (its entry
        // edge), not where this user's hand is: remember that spot so the tracker below never reads it as
        // this computer pushing its own portal, then blank the arrow on Windows. A real local mouse move
        // takes the cursor (and the draw) back.
        let at = self.engine.cursor().map(|c| (c.x, c.y)).or_else(|| {
            let p = *PLACED.lock().unwrap();
            (p.0.is_finite() && p.1.is_finite()).then_some(p)
        });
        if let Some((x, y)) = at {
            crate::kvm::mark_left(x, y);
        }
        #[cfg(target_os = "windows")]
        {
            crate::platform::hide_idle_cursor();
            // A carried OLE drag runs on its own thread now. End it with the session (a short grace lets a
            // drop already in flight finish) and prove the cursor is drawn again; otherwise an old drag can
            // keep both machines' cursors hidden after the session is over.
            crate::platform::end_session_drag_cleanup();
        }
        #[cfg(target_os = "macos")]
        if !crate::platform::cursor_visible() {
            journal!(
                "session over: cursor still hidden, re-showing it: {}",
                crate::platform::ensure_cursor_visible()
            );
        }
        let to = {
            let mut s = self.state.lock().unwrap();
            let gone = s.session.take();
            if let Some((fp, _)) = &gone {
                journal!("no longer driven by {}", s.who(fp).0);
            }
            gone.and_then(|(fp, _)| s.addr(&fp, |i| i.transfer_port).map(|a| (a, fp)))
        };
        self.host.refresh_tray();
        if let Some((addr, fp)) = to {
            self.core.sync_clipboard(addr, fp);
        }
        // a band made interactive by a returning file drag must not catch clicks once the session is gone
        self.host.set_click_through(BAND, true);
        self.core.emit(band_hover(None));
        self.host.hide_window(BAND);
    }
}

/// Where the driver last put this computer's cursor: the tracker tells this computer's own mouse from it.
static PLACED: Mutex<(f64, f64)> = Mutex::new((f64::NAN, f64::NAN));

impl kvm::Sink for EngineSink {
    fn screens(&self) -> Vec<Rect> {
        // live: a monitor plugged in during a driven session must be reachable without waiting for the next one
        let live = self.host.screens();
        if live.is_empty() {
            self.screens.clone()
        } else {
            live
        }
    }
    fn inject(&mut self, e: Injected) {
        if let Injected::MoveTo { x, y } = e {
            *PLACED.lock().unwrap() = (x, y);
        }
        if matches!(
            e,
            Injected::Button {
                button: 1,
                down: false
            }
        ) {
            DRIVER_UPS.fetch_add(1, Ordering::SeqCst);
            // the band only caught input for a carried drag: the driver letting go gives it back
            self.host.set_click_through(BAND, true);
        }
        self.engine.inject(e);
    }
    fn entered(&mut self, y: f32) {
        self.core.emit(band_hover(Some(y)));
    }
    fn clipboard(&self) -> Option<String> {
        platform::clipboard_text()
    }
    fn set_clipboard(&mut self, text: String) {
        platform::set_clipboard_text(&text);
    }
    fn drag(&mut self, batch: u64) {
        self.core.hold_drag(BAND, batch);
    }
    fn hop(&self, x: f64, y: f64) -> Option<kvm::Hop> {
        let s = self.state.lock().unwrap();
        let driver = s.session.as_ref().map(|(fp, _)| fp.as_str());
        s.settings
            .portals
            .iter()
            .filter(|(fp, _)| Some(fp.as_str()) != driver)
            .find_map(|(fp, portal)| {
                let (along, p) = portal.sample(x, y)?;
                let to = s.addr(fp, |i| i.kvm_port).filter(|_| p >= 1.0)?;
                Some(kvm::Hop {
                    to,
                    fp: fp.clone(),
                    portal: *portal,
                    y: along,
                    text: s.peers.get(fp).is_some_and(|p| p.info.text),
                })
            })
    }
}

/// A portal (or the band) the cursor can reach this tick.
struct Door {
    label: String,
    /// device behind it
    fp: String,
    portal: Portal,
    /// the band only takes drops and dragged files back; crossing out of it is the receiver's job
    band: bool,
}

/// A carried drag caught its synthetic press on `press`'s overlay. Once that button is up, the
/// overlay must go back to click-through, or it keeps swallowing clicks at the edge for good. A
/// press the OS has not reported down yet gets a grace (`expired`) so handing the overlay back
/// cannot make the synthetic press fall through to the app beneath it. Returns the overlay to give
/// back, unless the tracker still owns it for a drag of its own.
fn carried_press_done(
    press: &mut Option<String>,
    button_down: bool,
    seen_down: &mut bool,
    expired: bool,
    interactive: Option<&str>,
) -> Option<String> {
    press.as_ref()?;
    if button_down {
        *seen_down = true;
        return None;
    }
    if !*seen_down && !expired {
        return None;
    }
    let label = press.take().expect("checked above");
    (interactive != Some(label.as_str())).then_some(label)
}

/// 60 Hz loop: cursor → portal samples → click-through toggle, local glow event, UDP telemetry, crossings.
async fn track(core: Arc<Core>) {
    let Ok(sock) = telemetry::sender().await else {
        return;
    };
    let mut tick = tokio::time::interval(Duration::from_micros(16_667));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // overlay currently catching input; overlay + device whose glow is lit
    let (mut interactive, mut streaming) = (None::<String>, None::<(String, String)>);
    // overlay held open by a drag that came back with the cursor, whether its button was seen
    // down, and when that press was made
    let (mut carrying, mut carry_down, mut carry_since) =
        (None::<String>, false, std::time::Instant::now());
    let remote = &DRIVING;
    // cursor lock key edge, last lock state shown, since when the cursor rests on a portal edge
    let (mut lock_key, mut shown_lock, mut resting) = (false, false, None::<std::time::Instant>);
    // overlay the cursor is near (its `hover` events)
    let mut hovering = None::<String>;
    // why the cursor at an edge doesn't cross (device, reason), logged once each time it changes
    let mut stuck = None::<(String, &str)>;
    // when a session last started or ended either way (cooldown), the button last tick, whether it went down
    // inside a portal (a click there, not a drag coming in), the lock screen seen while in a session
    let (mut changed, mut was_busy, mut was_down, mut pressed_inside, mut secure) =
        (std::time::Instant::now(), false, false, false, false);
    let mut ticks = 0u32;
    loop {
        tick.tick().await;
        // a cursor hidden when the driver left comes back the moment this machine's own mouse moves
        #[cfg(target_os = "windows")]
        crate::platform::show_idle_cursor_if_moved();
        // Paused: no portal crosses and no glow is lit, and any overlay that was catching a drag
        // lets input through again. `Core::set_paused` ends the sessions; this keeps them from
        // starting while the pause lasts, including one that raced in with the switch.
        if !pause::input_allowed() {
            kvm::end_sessions();
            if core.state.lock().unwrap().session.is_some() {
                core.free_driven();
            }
            if let Some(label) = interactive.take() {
                core.host.set_click_through(&label, true);
            }
            let carried = core.state.lock().unwrap().carry_press.take();
            if let Some(label) = carried {
                core.host.set_click_through(&label, true);
            }
            if let Some((label, _)) = streaming.take() {
                let normalized_y = core.state.lock().unwrap().last_y;
                core.emit(Event::Spatial {
                    window: label,
                    packet: SpatialPacket {
                        kind: PacketType::Leave,
                        normalized_y,
                        proximity: 0.0,
                        payload: PayloadKind::None,
                    },
                });
            }
            if let Some(label) = hovering.take() {
                core.emit(Event::Hover {
                    window: label,
                    y: 0.5,
                    proximity: 0.0,
                });
            }
            resting = None;
            stuck = None;
            continue;
        }
        let (doors, prefs) = {
            let s = core.state.lock().unwrap();
            let doors: Vec<Door> = match &s.session {
                // being driven: only the way back, never on to a third device
                Some((fp, band)) => vec![Door {
                    label: BAND.into(),
                    fp: fp.clone(),
                    portal: *band,
                    band: true,
                }],
                None => s
                    .settings
                    .portals
                    .iter()
                    .filter(|(fp, _)| s.settings.is_paired(fp))
                    .map(|(fp, p)| Door {
                        label: portal_label(fp),
                        fp: fp.clone(),
                        portal: *p,
                        band: false,
                    })
                    .collect(),
            };
            (doors, s.settings.cursor)
        };
        if doors.is_empty() {
            // no doorway left to own an overlay: nothing may keep catching input
            if let Some(label) = interactive.take() {
                core.host.set_click_through(&label, true);
            }
            let carried = core.state.lock().unwrap().carry_press.take();
            if let Some(label) = carried {
                core.host.set_click_through(&label, true);
            }
            continue;
        }
        let driving = remote.load(Ordering::SeqCst);
        // the band is the only door while another computer drives this one
        let driven = doors[0].band;
        // this computer's own pointer is what lights a doorway at home; a parked/hidden one while
        // driving is not it, and while driven the band follows the driver's injected pointer instead
        let local = kvm::edge_light_local(driving, driven);
        let busy = driving || driven;
        if busy != was_busy {
            was_busy = busy;
            changed = std::time::Instant::now();
            // the tray glyph turns solid while the cursor is on another computer
            core.host.refresh_tray();
        }
        ticks = ticks.wrapping_add(1);
        if busy && ticks.is_multiple_of(6) {
            // every 100 ms: the lock screen or a UAC prompt; input can neither reach it nor be taken from it, so it goes home
            // (a driven session tells its driver why: Refuse Secure), unless the lock screen service types on it for us
            let sec = platform::secure_desktop() && (driving || !platform::secure_input());
            if sec {
                if !secure {
                    journal!("lock screen or administrator prompt up: ending sessions");
                    if driving {
                        core.emit(Event::Notify {
                            title: "Tenkai".into(),
                            body: "Back here for the lock screen or administrator prompt".into(),
                        });
                    }
                }
                kvm::end_sessions();
            }
            secure = sec;
        }
        if !doors[0].band {
            // at home the lock key is read here; while driving, the capture hook swallows it and Tune toggles
            let down = core.engine.lock_key_down();
            if down && !lock_key && !driving {
                kvm::LOCKED.fetch_xor(true, Ordering::SeqCst);
            }
            lock_key = down;
        }
        let locked = kvm::LOCKED.load(Ordering::SeqCst);
        if locked != shown_lock {
            shown_lock = locked;
            core.emit(Event::Lock(locked));
        }
        if driving {
            // Input is on the other computer: no overlay here may keep catching clicks while away,
            // and the drag that carried the cursor over is over the moment the session starts.
            if let Some(label) = interactive.take() {
                core.host.set_click_through(&label, true);
            }
            // The pointer is on the other computer: the last `Hover`/`Proximity` before the
            // crossing must not keep this screen (or the device behind the portal) glowing for
            // the whole session. Settle both; this screen shows its own pointer again on return.
            if let Some(label) = hovering.take() {
                core.emit(Event::Hover {
                    window: label,
                    y: 0.5,
                    proximity: 0.0,
                });
            }
            if let Some((label, fp)) = streaming.take() {
                let packet = SpatialPacket {
                    kind: PacketType::Leave,
                    normalized_y: core.state.lock().unwrap().last_y,
                    proximity: 0.0,
                    payload: PayloadKind::None,
                };
                core.emit(Event::Spatial {
                    window: label,
                    packet,
                });
                let to = core.state.lock().unwrap().addr(&fp, |i| i.telemetry_port);
                if let Some(to) = to {
                    telemetry::send(&sock, to, &packet).await;
                }
            }
            continue;
        }
        let probe = PROBE.lock().unwrap().map(|(x, y)| CursorSample {
            x,
            y,
            button_down: false,
        });
        let Some(c) = probe.or_else(|| core.engine.cursor()) else {
            continue;
        };
        // A drag that came back with the cursor caught its synthetic press on an overlay. The tracker
        // never saw that press begin, so it gives the overlay back itself once the button is up.
        let announced = core.state.lock().unwrap().carry_press.clone();
        if announced != carrying {
            carrying = announced;
            carry_down = false;
            carry_since = std::time::Instant::now();
        }
        if let Some(label) = carried_press_done(
            &mut carrying,
            c.button_down,
            &mut carry_down,
            // ponytail: a fixed grace instead of hearing the OS deliver the press; a host slower than
            // this could still leak the click, but the overlay can never stay hot forever.
            carry_since.elapsed() >= Duration::from_millis(250),
            interactive.as_deref(),
        ) {
            core.state.lock().unwrap().carry_press = None;
            core.host.set_click_through(&label, true);
        }
        // A driven session parks the cursor at its entry edge when it ends, and a game can hold or warp the
        // pointer where it likes: neither is this user pushing a portal. `left_behind` clears on the first
        // real move of the local mouse; `cursor_is_free` is false while an app hides or confines the pointer.
        // Troubleshoot's probe supplies its own point, so it is unaffected by either.
        let probing = probe.is_some();
        let left = !probing && kvm::left_behind(c.x, c.y);
        let free = probing || core.engine.cursor_is_free();
        // the cursor is a real pointer of this user's only now
        let ours = local && !left && free;
        {
            // the button of a carried drag went up before its files came: they get saved instead
            let mut s = core.state.lock().unwrap();
            if !c.button_down && s.carry.waiting() {
                s.carry.released();
            }
        }
        let hit = doors
            .iter()
            .find_map(|d| d.portal.sample(c.x, c.y).map(|(y, p)| (d, y, p)));
        if c.button_down && !was_down {
            pressed_inside = hit.is_some();
        }
        was_down = c.button_down;
        // within a pixel: a Mac reports points, so ×2 on Retina its cursor can stop a pixel short of the right/bottom edge
        let at_edge = hit.is_some_and(|(d, _, p)| (1.0 - p as f64) * d.portal.reach < 1.5);
        let on_edge = kvm::local_push(at_edge, locked, left, free);
        let why = hit.filter(|_| at_edge).and_then(|(d, ..)| {
            let reason = if d.band {
                "the way back while it drives this computer: not crossing from here"
            } else if locked {
                "not crossing: cursor lock is on (Scroll Lock / F14)"
            } else if !free {
                "not crossing: an app hides or holds the pointer (raw mouse input, a game)"
            } else if left {
                "not crossing: the cursor a returning driver left at this edge"
            } else if c.button_down && core.state.lock().unwrap().hover.is_none() {
                "not crossing: a button is held (crosses with the button up, or with a file drag)"
            } else {
                return None;
            };
            Some((d.fp.clone(), reason))
        });
        if why != stuck {
            if let Some((fp, reason)) = &why {
                let (alias, driven) = {
                    let s = core.state.lock().unwrap();
                    (s.who(fp).0, s.session.is_some())
                };
                let beat = if driven {
                    format!(" (session loop ran {} ms ago)", kvm::beat_age().as_millis())
                } else {
                    String::new()
                };
                journal!("cursor at {alias}'s edge, {reason}{beat}");
            }
            stuck = why;
        }
        if let (true, Some((door, y, _))) = (on_edge, hit) {
            // a file drag pushed against the edge goes over with the cursor, or back with it (band)
            let mut drag = None;
            if c.button_down && core.state.lock().unwrap().hover.is_some() {
                let to = core
                    .state
                    .lock()
                    .unwrap()
                    .addr(&door.fp, |i| i.transfer_port);
                if let Some(to) = to {
                    drag = core.hand_off_drag(to, door.fp.clone());
                    if let (Some(batch), true) = (drag, door.band) {
                        kvm::DRAG_OUT.store(batch, Ordering::SeqCst); // rides back with the next push through the edge
                        continue;
                    }
                }
            }
            // this computer's own mouse (not where the driver put the cursor) pushing the way back takes the cursor home
            if door.band && !c.button_down && !kvm::DRIVEN_LOCKED.load(Ordering::SeqCst) {
                let (px, py) = *PLACED.lock().unwrap();
                if (c.x - px).abs() > 3.0 || (c.y - py).abs() > 3.0 {
                    let since = *resting.get_or_insert_with(std::time::Instant::now);
                    if since.elapsed() >= Duration::from_millis(prefs.edge_delay_ms.into()) {
                        resting = None;
                        journal!("this computer's own mouse pushed the way back: handing the cursor home");
                        kvm::end_sessions();
                    }
                    continue;
                }
            }
            // resting against the edge (no drag, not locked) hands mouse & keyboard to the device behind it
            if let (false, true) = (door.band, !c.button_down || drag.is_some()) {
                let since = *resting.get_or_insert_with(std::time::Instant::now);
                // no new crossing right after one either way: the end of a push doesn't bounce straight back
                let settled = changed.elapsed() >= kvm::COOLDOWN;
                if drag.is_some()
                    || (settled
                        && since.elapsed() >= Duration::from_millis(prefs.edge_delay_ms.into()))
                {
                    resting = None;
                    if let Err(e) = core.start_session(
                        door.label.clone(),
                        door.fp.clone(),
                        door.portal,
                        y,
                        drag,
                    ) {
                        if !DRIVING.load(Ordering::SeqCst) {
                            crossing_failed(&core, e);
                        }
                    }
                }
                continue;
            }
        } else {
            resting = None;
        }
        // near a portal, button or not: its overlay may be hidden until then (glow auto-hide)
        let follows = glow_follows(driven, ours);
        let near = follows
            .then(|| hit.map(|(d, y, p)| (d.label.clone(), y, p)))
            .flatten();
        if let Some((label, y, p)) = &near {
            core.emit(Event::Hover {
                window: label.clone(),
                y: *y,
                proximity: *p,
            });
        }
        if let Some(gone) = hovering
            .take()
            .filter(|l| near.as_ref().is_none_or(|(n, ..)| n != l))
        {
            core.emit(Event::Hover {
                window: gone,
                y: 0.5,
                proximity: 0.0,
            });
        }
        hovering = near.map(|(l, ..)| l);
        // only a drag (button held, pressed outside) inside a portal may make its overlay catch input: a click
        // there (a window's close button under the portal) goes to the window
        let catching = hit.filter(|_| ours && c.button_down && !pressed_inside);
        let want = catching.map(|(d, _, _)| d.label.clone());
        if want != interactive {
            for (label, ignore) in [(interactive.as_ref(), true), (want.as_ref(), false)] {
                if let Some(label) = label {
                    core.host.set_click_through(label, ignore);
                }
            }
            interactive = want;
        }
        let (packet, lit) = match catching {
            Some((d, y, p)) => {
                core.state.lock().unwrap().last_y = y;
                (
                    SpatialPacket {
                        kind: PacketType::Proximity,
                        normalized_y: y,
                        proximity: p,
                        payload: PayloadKind::None,
                    },
                    Some((d.label.clone(), d.fp.clone(), d.band)),
                )
            }
            None => match streaming.take() {
                Some((label, fp)) => (
                    SpatialPacket {
                        kind: PacketType::Leave,
                        normalized_y: core.state.lock().unwrap().last_y,
                        proximity: 0.0,
                        payload: PayloadKind::None,
                    },
                    Some((label, fp, true)), // `true`: no telemetry needed past this Leave's own send below
                ),
                None => continue,
            },
        };
        let Some((label, fp, band)) = lit else {
            continue;
        };
        if packet.kind == PacketType::Proximity {
            streaming = Some((label.clone(), fp.clone()));
        }
        core.emit(Event::Spatial {
            window: label,
            packet,
        });
        // the device behind a portal glows too; a band's driver has no glow for it
        let to = if band && packet.kind == PacketType::Proximity {
            None
        } else {
            core.state.lock().unwrap().addr(&fp, |i| i.telemetry_port)
        };
        if let Some(to) = to {
            telemetry::send(&sock, to, &packet).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{band_hover, carried_press_done, glow_follows};
    use crate::{event::Event, state::BAND};

    #[test]
    fn an_incoming_session_lights_the_band_then_releases_it() {
        match band_hover(Some(0.35)) {
            Event::Hover {
                window,
                y,
                proximity,
            } => {
                assert_eq!(window, BAND);
                assert!((y - 0.35).abs() < 1e-6);
                assert_eq!(proximity, 1.0);
            }
            other => panic!("not a hover: {other:?}"),
        }
        match band_hover(None) {
            Event::Hover {
                window,
                y,
                proximity,
            } => {
                assert_eq!(window, BAND);
                assert_eq!(y, 0.5);
                assert_eq!(proximity, 0.0);
            }
            other => panic!("not a hover: {other:?}"),
        }
    }

    #[test]
    fn the_band_follows_the_drivers_pointer_while_driven() {
        assert!(
            glow_follows(true, false),
            "the driver's cursor lights the band while driven"
        );
        assert!(
            !glow_follows(false, false),
            "the source portal stays dark while this computer drives"
        );
        assert!(
            glow_follows(false, true),
            "the local pointer lights a doorway at home"
        );
    }

    #[test]
    fn a_carried_drag_gives_its_overlay_back_once_the_button_is_up() {
        let mut press = Some("portal-a".to_string());
        let mut seen = false;
        // not delivered yet: the overlay must keep the synthetic press
        assert_eq!(
            carried_press_done(&mut press, false, &mut seen, false, None),
            None
        );
        // held: the carried drag still owns the overlay
        assert_eq!(
            carried_press_done(&mut press, true, &mut seen, false, None),
            None
        );
        assert!(seen);
        // released: back to click-through, so clicks near the edge work again
        assert_eq!(
            carried_press_done(&mut press, false, &mut seen, false, None),
            Some("portal-a".into())
        );
        assert!(press.is_none());

        // a release that beat the press is still handed back once the grace expired
        let mut press = Some("portal-b".to_string());
        let mut seen = false;
        assert_eq!(
            carried_press_done(&mut press, false, &mut seen, true, None),
            Some("portal-b".into())
        );

        // the tracker's own drag owns the same overlay: it restores it, not this path
        let mut press = Some("portal-a".to_string());
        let mut seen = true;
        assert_eq!(
            carried_press_done(&mut press, false, &mut seen, false, Some("portal-a")),
            None
        );
        assert!(press.is_none());
    }
    struct GlowHost {
        hidden: std::sync::Mutex<Vec<String>>,
    }

    impl crate::Host for GlowHost {
        fn screens(&self) -> Vec<crate::platform::Rect> {
            vec![crate::platform::Rect {
                x: 0.0,
                y: 0.0,
                w: 1920.0,
                h: 1080.0,
            }]
        }
        fn open_overlay(
            &self,
            _: &str,
            _: Option<String>,
            _: crate::platform::Edge,
        ) -> Result<(), String> {
            Ok(())
        }
        fn place_overlay(&self, _: &str, _: &crate::platform::Portal) -> Result<(), String> {
            Ok(())
        }
        fn set_click_through(&self, _: &str, _: bool) {}
        fn hide_window(&self, label: &str) {
            self.hidden.lock().unwrap().push(label.into());
        }
        fn show_main(&self) {}
        fn refresh_tray(&self) {}
        fn close_window(&self, _: &str) {}
    }

    struct NoCursorEngine;

    impl crate::platform::SpatialPlatformEngine for NoCursorEngine {
        fn prepare_overlay(&self, _: &dyn crate::platform::OverlayWindow) -> Result<(), String> {
            Ok(())
        }
        fn cursor(&self) -> Option<crate::platform::CursorSample> {
            None
        }
    }

    fn glow_core() -> (
        std::sync::Arc<crate::Core>,
        std::sync::Arc<GlowHost>,
        tokio::sync::mpsc::UnboundedReceiver<Event>,
    ) {
        let state: crate::state::SharedState =
            std::sync::Arc::new(std::sync::Mutex::new(crate::state::State {
                settings: crate::settings::Settings::default(),
                peers: std::collections::HashMap::new(),
                last_y: 0.0,
                session: None,
                hover: None,
                handoff: false,
                carry: Default::default(),
                carry_window: BAND.into(),
                carry_press: None,
                pending: std::collections::HashMap::new(),
                next_request: 0,
                recent: Vec::new(),
                outbox: Vec::<std::path::PathBuf>::new(),
            }));
        let tls = std::sync::Arc::new(crate::network::secure::Tls::new(
            &crate::network::secure::Identity::generate(),
        ));
        let me = crate::network::discovery::DeviceInfo {
            alias: "test".into(),
            device_type: crate::network::discovery::DeviceType::Desktop,
            os: "test".into(),
            fingerprint: tls.me.clone(),
            aspect_ratio: 1.0,
            telemetry_port: 1,
            transfer_port: 2,
            kvm_port: 3,
            proto: crate::kvm::PROTOCOL,
            mac: None,
            controllable: true,
            available: true,
            text: true,
        };
        let (me, _) = tokio::sync::watch::channel(me);
        let host = std::sync::Arc::new(GlowHost {
            hidden: std::sync::Mutex::new(Vec::new()),
        });
        let core = std::sync::Arc::new(crate::Core::new(host.clone(), state, me, tls));
        let events = core.take_events().expect("the channel is taken once");
        (core, host, events)
    }

    fn band_portal() -> crate::platform::Portal {
        crate::platform::Portal {
            edge: crate::platform::Edge::Top,
            monitor: crate::platform::Rect {
                x: 0.0,
                y: 0.0,
                w: 1920.0,
                h: 1080.0,
            },
            start: 0.0,
            end: 1.0,
            reach: 120.0,
        }
    }

    #[test]
    fn entering_lights_the_band_and_releasing_the_session_clears_and_hides_it() {
        let (core, host, mut events) = glow_core();
        // keep drop's cursor snapshot deterministic and off the shared LEFT_AT
        *super::PLACED.lock().unwrap() = (f64::NAN, f64::NAN);
        let state = core.state.clone();
        state.lock().unwrap().session = Some(("fp-driver".into(), band_portal()));
        let engine: std::sync::Arc<dyn crate::platform::SpatialPlatformEngine> =
            std::sync::Arc::new(NoCursorEngine);
        let mut sink = super::EngineSink {
            core: core.clone(),
            engine,
            screens: vec![band_portal().monitor],
            state,
            host: host.clone(),
        };
        crate::kvm::Sink::entered(&mut sink, 0.35);
        match events.try_recv().expect("entered emits hover") {
            Event::Hover {
                window,
                y,
                proximity,
            } => {
                assert_eq!(window, BAND);
                assert!((y - 0.35).abs() < 1e-6);
                assert_eq!(proximity, 1.0);
            }
            other => panic!("not a hover: {other:?}"),
        }
        drop(sink);
        let mut cleared = false;
        while let Ok(event) = events.try_recv() {
            if let Event::Hover {
                window,
                y,
                proximity,
            } = event
            {
                cleared |= window == BAND && y == 0.5 && proximity == 0.0;
            }
        }
        assert!(cleared, "any engine drop clears the band hover");
        assert!(
            host.hidden.lock().unwrap().iter().any(|l| l == BAND),
            "the band window hides when the session ends"
        );
        assert!(core.state.lock().unwrap().session.is_none());
    }

    #[test]
    fn pausing_or_the_watchdog_clears_the_band_hover() {
        let (core, host, mut events) = glow_core();
        core.state.lock().unwrap().session = Some(("fp-driver".into(), band_portal()));
        assert!(core.free_driven().is_some());
        let mut cleared = false;
        while let Ok(event) = events.try_recv() {
            if let Event::Hover {
                window, proximity, ..
            } = event
            {
                cleared |= window == BAND && proximity == 0.0;
            }
        }
        assert!(cleared, "free_driven clears hover, not only its window");
        assert!(host.hidden.lock().unwrap().iter().any(|l| l == BAND));
    }
}
