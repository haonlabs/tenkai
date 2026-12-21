//! Devices: every Tenkai this computer can hear, its state, and the actions on it.
//!
//! The Devices tab is one column: the hint line, the tiles (or the empty card), the add-by-IP
//! disclosure, then the selected device's panel. A right-click opens an in-window menu at the
//! pointer; the panel holds the long actions, so the same things are reachable without a mouse
//! button two. Every action goes through `Core`; the list itself only reads [`Snapshot`], a copy of
//! the state taken once per render.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FontWeight, MouseButton,
    MouseDownEvent, PathPromptOptions, Pixels, Point, Window, WindowAppearance, anchored, deferred,
    div, px,
};
use tenkai_core::{
    Core,
    kvm::PairAnswer,
    network::discovery::{DeviceInfo, Peer},
    platform::{Edge, Portal},
    settings::PairedDevice,
};

use super::{Shell, add_host, calibrate, checks, remote};
use tenkai_app::fonts;
use tenkai_app::theme::{self, Mode, Theme};
use tenkai_app::ui::{Button, ButtonVariant};

use crate::state::{AppState, Kvm, Sheet};

/// What a device can do right now. `Setup` only matters once paired; `Update` wins over everything,
/// because a device on another wire version cannot pair or cross.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Ready,
    Setup,
    Offline,
    Update,
}

pub fn device_state(peer: Option<&Peer>, paired: bool, me: &DeviceInfo) -> DeviceState {
    let Some(peer) = peer else {
        return DeviceState::Offline;
    };
    if peer.info.proto != me.proto {
        return DeviceState::Update;
    }
    if !peer.info.available {
        return DeviceState::Offline;
    }
    if paired && !peer.info.controllable {
        return DeviceState::Setup;
    }
    DeviceState::Ready
}

/// This user's half of a pairing, kept until it resolves. The other half arrives as `pair_codes`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PairPhase {
    Waiting,
    Declined,
    NoAnswer,
    Unknown,
    Failed(String),
}

struct MenuState {
    fingerprint: String,
    at: Point<Pixels>,
}

#[derive(Default)]
struct Ui {
    selected: Option<String>,
    pairing: HashMap<String, PairPhase>,
    menu: Option<MenuState>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Idle,
    Waiting,
    Happy,
    Sad,
    Searching,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Accent,
    Danger,
    Muted,
}

struct Status {
    label: String,
    tone: Tone,
}

/// One render's worth of the app state. Reading the entity once and dropping the borrow keeps the
/// view free to create entities (the add-by-IP field) later in the same render.
pub struct Snapshot {
    pub me: DeviceInfo,
    pub peers: Vec<Peer>,
    pub paired: Vec<PairedDevice>,
    pub portals: HashMap<String, Portal>,
    pub wakeable: Vec<String>,
    pub offline: Vec<PairedDevice>,
    pub hosts: Vec<IpAddr>,
    pub ips: Vec<Ipv4Addr>,
    pub pair_codes: HashMap<String, String>,
    pub kvm: Option<Kvm>,
    pub locked: bool,
    pub paused: bool,
    pub pause_reason: Option<tenkai_core::PauseReason>,
    pub notices: Vec<String>,
}

impl Snapshot {
    pub fn read(state: &Entity<AppState>, cx: &App) -> Self {
        let s = state.read(cx);
        let peers: Vec<Peer> = s.live_peers().into_iter().cloned().collect();
        let live: HashSet<&str> = peers.iter().map(|p| p.info.fingerprint.as_str()).collect();
        let offline = s
            .device
            .paired
            .iter()
            .filter(|d| !live.contains(d.fingerprint.as_str()))
            .cloned()
            .collect();
        Self {
            me: s.device.info.clone(),
            peers,
            paired: s.device.paired.clone(),
            portals: s.device.portals.clone(),
            wakeable: s.device.wakeable.clone(),
            offline,
            hosts: s.device.hosts.clone(),
            ips: s.device.ips.clone(),
            pair_codes: s.pair_codes.clone(),
            kvm: s.kvm.clone(),
            locked: s.locked,
            paused: s.paused,
            pause_reason: s.pause_reason,
            notices: s.notices.clone(),
        }
    }

    pub fn is_paired(&self, fingerprint: &str) -> bool {
        self.paired.iter().any(|p| p.fingerprint == fingerprint)
    }

    pub fn placed(&self, fingerprint: &str) -> bool {
        self.portals.contains_key(fingerprint)
    }

    pub fn wakeable(&self, fingerprint: &str) -> bool {
        self.wakeable.iter().any(|f| f == fingerprint)
    }

    pub fn peer(&self, fingerprint: &str) -> Option<&Peer> {
        self.peers
            .iter()
            .find(|p| p.info.fingerprint == fingerprint)
    }

    pub fn paired_device(&self, fingerprint: &str) -> Option<&PairedDevice> {
        self.paired.iter().find(|p| p.fingerprint == fingerprint)
    }

    fn has_waiting(&self) -> Option<String> {
        UI.with(|ui| {
            ui.borrow()
                .pairing
                .iter()
                .find(|(_, phase)| matches!(phase, PairPhase::Waiting))
                .map(|(fp, _)| fp.clone())
        })
    }

    fn has_unreachable(&self) -> Option<&Peer> {
        self.peers
            .iter()
            .find(|p| matches!(pair_phase(&p.info.fingerprint), Some(PairPhase::Unknown)))
    }
}

/// The appearance-aware palette. `theme::current` needs a window; the view functions only have the
/// app context, and `App::window_appearance` carries the same answer.
pub fn palette(cx: &App) -> Theme {
    let dark = match theme::mode(cx) {
        Mode::Light => false,
        Mode::Dark => true,
        Mode::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    Theme::new(dark, theme::accent(cx))
}

fn pair_phase(fingerprint: &str) -> Option<PairPhase> {
    UI.with(|ui| ui.borrow().pairing.get(fingerprint).cloned())
}

/// The sentence shown under the device after a pairing that didn't go through, in plain words.
fn pair_reason(fingerprint: &str) -> Option<String> {
    match pair_phase(fingerprint)? {
        PairPhase::Waiting => None,
        PairPhase::Failed(reason) => Some(reason),
        PairPhase::Declined => Some(
            "The other computer's user declined the pairing request. Pair again when someone there can accept it."
                .into(),
        ),
        PairPhase::NoAnswer => Some(
            "Nobody answered the pairing request on the other computer in time. Pair again, then accept it there."
                .into(),
        ),
        PairPhase::Unknown => Some(
            "The other computer couldn't tell who was asking: it hadn't heard this computer on the network. Check both are on the same network, then pair again."
                .into(),
        ),
    }
}

/// A failed pairing on screen without a second computer: `TENKAI_S4_FAIL=1` (debug builds only).
#[cfg(debug_assertions)]
pub(crate) fn demo_failure(state: &Entity<AppState>, cx: &mut App) {
    use std::time::Instant;
    use tenkai_core::network::discovery::DeviceType;

    let info = DeviceInfo {
        alias: "DESKTOP-PC".into(),
        device_type: DeviceType::Desktop,
        os: "windows".into(),
        fingerprint: "demo".repeat(16),
        aspect_ratio: 1.7777778,
        telemetry_port: 53319,
        transfer_port: 53320,
        kvm_port: 53321,
        proto: tenkai_core::kvm::PROTOCOL,
        mac: Some("aa:bb:cc:dd:ee:ff".into()),
        controllable: true,
        available: true,
        text: true,
    };
    let fingerprint = info.fingerprint.clone();
    let peer = Peer {
        info,
        addr: "192.168.100.19".parse().expect("lan address"),
        seen: Instant::now(),
    };
    // Core's list is what the display tick refreshes from, so the tile stays put
    state
        .read(cx)
        .core
        .state
        .lock()
        .unwrap()
        .peers
        .insert(fingerprint.clone(), peer.clone());
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        ui.selected = Some(fingerprint.clone());
        ui.pairing.insert(
            fingerprint.clone(),
            PairPhase::Failed(
                "Can't reach DESKTOP-PC: On DESKTOP-PC: open Tenkai → About → Allow through Windows Firewall."
                    .into(),
            ),
        );
    });
    state.update(cx, |state, cx| {
        state.peers.insert(fingerprint, peer);
        state.tab = crate::state::Tab::Devices;
        cx.notify();
    });
}

fn selected() -> Option<String> {
    UI.with(|ui| ui.borrow().selected.clone())
}

fn os_label(os: &str) -> String {
    match os {
        "macos" | "osx" => "macOS".into(),
        "windows" => "Windows".into(),
        "linux" => "Linux".into(),
        "android" => "Android".into(),
        "ios" => "iOS".into(),
        "" => "Tenkai".into(),
        other => other.into(),
    }
}

fn setup_how(os: &str) -> &'static str {
    match os {
        "macos" => {
            "On the Mac: Tenkai → About → Allow Accessibility (again after each Tenkai update)"
        }
        "linux" => "On it: About → Allow input access, or run sudo tenkai --allow-input",
        "android" => "On the phone: open Tenkai → Set up",
        _ => "Open Tenkai there and follow its setup",
    }
}

fn state_reason(state: DeviceState, alias: &str, os: &str) -> Option<String> {
    match state {
        DeviceState::Setup => Some(format!("{alias} isn't ready. {}", setup_how(os))),
        DeviceState::Update => Some(format!(
            "{alias} needs a Tenkai update: install the newest Tenkai on both devices"
        )),
        DeviceState::Offline => Some(format!(
            "{alias} isn't on the network: turn it on and open Tenkai there"
        )),
        DeviceState::Ready => None,
    }
}

fn status_of(snap: &Snapshot, peer: Option<&Peer>, fingerprint: &str) -> Status {
    let paired = snap.is_paired(fingerprint);
    if peer.is_some_and(|p| device_state(Some(p), paired, &snap.me) == DeviceState::Update) {
        return status("Needs update", Tone::Danger);
    }
    match pair_phase(fingerprint) {
        Some(PairPhase::Waiting) => return status("Waiting", Tone::Accent),
        Some(PairPhase::Declined) => return status("Declined", Tone::Danger),
        Some(PairPhase::NoAnswer) => return status("No answer", Tone::Danger),
        Some(PairPhase::Unknown) => return status("Unreachable", Tone::Danger),
        Some(PairPhase::Failed(_)) => return status("Failed", Tone::Danger),
        None => {}
    }
    match device_state(peer, paired, &snap.me) {
        DeviceState::Offline => status("Offline", Tone::Muted),
        DeviceState::Update => status("Needs update", Tone::Danger),
        DeviceState::Setup => status("Needs setup", Tone::Danger),
        DeviceState::Ready if paired => status("Paired", Tone::Accent),
        DeviceState::Ready => status("Unpaired", Tone::Muted),
    }
}

fn status(label: &str, tone: Tone) -> Status {
    Status {
        label: label.into(),
        tone,
    }
}

fn mood_of(snap: &Snapshot, peer: Option<&Peer>, fingerprint: &str) -> Mood {
    if peer.is_some_and(|p| {
        device_state(Some(p), snap.is_paired(fingerprint), &snap.me) == DeviceState::Update
    }) {
        return Mood::Sad;
    }
    if matches!(pair_phase(fingerprint), Some(PairPhase::Waiting)) {
        return Mood::Waiting;
    }
    if snap.is_paired(fingerprint) {
        return if selected().as_deref() == Some(fingerprint) {
            Mood::Happy
        } else {
            Mood::Idle
        };
    }
    if matches!(
        pair_phase(fingerprint),
        Some(PairPhase::Declined)
            | Some(PairPhase::NoAnswer)
            | Some(PairPhase::Unknown)
            | Some(PairPhase::Failed(_))
    ) {
        return Mood::Sad;
    }
    Mood::Idle
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Pair,
    Control,
    SendFiles,
    TakeOff,
    Wake,
    Unpair,
}

fn notify(state: &Entity<AppState>, cx: &mut App) {
    state.update(cx, |_, cx| cx.notify());
}

fn push_notice(state: &mut AppState, text: String) {
    state.notices.push(text);
    if state.notices.len() > 40 {
        state.notices.remove(0);
    }
}

fn select(state: &Entity<AppState>, fingerprint: Option<String>, cx: &mut App) {
    UI.with(|ui| ui.borrow_mut().selected = fingerprint);
    notify(state, cx);
}

fn close_menu(state: &Entity<AppState>, cx: &mut App) {
    UI.with(|ui| ui.borrow_mut().menu = None);
    notify(state, cx);
}

fn open_menu(state: &Entity<AppState>, fingerprint: String, at: Point<Pixels>, cx: &mut App) {
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        ui.selected = Some(fingerprint.clone());
        ui.menu = Some(MenuState { fingerprint, at });
    });
    notify(state, cx);
}

/// Run one row action. Errors become notices; successes usually arrive back as Core events.
fn perform(
    action: Action,
    fingerprint: String,
    state: Entity<AppState>,
    core: Arc<Core>,
    cx: &mut App,
) {
    UI.with(|ui| ui.borrow_mut().menu = None);
    match action {
        Action::Pair => {
            if matches!(pair_phase(&fingerprint), Some(PairPhase::Waiting)) {
                return;
            }
            UI.with(|ui| {
                let mut ui = ui.borrow_mut();
                ui.pairing.insert(fingerprint.clone(), PairPhase::Waiting);
                // open its panel: that is where the code and any failure reason appear
                ui.selected = Some(fingerprint.clone());
            });
            notify(&state, cx);
            cx.spawn(async move |cx| {
                let call = core.clone();
                let fp = fingerprint.clone();
                let answer =
                    super::pairing::on_core(&core, async move { call.pair(fp).await }).await;
                state.update(cx, |_, cx| {
                    UI.with(|ui| {
                        let mut ui = ui.borrow_mut();
                        match answer {
                            Ok(Ok(PairAnswer::Accepted)) => {
                                ui.pairing.remove(&fingerprint);
                                ui.selected = Some(fingerprint.clone());
                            }
                            Ok(Ok(PairAnswer::Declined)) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::Declined);
                            }
                            Ok(Ok(PairAnswer::NoAnswer)) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::NoAnswer);
                            }
                            Ok(Ok(PairAnswer::Unknown)) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::Unknown);
                            }
                            Ok(Err(e)) | Err(e) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::Failed(e));
                            }
                        }
                    });
                    cx.notify();
                });
            })
            .detach();
        }
        Action::Control => {
            cx.spawn(async move |cx| {
                let call = core.clone();
                let fp = fingerprint.clone();
                match super::pairing::on_core(&core, async move { call.control(fp).await }).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) | Err(e) => {
                        state.update(cx, |state, cx| {
                            push_notice(state, e);
                            cx.notify();
                        });
                    }
                }
            })
            .detach();
        }
        Action::SendFiles => {
            let prompt = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some("Send to this device".into()),
            });
            cx.spawn(async move |cx| {
                if let Ok(Ok(Some(paths))) = prompt.await {
                    let call = core.clone();
                    let fp = fingerprint.clone();
                    match super::pairing::on_core(
                        &core,
                        async move { call.send_paths(fp, paths).await },
                    )
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) | Err(e) => {
                            state.update(cx, |state, cx| {
                                push_notice(state, e);
                                cx.notify();
                            });
                        }
                    }
                }
            })
            .detach();
        }
        Action::TakeOff => {
            cx.spawn(async move |cx| {
                let call = core.clone();
                let fp = fingerprint.clone();
                let outcome =
                    super::pairing::on_core(
                        &core,
                        async move { call.set_portal(fp, None, true).await },
                    )
                    .await;
                state.update(cx, |state, cx| {
                    state.sync();
                    match outcome {
                        Ok(Err(e)) | Err(e) => push_notice(state, e),
                        Ok(Ok(Some(message))) => push_notice(state, message),
                        Ok(Ok(None)) => {}
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        Action::Wake => {
            cx.spawn(async move |cx| {
                let call = core.clone();
                let fp = fingerprint.clone();
                match super::pairing::on_core(&core, async move { call.wake(fp).await }).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) | Err(e) => {
                        state.update(cx, |state, cx| {
                            push_notice(state, e);
                            cx.notify();
                        });
                    }
                }
            })
            .detach();
        }
        Action::Unpair => {
            core.unpair(fingerprint.clone());
            UI.with(|ui| {
                let mut ui = ui.borrow_mut();
                ui.pairing.remove(&fingerprint);
                if ui.selected.as_deref() == Some(fingerprint.as_str()) {
                    ui.selected = None;
                }
            });
            state.update(cx, |state, cx| {
                state.sync();
                cx.notify();
            });
        }
    }
}

/// The Devices tab body: hint line, tiles (or the empty card), the add-by-IP disclosure and the
/// selected device's panel.
pub fn devices_section(
    snap: &Snapshot,
    state: &Entity<AppState>,
    core: &Arc<Core>,
    theme: &Theme,
    window: &Window,
    cx: &mut Context<Shell>,
) -> Div {
    let mut root = div().flex().flex_col().gap_4();
    if show_hint(snap) {
        root = root.child(
            div()
                .max_w(px(460.))
                .text_size(px(15.))
                .line_height(px(22.))
                .text_color(theme.muted)
                .child(intro_text(snap)),
        );
    }

    if snap.peers.is_empty() && snap.offline.is_empty() {
        root = root
            .child(empty_state(snap, theme))
            .child(add_host::disclosure(state, cx, theme));
    } else {
        let mut grid = div().flex().flex_row().flex_wrap().gap_4();
        for peer in &snap.peers {
            grid = grid.child(peer_tile(snap, peer, state, core, theme));
        }
        for paired in &snap.offline {
            grid = grid.child(offline_tile(snap, paired, state, theme));
        }
        // The "Not showing up?" link shares the tile row's trailing space, as in the design,
        // instead of adding a row between the tiles and the panel.
        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .gap_4()
                .child(grid.flex_1().min_w_0())
                .child(
                    div()
                        .flex_none()
                        .child(add_host::disclosure(state, cx, theme)),
                ),
        );
    }

    if let Some(panel) = selected_panel(snap, state, core, theme, window, cx) {
        root = root.child(panel);
    }
    if let Some(menu) = context_menu(snap, state, core, theme) {
        root = root.child(menu);
    }
    root
}

/// The hint is for something happening (a pair request out, a device that cannot be reached) or
/// for picking among several devices. With a device selected and nothing happening it is noise.
fn show_hint(snap: &Snapshot) -> bool {
    if snap.has_waiting().is_some() || snap.has_unreachable().is_some() {
        return true;
    }
    let has_devices = !(snap.peers.is_empty() && snap.offline.is_empty());
    has_devices && selected().is_none()
}

fn intro_text(snap: &Snapshot) -> String {
    if let Some(fingerprint) = snap.has_waiting() {
        return match snap.pair_codes.get(&fingerprint) {
            Some(code) => format!(
                "Check that the other device shows {}, then accept there.",
                spaced_code(code)
            ),
            None => "Asking the other device…".into(),
        };
    }
    if let Some(peer) = snap.has_unreachable() {
        return format!(
            "{} can't see this computer on the network. Check both are on the same network, or add this computer by IP there.",
            peer.info.alias
        );
    }
    "Every computer running Tenkai shows up here. Pick one to pair, then place it where it sits on your desk.".into()
}

/// `482913` reads as `482 913` on both screens.
fn spaced_code(code: &str) -> String {
    if code.len() > 3 && code.is_ascii() {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

fn empty_state(snap: &Snapshot, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_5()
        .p_6()
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.card_shadow.clone())
        .child(mark(
            &snap.me.fingerprint,
            Mood::Searching,
            true,
            56.,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(17.))
                        .text_color(theme.fg)
                        .child("Looking for other computers…"),
                )
                .child(div().text_size(px(14.)).text_color(theme.muted).child(
                    "Open Tenkai on the other computer. Every computer running it shows up here.",
                )),
        )
}

fn peer_tile(
    snap: &Snapshot,
    peer: &Peer,
    state: &Entity<AppState>,
    core: &Arc<Core>,
    theme: &Theme,
) -> AnyElement {
    let fingerprint = peer.info.fingerprint.clone();
    let paired = snap.is_paired(&fingerprint);
    let waiting = matches!(pair_phase(&fingerprint), Some(PairPhase::Waiting));
    let outdated = device_state(Some(peer), paired, &snap.me) == DeviceState::Update;
    let disabled = waiting || outdated;
    let selected = selected().as_deref() == Some(fingerprint.as_str());
    let active = selected || waiting;
    let status = status_of(snap, Some(peer), &fingerprint);
    let mood = mood_of(snap, Some(peer), &fingerprint);

    let click_state = state.clone();
    let click_core = core.clone();
    let click_fp = fingerprint.clone();
    let menu_state = state.clone();
    let menu_fp = fingerprint.clone();

    let ring = if selected {
        theme.accent
    } else {
        theme.line.alpha(0.)
    };

    div()
        .id(ElementId::Name(format!("peer-{fingerprint}").into()))
        .flex()
        .flex_col()
        .items_center()
        .w(px(120.))
        .py(px(12.))
        .rounded(theme.node_radius())
        .when(active, |d| d.bg(theme.raised))
        .when(!disabled && !active, |d| {
            d.cursor_pointer().hover(|hover| hover.bg(theme.wash(0.05)))
        })
        .when(disabled, |d| d.opacity(0.85))
        .child(
            div()
                .p_1()
                .rounded(px(14.))
                .border_2()
                .border_color(ring)
                .child(mark(&fingerprint, mood, false, 68., theme)),
        )
        .child(
            div()
                .mt_2()
                .w_full()
                .text_align(gpui::TextAlign::Center)
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.fg)
                .child(peer.info.alias.clone()),
        )
        .child(status_chip(&status, theme))
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            if disabled {
                return;
            }
            if paired {
                select(&click_state, Some(click_fp.clone()), cx);
            } else {
                perform(
                    Action::Pair,
                    click_fp.clone(),
                    click_state.clone(),
                    click_core.clone(),
                    cx,
                );
            }
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                select(&menu_state, Some(menu_fp.clone()), cx);
                open_menu(&menu_state, menu_fp.clone(), event.position, cx);
            },
        )
        .into_any_element()
}

fn offline_tile(
    snap: &Snapshot,
    paired: &PairedDevice,
    state: &Entity<AppState>,
    theme: &Theme,
) -> AnyElement {
    let fingerprint = paired.fingerprint.clone();
    let status = status_of(snap, None, &fingerprint);
    let selected = selected().as_deref() == Some(fingerprint.as_str());
    let click_state = state.clone();
    let click_fp = fingerprint.clone();
    let menu_state = state.clone();
    let menu_fp = fingerprint.clone();

    let tile = div()
        .id(ElementId::Name(format!("offline-{fingerprint}").into()))
        .flex()
        .flex_col()
        .items_center()
        .w(px(120.))
        .py(px(12.))
        .rounded(theme.node_radius())
        .when(selected, |d| d.bg(theme.raised))
        .when(!selected, |d| {
            d.cursor_pointer().hover(|hover| hover.bg(theme.wash(0.05)))
        })
        .child(
            div()
                .p_1()
                .rounded(px(14.))
                .border_2()
                .border_color(if selected {
                    theme.accent
                } else {
                    theme.line.alpha(0.)
                })
                .child(
                    div()
                        .opacity(0.72)
                        .child(mark(&fingerprint, Mood::Sad, false, 68., theme)),
                ),
        )
        .child(
            div()
                .mt_2()
                .w_full()
                .text_align(gpui::TextAlign::Center)
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.fg)
                .child(paired.alias.clone()),
        )
        .child(status_chip(&status, theme))
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            select(&click_state, Some(click_fp.clone()), cx);
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                select(&menu_state, Some(menu_fp.clone()), cx);
                open_menu(&menu_state, menu_fp.clone(), event.position, cx);
            },
        );
    tile.into_any_element()
}

fn selected_panel(
    snap: &Snapshot,
    state: &Entity<AppState>,
    core: &Arc<Core>,
    theme: &Theme,
    window: &Window,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let fingerprint = selected()?;
    let peer = snap.peer(&fingerprint).cloned();
    let paired_device = snap.paired_device(&fingerprint).cloned();
    if peer.is_none() && paired_device.is_none() {
        return None;
    }
    let name = peer
        .as_ref()
        .map(|p| p.info.alias.clone())
        .or_else(|| paired_device.as_ref().map(|p| p.alias.clone()))?;
    let os = peer
        .as_ref()
        .map(|p| p.info.os.clone())
        .or_else(|| paired_device.as_ref().map(|_| String::new()))
        .unwrap_or_default();
    let paired = snap.is_paired(&fingerprint);
    let placed = snap.placed(&fingerprint);
    let state_now = device_state(peer.as_ref(), paired, &snap.me);
    let can_control = paired && placed && state_now == DeviceState::Ready;
    let status = status_of(snap, peer.as_ref(), &fingerprint);
    let mood = if peer.is_none() {
        Mood::Sad
    } else {
        mood_of(snap, peer.as_ref(), &fingerprint)
    };

    let mut actions = div().flex().flex_row().items_center().gap_2();
    if paired {
        let control_state = state.clone();
        let control_core = core.clone();
        let control_fp = fingerprint.clone();
        let send_state = state.clone();
        let send_core = core.clone();
        let send_fp = fingerprint.clone();
        let terminal_state = state.clone();
        let terminal_fp = fingerprint.clone();
        let more_state = state.clone();
        let more_fp = fingerprint.clone();

        actions = actions.child(
            Button::new("device-control", "Control")
                .disabled(!can_control)
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    perform(
                        Action::Control,
                        control_fp.clone(),
                        control_state.clone(),
                        control_core.clone(),
                        cx,
                    );
                })
                .render(theme),
        );
        actions = actions.child(
            Button::new("device-send", "Send files…")
                .secondary()
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    perform(
                        Action::SendFiles,
                        send_fp.clone(),
                        send_state.clone(),
                        send_core.clone(),
                        cx,
                    );
                })
                .render(theme),
        );
        actions = actions.child(
            Button::new("device-terminal", "Terminal")
                .secondary()
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    terminal_state.update(cx, |state, cx| {
                        state.remote.select(&terminal_fp);
                        state.open(Sheet::Terminal);
                        cx.notify();
                    });
                })
                .render(theme),
        );
        actions = actions.child(
            div()
                .id("device-more")
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .rounded_full()
                .border_1()
                .border_color(theme.line)
                .text_size(px(13.))
                .text_color(theme.fg)
                .cursor_pointer()
                .hover(move |style| style.bg(theme.wash(0.06)))
                .child("⋯")
                .on_click(move |event: &ClickEvent, _: &mut Window, cx: &mut App| {
                    open_menu(&more_state, more_fp.clone(), event.position(), cx);
                }),
        );
    } else if peer.is_some() {
        let pair_state = state.clone();
        let pair_core = core.clone();
        let pair_fp = fingerprint.clone();
        let disabled = state_now == DeviceState::Update
            || matches!(pair_phase(&fingerprint), Some(PairPhase::Waiting));
        actions = actions.child(
            Button::new("device-pair", "Pair…")
                .variant(ButtonVariant::Primary)
                .disabled(disabled)
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    perform(
                        Action::Pair,
                        pair_fp.clone(),
                        pair_state.clone(),
                        pair_core.clone(),
                        cx,
                    );
                })
                .render(theme),
        );
    }

    let status_dot = match status.tone {
        Tone::Accent => theme.accent,
        Tone::Danger => theme.danger,
        Tone::Muted => theme.muted,
    };

    let mut panel = div()
        .flex()
        .flex_col()
        .p_5()
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.card_shadow.clone())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(mark(&fingerprint, mood, false, 44., theme))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_family(fonts::DISPLAY)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .text_color(theme.fg)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .when(!os.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(theme.muted)
                                            .child(os_label(&os)),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(12.))
                                            .text_color(theme.faint)
                                            .child("·"),
                                    )
                                })
                                .child(div().size(px(5.)).rounded_full().bg(status_dot))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted)
                                        .child(status.label.clone()),
                                ),
                        ),
                )
                .child(actions),
        );

    if let Some(reason) = pair_reason(&fingerprint) {
        panel = panel.child(
            div()
                .mt_3()
                .p_3()
                .rounded(px(12.))
                .bg(theme.danger.alpha(0.08))
                .border_1()
                .border_color(theme.danger.alpha(0.25))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(theme.fg)
                .child(reason),
        );
    }

    if paired {
        panel = panel.child(div().mt_3().h(px(1.)).bg(theme.line)).child(
            div()
                .flex()
                .flex_row()
                .items_stretch()
                .py_6()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .flex_1()
                        .min_w_0()
                        .pr_6()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.faint)
                                .child("Where it sits"),
                        )
                        .child(calibrate::placement(state, &fingerprint, window, cx)),
                )
                .child(div().w(px(1.)).bg(theme.line))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .flex_1()
                        .min_w_0()
                        .pl_6()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.faint)
                                .child(format!("From {name}")),
                        )
                        .child(remote::controls(state, &fingerprint, cx)),
                ),
        );

        if let Some(reason) = state_reason(state_now, &name, &os) {
            let wake_state = state.clone();
            let wake_core = core.clone();
            let wake_fp = fingerprint.clone();
            let can_wake = snap.wakeable(&fingerprint);
            panel = panel.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .mb_4()
                    .p_3()
                    .rounded(px(12.))
                    .bg(theme.wash(0.03))
                    .child(status_chip(&status, theme))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(format!("{reason}.")),
                    )
                    .when(can_wake, |d| {
                        d.child(
                            Button::new("device-note-wake", "Wake up")
                                .quiet()
                                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                                    perform(
                                        Action::Wake,
                                        wake_fp.clone(),
                                        wake_state.clone(),
                                        wake_core.clone(),
                                        cx,
                                    );
                                })
                                .render(theme),
                        )
                    }),
            );
        }

        panel = panel.child(div().h(px(1.)).bg(theme.line)).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_4()
                .pt_5()
                .child(checks::connection(state, &fingerprint, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(theme.faint)
                        .child(edge_hint(snap, &fingerprint, &name)),
                ),
        );
    }

    Some(panel.into_any_element())
}

/// The footer hint: which edge the pointer crosses, and the key that brings it back.
fn edge_hint(snap: &Snapshot, fingerprint: &str, name: &str) -> String {
    let edge = snap
        .portals
        .get(fingerprint)
        .map_or("right", |portal| match portal.edge {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        });
    let release = if cfg!(target_os = "macos") {
        "⌃⌥Esc"
    } else {
        "Ctrl Alt Esc"
    };
    format!("Move the pointer past the {edge} edge to use {name}. {release} brings it back.")
}

fn context_menu(
    snap: &Snapshot,
    state: &Entity<AppState>,
    core: &Arc<Core>,
    theme: &Theme,
) -> Option<AnyElement> {
    let menu = UI.with(|ui| ui.borrow().menu.as_ref().map(|m| m.fingerprint.clone()))?;
    let at = UI.with(|ui| ui.borrow().menu.as_ref().map(|m| m.at))?;
    let fingerprint = menu;
    let peer = snap.peer(&fingerprint).cloned();
    let paired = snap.is_paired(&fingerprint);
    let alias = peer
        .as_ref()
        .map(|p| p.info.alias.clone())
        .or_else(|| snap.paired_device(&fingerprint).map(|p| p.alias.clone()))
        .unwrap_or_default();
    let state_now = if peer.is_some() {
        device_state(peer.as_ref(), paired, &snap.me)
    } else {
        DeviceState::Offline
    };
    let waiting = matches!(pair_phase(&fingerprint), Some(PairPhase::Waiting));

    let mut card = div()
        .id("device-context-menu")
        .flex()
        .flex_col()
        .p_1()
        .min_w(px(210.))
        .max_w(px(340.))
        .rounded(px(10.))
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.pop_shadow.clone())
        .occlude();

    if peer.is_none() {
        if snap.wakeable(&fingerprint) {
            card = card.child(menu_item(
                "Wake up",
                true,
                false,
                Action::Wake,
                &fingerprint,
                state,
                core,
                theme,
            ));
        }
        card = card.child(menu_item(
            "Forget",
            true,
            true,
            Action::Unpair,
            &fingerprint,
            state,
            core,
            theme,
        ));
    } else if state_now == DeviceState::Update {
        card = card.child(menu_text("Needs a Tenkai update", theme));
    } else if !paired {
        card = card.child(menu_item(
            "Pair…",
            !waiting,
            false,
            Action::Pair,
            &fingerprint,
            state,
            core,
            theme,
        ));
    } else {
        let control_label = if state_now == DeviceState::Setup {
            format!("Control: finish setup on {alias}")
        } else {
            "Control".into()
        };
        card = card.child(menu_item(
            &control_label,
            snap.placed(&fingerprint) && state_now == DeviceState::Ready,
            false,
            Action::Control,
            &fingerprint,
            state,
            core,
            theme,
        ));
        card = card.child(menu_item(
            "Send files…",
            true,
            false,
            Action::SendFiles,
            &fingerprint,
            state,
            core,
            theme,
        ));
        if snap.placed(&fingerprint) {
            card = card.child(menu_item(
                "Take off screens",
                true,
                false,
                Action::TakeOff,
                &fingerprint,
                state,
                core,
                theme,
            ));
        }
        card = card.child(div().h(px(1.)).my_1().bg(theme.line));
        card = card.child(menu_item(
            "Unpair",
            true,
            true,
            Action::Unpair,
            &fingerprint,
            state,
            core,
            theme,
        ));
    }

    let close_state = state.clone();
    card = card.on_mouse_down_out(move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
        close_menu(&close_state, cx);
    });

    Some(
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(8.))
                .child(card),
        )
        .priority(1)
        .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn menu_item(
    label: &str,
    enabled: bool,
    danger: bool,
    action: Action,
    fingerprint: &str,
    state: &Entity<AppState>,
    core: &Arc<Core>,
    theme: &Theme,
) -> AnyElement {
    let state2 = state.clone();
    let core2 = core.clone();
    let fp2 = fingerprint.to_string();
    let hover = theme.wash(0.08);
    let color = if danger { theme.danger } else { theme.fg };
    let mut row = div()
        .id(ElementId::Name(
            format!("menu-{action:?}-{fingerprint}").into(),
        ))
        .flex()
        .items_center()
        .h(px(28.))
        .px_2()
        .rounded(px(6.))
        .min_w_0()
        .truncate()
        .text_size(px(12.5))
        .text_color(color)
        .child(label.to_string());
    if enabled {
        row = row
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                perform(action, fp2.clone(), state2.clone(), core2.clone(), cx);
            });
    } else {
        row = row.opacity(0.4);
    }
    row.into_any_element()
}

fn menu_text(label: &str, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .h(px(28.))
        .px_2()
        .min_w_0()
        .truncate()
        .text_size(px(12.5))
        .text_color(theme.muted)
        .child(label.to_string())
        .into_any_element()
}

fn status_chip(status: &Status, theme: &Theme) -> Div {
    let (text, dot) = match status.tone {
        Tone::Accent => (theme.accent_text, theme.accent),
        Tone::Danger => (theme.danger, theme.danger),
        Tone::Muted => (theme.muted, theme.muted),
    };
    div()
        .mt_1()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .text_size(px(12.))
        .text_color(text)
        .child(div().size(px(6.)).rounded_full().bg(dot).flex_none())
        .child(status.label.clone())
}

/// The two marks in divs: Lingkar rings for this computer, a screen with a light on its edge for
/// every other device. S3 owns the final artwork in `mark.rs`; this is the slot it replaces.
pub fn mark(seed: &str, mood: Mood, is_self: bool, size: f32, theme: &Theme) -> Div {
    let _ = seed;
    let accent = if mood == Mood::Sad {
        theme.faint
    } else {
        theme.accent
    };
    let root = div()
        .relative()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center();

    if is_self {
        let pulse = if mood == Mood::Searching { 0.30 } else { 0.0 };
        let mut rings = div()
            .size(px(size * 0.86))
            .rounded_full()
            .border(px((size * 0.046).max(1.)))
            .border_color(accent.alpha(0.72))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(size * 0.5))
                    .rounded_full()
                    .border(px((size * 0.06).max(1.5)))
                    .border_color(accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().size(px(size * 0.16)).rounded_full().bg(accent)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(size * 0.10))
                    .right(px(size * 0.10))
                    .size(px(size * 0.12))
                    .rounded_full()
                    .bg(accent.alpha(if mood == Mood::Happy { 1.0 } else { 0.65 })),
            );
        if pulse > 0.0 {
            rings = rings.child(
                div()
                    .absolute()
                    .top(px(size * 0.02))
                    .left(px(size * 0.02))
                    .size(px(size * 0.96))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(accent.alpha(pulse)),
            );
        }
        root.child(rings)
    } else {
        let light = match mood {
            Mood::Happy => 0.95,
            Mood::Waiting | Mood::Searching => 0.7,
            Mood::Sad => 0.35,
            Mood::Idle => 0.6,
        };
        let screen = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(size * 0.64))
                    .h(px(size * 0.44))
                    .rounded(px(size * 0.09))
                    .border(px((size * 0.036).max(1.5)))
                    .border_color(theme.fg.alpha(0.28))
                    .bg(theme.fg.alpha(0.04)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(size * 0.04))
                    .top(px(size * 0.27))
                    .size(px(size * 0.30))
                    .rounded_full()
                    .bg(accent.alpha(light)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(size * 0.13))
                    .w(px(size * 0.2))
                    .h(px((size * 0.03).max(1.5)))
                    .rounded_full()
                    .bg(theme.fg.alpha(0.22)),
            );
        root.child(screen)
    }
}

pub fn self_mark(seed: &str, size: f32, theme: &Theme) -> Div {
    mark(seed, Mood::Idle, true, size, theme)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tenkai_core::network::discovery::DeviceType;

    fn info(proto: u32, controllable: bool) -> DeviceInfo {
        DeviceInfo {
            alias: "other".into(),
            device_type: DeviceType::Desktop,
            os: "macos".into(),
            fingerprint: "fp".into(),
            aspect_ratio: 1.6,
            telemetry_port: 1,
            transfer_port: 2,
            kvm_port: 3,
            proto,
            mac: None,
            controllable,
            available: true,
            text: true,
        }
    }

    fn peer(proto: u32, controllable: bool) -> Peer {
        Peer {
            info: info(proto, controllable),
            addr: "127.0.0.1".parse().unwrap(),
            seen: std::time::Instant::now(),
        }
    }

    #[test]
    fn a_device_is_ready_set_up_offline_or_outdated() {
        let me = info(4, true);
        assert_eq!(device_state(None, true, &me), DeviceState::Offline);
        assert_eq!(
            device_state(Some(&peer(3, true)), true, &me),
            DeviceState::Update
        );
        assert_eq!(
            device_state(Some(&peer(4, false)), true, &me),
            DeviceState::Setup
        );
        assert_eq!(
            device_state(Some(&peer(4, false)), false, &me),
            DeviceState::Ready
        );
        assert_eq!(
            device_state(Some(&peer(4, true)), true, &me),
            DeviceState::Ready
        );
        let mut unavailable = peer(4, true);
        unavailable.info.available = false;
        assert_eq!(
            device_state(Some(&unavailable), true, &me),
            DeviceState::Offline
        );
    }
}
