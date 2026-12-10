//! Devices: every Tenkai this computer can hear, its state, and the actions on it.
//!
//! Home and the Devices page render the same list (`devices_section`). A right-click opens an
//! in-window menu at the pointer; the selected device gets a panel with the long actions, so the
//! same things are reachable without a mouse button two. Every action goes through `Core`; the
//! list itself only reads [`Snapshot`], a copy of the state taken once per render.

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
    platform::Portal,
    settings::PairedDevice,
};

use super::Shell;
use tenkai_app::fonts;
use tenkai_app::theme::{self, Mode, Theme};
use tenkai_app::ui::{Button, ButtonVariant};

use crate::state::{AppState, Kvm, Route};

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
                ui.borrow_mut()
                    .pairing
                    .insert(fingerprint.clone(), PairPhase::Waiting);
            });
            notify(&state, cx);
            cx.spawn(async move |cx| {
                let answer = core.pair(fingerprint.clone()).await;
                state.update(cx, |_, cx| {
                    UI.with(|ui| {
                        let mut ui = ui.borrow_mut();
                        match answer {
                            Ok(PairAnswer::Accepted) => {
                                ui.pairing.remove(&fingerprint);
                                ui.selected = Some(fingerprint.clone());
                            }
                            Ok(PairAnswer::Declined) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::Declined);
                            }
                            Ok(PairAnswer::NoAnswer) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::NoAnswer);
                            }
                            Ok(PairAnswer::Unknown) => {
                                ui.pairing.insert(fingerprint.clone(), PairPhase::Unknown);
                            }
                            Err(e) => {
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
                if let Err(e) = core.control(fingerprint).await {
                    state.update(cx, |state, cx| {
                        push_notice(state, e);
                        cx.notify();
                    });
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
                if let Ok(Ok(Some(paths))) = prompt.await
                    && let Err(e) = core.send_paths(fingerprint, paths).await
                {
                    state.update(cx, |state, cx| {
                        push_notice(state, e);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        Action::TakeOff => {
            cx.spawn(async move |cx| {
                let outcome = core.set_portal(fingerprint, None, true).await;
                state.update(cx, |state, cx| {
                    state.sync();
                    match outcome {
                        Err(e) => push_notice(state, e),
                        Ok(Some(message)) => push_notice(state, message),
                        Ok(None) => {}
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        Action::Wake => {
            cx.spawn(async move |cx| {
                if let Err(e) = core.wake(fingerprint).await {
                    state.update(cx, |state, cx| {
                        push_notice(state, e);
                        cx.notify();
                    });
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

fn who(state: &Entity<AppState>, cx: &App) -> Arc<Core> {
    state.read(cx).core.clone()
}

pub fn render(state: &Entity<AppState>, cx: &mut Context<Shell>) -> AnyElement {
    let theme = palette(cx);
    let snap = Snapshot::read(state, cx);
    let core = who(state, cx);
    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(heading(Route::Devices, "Every Tenkai nearby, its state, and the actions on it. Right-click a device for its menu.", &theme))
        .child(section("Devices", "Pair a computer, then place it around your screens.", &theme).child(devices_section(&snap, state, &core, &theme, true)).render(&theme))
        .into_any_element()
}

/// The list itself, without a card around it: Home and the Devices page both host this.
pub fn devices_section(
    snap: &Snapshot,
    state: &Entity<AppState>,
    core: &Arc<Core>,
    theme: &Theme,
    with_intro: bool,
) -> Div {
    let mut root = div().flex().flex_col().gap_4();
    if with_intro {
        root = root.child(
            div()
                .text_size(px(14.))
                .line_height(px(21.))
                .text_color(theme.muted)
                .child(intro_text(snap)),
        );
    }

    if snap.peers.is_empty() && snap.offline.is_empty() {
        root = root.child(empty_state(snap, theme));
    } else {
        let mut grid = div().flex().flex_row().flex_wrap().gap_x_4().gap_y_5();
        for peer in &snap.peers {
            grid = grid.child(peer_tile(snap, peer, state, core, theme));
        }
        for paired in &snap.offline {
            grid = grid.child(offline_tile(snap, paired, state, core, theme));
        }
        root = root.child(grid);
    }

    if let Some(panel) = selected_panel(snap, state, core, theme) {
        root = root.child(panel);
    }
    if let Some(menu) = context_menu(snap, state, core, theme) {
        root = root.child(menu);
    }
    root
}

fn intro_text(snap: &Snapshot) -> String {
    if let Some(fingerprint) = snap.has_waiting() {
        return match snap.pair_codes.get(&fingerprint) {
            Some(code) => format!("Check that the other device shows {code}, then accept there."),
            None => "Asking the other device…".into(),
        };
    }
    if let Some(peer) = snap.has_unreachable() {
        return format!(
            "{} can't see this computer on the network. Check both are on the same network, or add this computer by IP there.",
            peer.info.alias
        );
    }
    if let Some(fingerprint) = selected()
        && snap.is_paired(&fingerprint)
        && let Some(peer) = snap.peer(&fingerprint)
        && device_state(Some(peer), true, &snap.me) == DeviceState::Ready
    {
        return format!(
            "Move the pointer past this screen's edge to use {}. Move it back out the far side to return, or the other device can reach this one the same way.",
            peer.info.alias
        );
    }
    "Every computer running Tenkai shows up here. Pick one to pair, then place it where it sits on your desk.".into()
}

fn empty_state(snap: &Snapshot, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_5()
        .p_5()
        .rounded(theme.card_radius())
        .bg(theme.wash(0.04))
        .border_1()
        .border_color(theme.line)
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
                        .text_size(px(16.))
                        .text_color(theme.fg)
                        .child("Looking for other computers…"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted)
                        .child("Open Tenkai on the other computer."),
                ),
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
    let active = selected().as_deref() == Some(fingerprint.as_str()) && paired;
    let status = status_of(snap, Some(peer), &fingerprint);
    let mood = mood_of(snap, Some(peer), &fingerprint);

    let click_state = state.clone();
    let click_core = core.clone();
    let click_fp = fingerprint.clone();
    let menu_state = state.clone();
    let menu_fp = fingerprint.clone();

    let ring = if active {
        theme.accent
    } else {
        theme.line.alpha(0.)
    };

    div()
        .id(ElementId::Name(format!("peer-{fingerprint}").into()))
        .flex()
        .flex_col()
        .items_center()
        .w(px(128.))
        .px_2()
        .pt_3()
        .pb_2()
        .rounded(theme.node_radius())
        .when(!disabled, |d| {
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
                .text_size(px(13.))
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
    core: &Arc<Core>,
    theme: &Theme,
) -> AnyElement {
    let fingerprint = paired.fingerprint.clone();
    let status = status_of(snap, None, &fingerprint);
    let wakeable = snap.wakeable(&fingerprint);
    let wake_state = state.clone();
    let wake_core = core.clone();
    let wake_fp = fingerprint.clone();
    let forget_state = state.clone();
    let forget_core = core.clone();
    let forget_fp = fingerprint.clone();
    let menu_state = state.clone();
    let menu_fp = fingerprint.clone();

    let mut tile = div()
        .id(ElementId::Name(format!("offline-{fingerprint}").into()))
        .flex()
        .flex_col()
        .items_center()
        .w(px(128.))
        .px_2()
        .pt_3()
        .pb_2()
        .rounded(theme.node_radius())
        .child(
            div()
                .p_1()
                .opacity(0.72)
                .child(mark(&fingerprint, Mood::Sad, false, 68., theme)),
        )
        .child(
            div()
                .mt_2()
                .w_full()
                .text_align(gpui::TextAlign::Center)
                .truncate()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.fg)
                .child(paired.alias.clone()),
        )
        .child(status_chip(&status, theme));

    if wakeable {
        tile = tile.child(
            div()
                .id(ElementId::Name(format!("wake-{fingerprint}").into()))
                .mt_1()
                .text_size(px(11.))
                .text_color(theme.accent_text)
                .cursor_pointer()
                .hover(|hover| hover.underline())
                .child("Wake up")
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    perform(
                        Action::Wake,
                        wake_fp.clone(),
                        wake_state.clone(),
                        wake_core.clone(),
                        cx,
                    );
                }),
        );
    }
    tile = tile
        .child(
            div()
                .id(ElementId::Name(format!("forget-{fingerprint}").into()))
                .mt_1()
                .text_size(px(11.))
                .text_color(theme.faint)
                .cursor_pointer()
                .hover(|hover| hover.text_color(theme.danger))
                .child("Forget")
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    perform(
                        Action::Unpair,
                        forget_fp.clone(),
                        forget_state.clone(),
                        forget_core.clone(),
                        cx,
                    );
                }),
        )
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
    let in_flow = state_now == DeviceState::Ready && paired;
    let mood = if peer.is_none() {
        Mood::Sad
    } else {
        mood_of(snap, peer.as_ref(), &fingerprint)
    };

    let mut actions = div().flex().flex_row().flex_wrap().items_center().gap_2();
    if paired {
        let control_state = state.clone();
        let control_core = core.clone();
        let control_fp = fingerprint.clone();
        let send_state = state.clone();
        let send_core = core.clone();
        let send_fp = fingerprint.clone();
        let off_state = state.clone();
        let off_core = core.clone();
        let off_fp = fingerprint.clone();
        let wake_state = state.clone();
        let wake_core = core.clone();
        let wake_fp = fingerprint.clone();
        let unpair_state = state.clone();
        let unpair_core = core.clone();
        let unpair_fp = fingerprint.clone();

        actions = actions.child(
            Button::new("device-control", "Control")
                .variant(ButtonVariant::Accent)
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
                .quiet()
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
        if placed {
            actions = actions.child(
                Button::new("device-off", "Take off screens")
                    .quiet()
                    .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        perform(
                            Action::TakeOff,
                            off_fp.clone(),
                            off_state.clone(),
                            off_core.clone(),
                            cx,
                        );
                    })
                    .render(theme),
            );
        }
        if state_now == DeviceState::Offline && snap.wakeable(&fingerprint) {
            actions = actions.child(
                Button::new("device-wake", "Wake up")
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
            );
        }
        actions = actions.child(
            div()
                .id("device-unpair")
                .cursor_pointer()
                .px_2()
                .py_1()
                .text_size(px(12.))
                .text_color(theme.faint)
                .hover(|hover| hover.text_color(theme.danger))
                .child("Unpair")
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    perform(
                        Action::Unpair,
                        unpair_fp.clone(),
                        unpair_state.clone(),
                        unpair_core.clone(),
                        cx,
                    );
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

    let mut panel = div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(theme.card_radius())
        .bg(theme.wash(0.04))
        .border_1()
        .border_color(theme.line)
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
                        .gap_0p5()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_family(fonts::DISPLAY)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .text_color(theme.fg)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .when(!os.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(theme.muted)
                                            .child(os_label(&os)),
                                    )
                                })
                                .child(status_chip(&status, theme)),
                        ),
                )
                .child(actions),
        );

    if paired {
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
        let mut foot = div().flex().flex_row().items_center().gap_3();
        let checks_state = state.clone();
        foot = foot.child(
            Button::new("device-checks", "Check connection")
                .quiet()
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    checks_state.update(cx, |state, cx| {
                        state.go(Route::Checks);
                        cx.notify();
                    });
                })
                .render(theme),
        );
        if in_flow {
            foot = foot.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child("Move the pointer past the screen edge, or press Control above."),
            );
        }
        panel = panel.child(foot);
    }

    Some(panel.into_any_element())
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
        .text_size(px(11.5))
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

/// Page heading used by Home, Devices and Add by IP, so all three share one typographic scale.
pub fn heading(route: Route, note: &str, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.))
                        .text_color(theme.fg)
                        .child(route.title()),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(theme.wash(0.08))
                        .text_size(px(11.))
                        .text_color(theme.muted)
                        .child(route.piece()),
                ),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.muted)
                .child(note.to_string()),
        )
}

/// A themed card with a labelled rule, matching Home's Areas in the React app.
pub fn section(title: &str, note: &str, _theme: &Theme) -> tenkai_app::ui::Section {
    tenkai_app::ui::Section::new(title.to_string()).subtitle(note.to_string())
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
    }
}
