//! Calibrate: the desk map (S5).
//!
//! This computer's screens are drawn to scale with each paired device on the edge it
//! sits beside. A device can be dragged onto an edge (with snapping), placed from the
//! keyboard, resized along that edge, or taken off. A nearby device that is not paired
//! yet can be dropped on the map too: it is paired first, then placed.
//!
//! The geometry (free stretches, corner keep-outs, default placement) is Tenkai's own
//! `tenkai_core::platform::{free_spans, fit}`; only the "nearest free slot" helper lives
//! here because the map, not the cursor tracker, needs it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui::prelude::*;
use gpui::*;
use tenkai_core::{
    kvm,
    network::discovery::Peer,
    platform::{self, Edge, Portal, Rect},
    settings::{Look, LookColor, Motion},
};

use super::{Shell, devices, rgba_from_hex};
use crate::state::AppState;
use tenkai_app::{
    fonts,
    theme::{self, Theme},
    ui::{Section, Slider},
};

/// Map canvas size in logical px, after scaling every screen into it.
const MAP_W: f32 = 420.0;
const MAP_H: f32 = 200.0;
/// Room around the screens for the device tiles.
const PAD: f32 = 96.0;
/// A dragged device snaps to an edge within this many map px.
const SNAP: f32 = 80.0;
const BAR: f32 = 6.0;
const MIN_LENGTH: f64 = 0.05;
const FIRST_EDGES: [Edge; 4] = [Edge::Right, Edge::Left, Edge::Top, Edge::Bottom];
/// The order the side pickers use, matching the React screen.
const EDGES: [Edge; 4] = [Edge::Left, Edge::Top, Edge::Bottom, Edge::Right];

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

fn vertical(edge: Edge) -> bool {
    matches!(edge, Edge::Left | Edge::Right)
}

fn edge_name(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "Left",
        Edge::Right => "Right",
        Edge::Top => "Top",
        Edge::Bottom => "Bottom",
    }
}

/// Every portal except `fingerprint`'s own.
fn others(portals: &HashMap<String, Portal>, fingerprint: &str) -> Vec<Portal> {
    portals
        .iter()
        .filter(|(f, _)| f.as_str() != fingerprint)
        .map(|(_, p)| *p)
        .collect()
}

/// A `length`-long segment as near `centre` as the free stretch of `edge` allows.
/// Mirrors the React screen's `slot`; the free-stretch maths itself comes from Core.
fn slot(
    screens: &[Rect],
    monitor: Rect,
    edge: Edge,
    taken: &[Portal],
    centre: f64,
    length: f64,
) -> Option<Portal> {
    let spans: Vec<(f64, f64)> = platform::free_spans(screens, monitor, edge, taken)
        .into_iter()
        .filter(|(a, b)| b - a >= MIN_LENGTH)
        .collect();
    let distance = |(a, b): (f64, f64)| {
        if centre < a {
            a - centre
        } else if centre > b {
            centre - b
        } else {
            0.0
        }
    };
    let (a, b) = *spans
        .iter()
        .min_by(|x, y| distance(**x).total_cmp(&distance(**y)))?;
    let len = length.min(b - a);
    if len < MIN_LENGTH {
        return None;
    }
    let start = (centre - len / 2.0).clamp(a, b - len);
    Some(Portal {
        edge,
        monitor,
        start,
        end: start + len,
        reach: 120.0,
    })
}

fn first_fit(
    screens: &[Rect],
    portals: &HashMap<String, Portal>,
    fingerprint: &str,
) -> Option<Portal> {
    let taken = others(portals, fingerprint);
    FIRST_EDGES
        .iter()
        .find_map(|edge| platform::fit(screens, *edge, &taken))
}

/// The free spot nearest map point `(at_x, at_y)`, if one is within `SNAP`.
#[allow(clippy::too_many_arguments)]
fn snap(
    screens: &[Rect],
    portals: &HashMap<String, Portal>,
    fingerprint: &str,
    at_x: f32,
    at_y: f32,
    min_x: f64,
    min_y: f64,
    scale: f64,
    length: f64,
) -> Option<Portal> {
    let px = min_x + f64::from(at_x - PAD) / scale;
    let py = min_y + f64::from(at_y - PAD) / scale;
    let taken = others(portals, fingerprint);
    let mut best: Option<(f64, Portal)> = None;
    for monitor in screens {
        for edge in EDGES {
            let v = vertical(edge);
            let line = match edge {
                Edge::Left => monitor.x,
                Edge::Right => monitor.x + monitor.w,
                Edge::Top => monitor.y,
                Edge::Bottom => monitor.y + monitor.h,
            };
            let along = if v {
                (py - monitor.y) / monitor.h
            } else {
                (px - monitor.x) / monitor.w
            };
            let past = (-along).max(0.0).max(along - 1.0) * if v { monitor.h } else { monitor.w };
            let distance = (if v { px - line } else { py - line }).hypot(past) * scale;
            if distance > f64::from(SNAP) || best.is_some_and(|(closest, _)| distance >= closest) {
                continue;
            }
            if let Some(portal) = slot(screens, *monitor, edge, &taken, along, length) {
                best = Some((distance, portal));
            }
        }
    }
    best.map(|(_, portal)| portal)
}

/// Where a portal's bar and device tile sit on the map, in map px.
#[derive(Clone, Copy)]
struct Layout {
    bar: Frame,
    tile: Frame,
}

#[derive(Clone, Copy)]
struct Frame {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn layout(portal: &Portal, aspect: f32, min_x: f64, min_y: f64, scale: f64) -> Layout {
    let monitor = portal.monitor;
    let v = vertical(portal.edge);
    let map_x = |x: f64| ((x - min_x) * scale) as f32 + PAD;
    let map_y = |y: f64| ((y - min_y) * scale) as f32 + PAD;
    let along = if v {
        map_y(monitor.y + portal.start * monitor.h)
    } else {
        map_x(monitor.x + portal.start * monitor.w)
    };
    let length =
        ((portal.end - portal.start) * if v { monitor.h } else { monitor.w } * scale) as f32;
    let depth = (PAD - 14.0).min((if v { length * aspect } else { length / aspect }).max(34.0));
    let line = match portal.edge {
        Edge::Left => map_x(monitor.x),
        Edge::Right => map_x(monitor.x + monitor.w),
        Edge::Top => map_y(monitor.y),
        Edge::Bottom => map_y(monitor.y + monitor.h),
    };
    // left/top tiles sit outside the screen, right/bottom ones just past the line
    let out = if matches!(portal.edge, Edge::Left | Edge::Top) {
        line - 8.0 - depth
    } else {
        line + 8.0
    };
    let bar = if v {
        Frame {
            x: line - BAR / 2.0,
            y: along,
            w: BAR,
            h: length,
        }
    } else {
        Frame {
            x: along,
            y: line - BAR / 2.0,
            w: length,
            h: BAR,
        }
    };
    let tile = if v {
        Frame {
            x: out,
            y: along,
            w: depth,
            h: length,
        }
    } else {
        Frame {
            x: along,
            y: out,
            w: length,
            h: depth,
        }
    };
    Layout { bar, tile }
}

// ---------------------------------------------------------------------------
// Device state labels (the same checks pairing badges use)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ready,
    Setup,
    Offline,
    Update,
}

fn state_of(
    peer: Option<&Peer>,
    paired: bool,
    me: &tenkai_core::network::discovery::DeviceInfo,
) -> State {
    let Some(peer) = peer else {
        return State::Offline;
    };
    if peer.info.proto != me.proto {
        State::Update
    } else if paired && !peer.info.controllable {
        State::Setup
    } else {
        State::Ready
    }
}

fn state_label(state: State) -> &'static str {
    match state {
        State::Ready => "Ready",
        State::Setup => "Needs setup",
        State::Offline => "Offline",
        State::Update => "Needs update",
    }
}

/// Why a device cannot be driven yet, in one line; `None` when ready.
fn state_reason(state: State, alias: &str, os: &str) -> Option<String> {
    match state {
        State::Ready => None,
        State::Setup => Some(format!("{alias} is not ready. {}", setup_how(os))),
        State::Update => Some(format!("{alias} needs a Tenkai update on both devices.")),
        State::Offline => Some(format!(
            "{alias} is not on the network. Turn it on and open Tenkai there."
        )),
    }
}

fn setup_how(os: &str) -> &'static str {
    match os {
        "macos" => "On the Mac: Tenkai → About → Allow Accessibility (again after each update).",
        "windows" => "Open Tenkai there and follow its setup.",
        _ => "Open Tenkai there and follow its setup.",
    }
}

// ---------------------------------------------------------------------------
// UI-local state: these views are plain functions, so a drag belongs to the screen
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Item {
    fingerprint: String,
    alias: String,
    aspect: f32,
    peer: Option<Peer>,
}

#[derive(Clone)]
struct Drag {
    item: Item,
    from: Option<Portal>,
    length: f64,
    origin: (f32, f32),
    at: (f32, f32),
    to: Option<Portal>,
    moved: bool,
    from_tray: bool,
}

#[derive(Default)]
struct Ui {
    drag: Option<Drag>,
    selected: Option<String>,
    notice: Option<String>,
    /// A placement that has been sent to Core but is not in the snapshot yet.
    pending: HashMap<String, Option<Portal>>,
    focus: Option<(u64, FocusHandle)>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

fn notice(text: Option<String>) {
    UI.with(|ui| ui.borrow_mut().notice = text);
}

fn portals_now(state: &Entity<AppState>, cx: &App) -> HashMap<String, Portal> {
    let s = state.read(cx);
    let mut portals = s.device.portals.clone();
    UI.with(|ui| {
        for (fingerprint, portal) in &ui.borrow().pending {
            match portal {
                Some(portal) => portals.insert(fingerprint.clone(), *portal),
                None => portals.remove(fingerprint),
            };
        }
    });
    portals.retain(|_, portal| s.screens.contains(&portal.monitor));
    portals
}

// ---------------------------------------------------------------------------
// Core calls
// ---------------------------------------------------------------------------

/// Store (or remove) a portal and wait for Core's answer off the UI thread.
fn run_portal(
    state: &Entity<AppState>,
    fingerprint: String,
    portal: Option<Portal>,
    sync: bool,
    cx: &mut App,
) {
    UI.with(|ui| ui.borrow_mut().pending.insert(fingerprint.clone(), portal));
    state.update(cx, |_, cx| cx.notify());
    let core = state.read(cx).core.clone();
    let entity = state.clone();
    cx.spawn(async move |cx| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let worker = core.clone();
        let fp = fingerprint.clone();
        core.spawn(async move {
            let _ = tx.send(worker.set_portal(fp, portal, sync).await);
        });
        let result = rx.await;
        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                UI.with(|ui| ui.borrow_mut().pending.remove(&fingerprint));
                s.sync();
                match result {
                    Ok(Ok(why)) => notice(why),
                    Ok(Err(e)) => notice(Some(e)),
                    Err(_) => notice(Some("The placement did not finish.".into())),
                }
                cx.notify();
            });
        });
    })
    .detach();
}

/// Pair first when the item is a nearby unpaired device, then place it.
fn pair_then_place(state: &Entity<AppState>, item: Item, portal: Portal, sync: bool, cx: &mut App) {
    if item.peer.is_none() {
        UI.with(|ui| ui.borrow_mut().selected = Some(item.fingerprint.clone()));
        run_portal(state, item.fingerprint, Some(portal), sync, cx);
        return;
    }
    notice(Some(format!("Asking {}…", item.alias)));
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        ui.pending.insert(item.fingerprint.clone(), Some(portal));
        ui.selected = Some(item.fingerprint.clone());
    });
    let core = state.read(cx).core.clone();
    let entity = state.clone();
    state.update(cx, |_, cx| cx.notify());
    let alias = item.alias.clone();
    let cleanup = item.fingerprint.clone();
    let fingerprint = item.fingerprint;
    cx.spawn(async move |cx| {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let worker = core.clone();
        core.spawn(async move {
            let answer = worker.pair(fingerprint.clone()).await;
            let placed = if matches!(answer, Ok(kvm::PairAnswer::Accepted)) {
                Some(
                    worker
                        .set_portal(fingerprint.clone(), Some(portal), sync)
                        .await,
                )
            } else {
                None
            };
            let _ = tx.send((answer, placed));
        });
        let result = rx.await;
        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                UI.with(|ui| ui.borrow_mut().pending.remove(&cleanup));
                match result {
                    Ok((Ok(kvm::PairAnswer::Accepted), placed)) => {
                        s.sync();
                        match placed {
                            Some(Ok(why)) => notice(why),
                            Some(Err(e)) => notice(Some(e)),
                            None => notice(None),
                        }
                    }
                    Ok((Ok(kvm::PairAnswer::Declined), _)) => {
                        notice(Some(format!("{alias} declined the pairing.")))
                    }
                    Ok((Ok(kvm::PairAnswer::NoAnswer), _)) => {
                        notice(Some(format!("{alias} did not answer in time.")))
                    }
                    Ok((Ok(kvm::PairAnswer::Unknown), _)) => {
                        notice(Some(format!("{alias} no longer sees this computer.")))
                    }
                    Ok((Err(e), _)) => notice(Some(e)),
                    Err(_) => notice(Some("The pairing did not finish.".into())),
                }
                cx.notify();
            });
        });
    })
    .detach();
}

fn put(state: &Entity<AppState>, item: Item, to: Portal, from: Option<Portal>, cx: &mut App) {
    // only a changed side needs the other computer to follow; a resize or a nudge does not
    let sync = from.is_none_or(|portal| portal.edge != to.edge);
    pair_then_place(state, item, to, sync, cx);
}

// ---------------------------------------------------------------------------
// Small pieces of the page
// ---------------------------------------------------------------------------

fn chip(
    id: (&'static str, usize),
    label: &'static str,
    on: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let selected = theme.clone();
    let idle = theme.clone();
    let hover = theme.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .px_3()
        .py_1p5()
        .rounded_full()
        .text_size(px(12.5))
        .font_family(fonts::BODY)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(on, move |d| d.bg(selected.fg).text_color(selected.ink))
        .when(!on, move |d| {
            d.bg(idle.wash(0.05))
                .text_color(idle.muted)
                .hover(move |s| s.bg(hover.wash(0.09)).text_color(hover.fg))
        })
        .child(label)
        .on_click(on_click)
}

fn field(label: impl Into<SharedString>, control: impl IntoElement, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .child(
            div()
                .w(px(86.))
                .flex_none()
                .text_sm()
                .text_color(theme.muted)
                .child(label.into().to_string()),
        )
        .child(div().flex_1().min_w_0().child(control))
}

fn rect_at(position: Frame) -> Div {
    div()
        .absolute()
        .left(px(position.x))
        .top(px(position.y))
        .w(px(position.w))
        .h(px(position.h))
}

fn peer_dot(position: (f32, f32), state: State, theme: &Theme) -> Div {
    let color = if state == State::Offline {
        theme.muted
    } else {
        theme.danger
    };
    div()
        .absolute()
        .left(px(position.0))
        .top(px(position.1))
        .size(px(8.))
        .rounded_full()
        .bg(color)
        .border_2()
        .border_color(theme.raised)
}

fn device_mark(seed: &str, size: f32, state: State, selected: bool, theme: &Theme) -> Div {
    // A small derived mark: the seed picks a ring colour, the state picks how loudly it shows.
    let mut hash: u32 = 2166136261;
    for byte in seed.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16777619);
    }
    let base = match (hash >> 24) % 6 {
        0 => theme.accent,
        1 => theme.accent_text,
        2 => theme.fg,
        3 => theme.muted,
        4 => theme.danger,
        _ => theme.accent,
    };
    let color = match state {
        State::Offline => theme.muted,
        State::Setup | State::Update => theme.danger,
        State::Ready => base,
    };
    let opacity = if selected { 1.0 } else { 0.7 };
    let inner = size * 0.42;
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .border_2()
        .border_color(color.alpha(opacity))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(inner))
                .rounded_full()
                .bg(color.alpha(if state == State::Ready { 0.55 } else { 0.35 }))
                .border_1()
                .border_color(color.alpha(opacity)),
        )
}

// ---------------------------------------------------------------------------
// The screen
// ---------------------------------------------------------------------------

/// The mini desk map's size, and the chip drawn beside the edge.
const MINI_W: f32 = 300.0;
const MINI_H: f32 = 80.0;
const MINI_CHIP: f32 = 48.0;
const MINI_GAP: f32 = 8.0;
const MINI_BAR: f32 = 3.0;

/// The device panel's "Where it sits" slot: a mini desk map, the side pills and the reach slider.
/// Unpaired devices get nothing (the panel only shows Pair… for them).
pub fn placement(
    state: &Entity<AppState>,
    fingerprint: &str,
    window: &Window,
    cx: &Context<Shell>,
) -> AnyElement {
    let theme = theme::current(window, cx);
    let s = state.read(cx);
    let screens = s.screens.clone();
    let alias = s
        .device
        .paired
        .iter()
        .find(|device| device.fingerprint == fingerprint)
        .map(|device| device.alias.clone());
    let Some(alias) = alias else {
        return div().into_any_element();
    };
    if screens.is_empty() {
        return div().into_any_element();
    }

    let portals = portals_now(state, cx);
    let portal = portals.get(fingerprint).copied();

    // Fit the screens into the map with room for the chip on the side it sits.
    let min_x = screens.iter().map(|screen| screen.x).fold(f64::INFINITY, f64::min);
    let min_y = screens.iter().map(|screen| screen.y).fold(f64::INFINITY, f64::min);
    let max_x = screens
        .iter()
        .map(|screen| screen.x + screen.w)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = screens
        .iter()
        .map(|screen| screen.y + screen.h)
        .fold(f64::NEG_INFINITY, f64::max);
    let span_x = (max_x - min_x).max(1.0);
    let span_y = (max_y - min_y).max(1.0);

    let horizontal = portal.is_some_and(|portal| vertical(portal.edge));
    let chip_space = MINI_CHIP + MINI_GAP;
    let avail_w = if horizontal { MINI_W - chip_space } else { MINI_W };
    let avail_h = if horizontal { MINI_H } else { MINI_H - chip_space };
    let scale = (f64::from(avail_w) / span_x).min(f64::from(avail_h) / span_y);

    let group_w = (span_x * scale) as f32 + if horizontal { chip_space } else { 0.0 };
    let group_h = (span_y * scale) as f32 + if horizontal { 0.0 } else { chip_space };
    let origin_x = (MINI_W - group_w) / 2.0
        + if portal.is_some_and(|portal| portal.edge == Edge::Left) {
            chip_space
        } else {
            0.0
        };
    let origin_y = (MINI_H - group_h) / 2.0
        + if portal.is_some_and(|portal| portal.edge == Edge::Top) {
            chip_space
        } else {
            0.0
        };
    let map_x = |x: f64| origin_x + (x - min_x) as f32 * scale as f32;
    let map_y = |y: f64| origin_y + (y - min_y) as f32 * scale as f32;

    let mut map = div()
        .relative()
        .flex_none()
        .w(px(MINI_W))
        .h(px(MINI_H));

    for (index, screen) in screens.iter().enumerate() {
        map = map.child(
            rect_at(Frame {
                x: map_x(screen.x),
                y: map_y(screen.y),
                w: (screen.w * scale) as f32,
                h: (screen.h * scale) as f32,
            })
            .rounded(px(8.))
            .bg(theme.wash(0.04))
            .border_1()
            .border_color(theme.line)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.))
            .text_color(theme.faint)
            .child((index + 1).to_string()),
        );
    }

    if let Some(portal) = portal {
        let monitor = portal.monitor;
        let v = vertical(portal.edge);
        let line = match portal.edge {
            Edge::Left => map_x(monitor.x),
            Edge::Right => map_x(monitor.x + monitor.w),
            Edge::Top => map_y(monitor.y),
            Edge::Bottom => map_y(monitor.y + monitor.h),
        };
        let along = if v {
            map_y(monitor.y + portal.start * monitor.h)
        } else {
            map_x(monitor.x + portal.start * monitor.w)
        };
        let length =
            ((portal.end - portal.start) * if v { monitor.h } else { monitor.w } * scale) as f32;
        let centre = along + length / 2.0;

        let bar = if v {
            Frame {
                x: line - MINI_BAR / 2.0,
                y: along,
                w: MINI_BAR,
                h: length,
            }
        } else {
            Frame {
                x: along,
                y: line - MINI_BAR / 2.0,
                w: length,
                h: MINI_BAR,
            }
        };
        let chip = match portal.edge {
            Edge::Left => Frame {
                x: line - MINI_GAP - MINI_CHIP,
                y: centre - MINI_CHIP / 2.0,
                w: MINI_CHIP,
                h: MINI_CHIP,
            },
            Edge::Right => Frame {
                x: line + MINI_GAP,
                y: centre - MINI_CHIP / 2.0,
                w: MINI_CHIP,
                h: MINI_CHIP,
            },
            Edge::Top => Frame {
                x: centre - MINI_CHIP / 2.0,
                y: line - MINI_GAP - MINI_CHIP,
                w: MINI_CHIP,
                h: MINI_CHIP,
            },
            Edge::Bottom => Frame {
                x: centre - MINI_CHIP / 2.0,
                y: line + MINI_GAP,
                w: MINI_CHIP,
                h: MINI_CHIP,
            },
        };

        map = map
            .child(rect_at(bar).rounded_full().bg(theme.accent))
            .child(
                rect_at(chip)
                    .rounded(px(10.))
                    .bg(theme.wash(0.04))
                    .border_1()
                    .border_color(theme.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(devices::mark(
                        fingerprint,
                        devices::Mood::Happy,
                        false,
                        30.0,
                        &theme,
                    )),
            );
    }

    let item = Item {
        fingerprint: fingerprint.to_string(),
        alias,
        aspect: 16.0 / 10.0,
        peer: None,
    };
    let mut sides = div().flex().flex_row().items_center().gap_2();
    for edge in EDGES {
        let entity = state.clone();
        let screens = screens.clone();
        let item = item.clone();
        sides = sides.child(edge_pill(
            edge as usize,
            edge_name(edge),
            portal.is_some_and(|portal| portal.edge == edge),
            &theme,
            cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                if portal.is_some_and(|portal| portal.edge == edge) {
                    return;
                }
                let portals = portals_now(&entity, cx);
                let taken = others(&portals, &item.fingerprint);
                match platform::fit(&screens, edge, &taken) {
                    Some(to) => put(&entity, item.clone(), to, portal, cx),
                    None => {
                        notice(Some(format!(
                            "No room left on the {} edge.",
                            edge_name(edge).to_lowercase()
                        )));
                        cx.notify();
                    }
                }
            }),
        ));
    }

    let mut column = div().flex().flex_col().gap_4().child(map).child(sides);

    if let Some(portal) = portal {
        let length = portal.end - portal.start;
        let entity = state.clone();
        let screens = screens.clone();
        let fingerprint = fingerprint.to_string();
        let size = Slider::new(
            ("placement-size", 0usize),
            "",
            ((length - MIN_LENGTH) / (1.0 - MIN_LENGTH)) as f32,
        )
        .value_text("")
        .on_change(move |value, _window, cx| {
            let portals = portals_now(&entity, cx);
            let Some(portal) = portals.get(&fingerprint).copied() else {
                return;
            };
            let length = MIN_LENGTH + f64::from(value) * (1.0 - MIN_LENGTH);
            let taken = others(&portals, &fingerprint);
            if let Some(to) = slot(
                &screens,
                portal.monitor,
                portal.edge,
                &taken,
                (portal.start + portal.end) / 2.0,
                length,
            ) {
                run_portal(&entity, fingerprint.clone(), Some(to), false, cx);
            }
        })
        .render(&theme);

        column = column.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child("Size"),
                )
                .child(div().flex_1().min_w_0().child(size)),
        );
    }

    column.into_any_element()
}

/// The panel's side picker: a full-radius pill, `fg` when selected and a quiet wash otherwise.
fn edge_pill(
    id: usize,
    label: &'static str,
    on: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let selected = theme.clone();
    let idle = theme.clone();
    let hover = theme.clone();
    div()
        .id(("placement-edge", id))
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .h(px(32.))
        .px(px(14.))
        .rounded_full()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(on, move |pill| {
            pill.bg(selected.fg).text_color(selected.ink)
        })
        .when(!on, move |pill| {
            pill.bg(idle.wash(0.06))
                .text_color(idle.muted)
                .hover(move |style| style.text_color(hover.fg))
        })
        .child(label)
        .on_click(on_click)
}

pub fn render(state: &Entity<AppState>, window: &Window, cx: &Context<Shell>) -> AnyElement {
    let theme = theme::current(window, cx);
    let s = state.read(cx);
    let screens = s.screens.clone();

    let mut body = div().flex().flex_col().gap_5().min_h_full();

    if screens.is_empty() {
        body = body.child(
            Section::new("The desk map")
                .subtitle(
                    "No screens were reported, so there is nothing to place a device beside yet.",
                )
                .render(&theme),
        );
    } else {
        body = body.child(map_screen(state, &screens, &theme, window, cx));
    }

    body = body.child(look_screen(state, &s.look, &theme, cx));

    body.into_any_element()
}

fn map_screen(
    state: &Entity<AppState>,
    screens: &[Rect],
    theme: &Theme,
    window: &Window,
    cx: &Context<Shell>,
) -> AnyElement {
    let s = state.read(cx);
    let portals = portals_now(state, cx);
    let live_peers = s.live_peers();
    let me = s.device.info.clone();

    let paired: Vec<Item> = s
        .device
        .paired
        .iter()
        .map(|device| Item {
            fingerprint: device.fingerprint.clone(),
            alias: device.alias.clone(),
            aspect: live_peers
                .iter()
                .find(|peer| peer.info.fingerprint == device.fingerprint)
                .map(|peer| peer.info.aspect_ratio)
                .filter(|aspect| aspect.is_finite() && *aspect > 0.0)
                .unwrap_or(16.0 / 10.0),
            peer: None,
        })
        .collect();

    let placed: Vec<Item> = paired
        .iter()
        .filter(|item| portals.contains_key(&item.fingerprint))
        .cloned()
        .collect();
    let mut waiting: Vec<Item> = paired
        .iter()
        .filter(|item| !portals.contains_key(&item.fingerprint))
        .cloned()
        .collect();
    waiting.extend(
        live_peers
            .iter()
            .filter(|peer| {
                peer.info.proto == me.proto
                    && s.device
                        .paired
                        .iter()
                        .all(|d| d.fingerprint != peer.info.fingerprint)
            })
            .map(|peer| Item {
                fingerprint: peer.info.fingerprint.clone(),
                alias: peer.info.alias.clone(),
                aspect: if peer.info.aspect_ratio.is_finite() && peer.info.aspect_ratio > 0.0 {
                    peer.info.aspect_ratio
                } else {
                    16.0 / 10.0
                },
                peer: Some((*peer).clone()),
            }),
    );

    let to_place: Vec<&Item> = paired
        .iter()
        .filter(|item| !portals.contains_key(&item.fingerprint))
        .collect();
    let selected = UI.with(|ui| ui.borrow().selected.clone());
    let guided = to_place
        .iter()
        .find(|item| selected.as_deref() == Some(item.fingerprint.as_str()))
        .or_else(|| to_place.first())
        .map(|item| (*item).clone());

    // Fit every screen into the map, with room around them for tiles.
    let min_x = screens
        .iter()
        .map(|screen| screen.x)
        .fold(f64::INFINITY, f64::min);
    let min_y = screens
        .iter()
        .map(|screen| screen.y)
        .fold(f64::INFINITY, f64::min);
    let max_x = screens
        .iter()
        .map(|screen| screen.x + screen.w)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = screens
        .iter()
        .map(|screen| screen.y + screen.h)
        .fold(f64::NEG_INFINITY, f64::max);
    let scale = (f64::from(MAP_W) / (max_x - min_x)).min(f64::from(MAP_H) / (max_y - min_y));
    let map_w = ((max_x - min_x) * scale) as f32 + 2.0 * PAD;
    let map_h = ((max_y - min_y) * scale) as f32 + 2.0 * PAD;
    let map_x = |x: f64| (((x - min_x) * scale) as f32) + PAD;
    let map_y = |y: f64| (((y - min_y) * scale) as f32) + PAD;

    let focus = focus_handle(window, cx);
    let map_bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));

    let mut map = div()
        .id("desk-map")
        .relative()
        .flex_none()
        .w(px(map_w))
        .h(px(map_h))
        .track_focus(&focus)
        .focusable()
        .child(
            canvas(
                {
                    let slot = map_bounds.clone();
                    move |bounds, _window, _cx| slot.set(Some(bounds))
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );

    for (index, screen) in screens.iter().enumerate() {
        map = map.child(
            rect_at(Frame {
                x: map_x(screen.x) + 3.0,
                y: map_y(screen.y) + 3.0,
                w: (screen.w * scale) as f32 - 6.0,
                h: (screen.h * scale) as f32 - 6.0,
            })
            .rounded(theme.node_radius())
            .bg(theme.wash(0.05))
            .border_1()
            .border_color(theme.line)
            .flex()
            .items_center()
            .justify_center()
            .font_family(fonts::DISPLAY)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(14.))
            .text_color(theme.faint)
            .child((index + 1).to_string()),
        );
    }

    for item in &placed {
        let portal = portals[&item.fingerprint];
        let view = layout(&portal, item.aspect, min_x, min_y, scale);
        let selected_now = selected.as_deref() == Some(item.fingerprint.as_str());
        let peer = live_peers
            .iter()
            .find(|peer| peer.info.fingerprint == item.fingerprint)
            .copied();
        let device_state = state_of(peer, true, &me);
        let reason = state_reason(
            device_state,
            &item.alias,
            peer.map_or("", |peer| peer.info.os.as_str()),
        );

        map = map.child(bar(view.bar, theme, selected_now));
        map = map.child(placed_tile(
            item,
            portal,
            view.tile,
            selected_now,
            device_state,
            reason,
            map_bounds.clone(),
            focus.clone(),
            theme,
            cx,
        ));
    }

    // The ghost under the pointer, or the place it will land.
    let drag = UI.with(|ui| ui.borrow().drag.clone());
    if let Some(drag) = drag.filter(|drag| drag.moved) {
        if let Some(portal) = drag.to {
            let view = layout(&portal, drag.item.aspect, min_x, min_y, scale);
            map = map.child(bar(view.bar, theme, true));
            map = map.child(
                rect_at(view.tile)
                    .rounded(theme.node_radius())
                    .border_1()
                    .border_dashed()
                    .border_color(theme.accent)
                    .bg(theme.accent.alpha(0.10))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(device_mark(
                        &drag.item.fingerprint,
                        32.0,
                        State::Ready,
                        true,
                        theme,
                    )),
            );
        } else {
            let size = 40.0;
            map = map.child(
                div()
                    .absolute()
                    .left(px(drag.at.0 - size / 2.0))
                    .top(px(drag.at.1 - size / 2.0))
                    .child(device_mark(
                        &drag.item.fingerprint,
                        size,
                        State::Ready,
                        true,
                        theme,
                    )),
            );
        }
    }

    // One focus target for the map; clicking a tile focuses it so the arrow keys work.
    map = map.on_key_down(cx.listener({
        let screens = screens.to_vec();
        let state = state.clone();
        move |_shell, event: &KeyDownEvent, _window, cx| {
            let fingerprint = match UI.with(|ui| ui.borrow().selected.clone()) {
                Some(fingerprint) => fingerprint,
                None => return,
            };
            let portals = portals_now(&state, cx);
            let Some(portal) = portals.get(&fingerprint).copied() else {
                return;
            };
            let key = event.keystroke.key.as_str();
            match key {
                "up" | "left" | "down" | "right" => {
                    let direction = if key == "up" || key == "left" {
                        -1.0
                    } else {
                        1.0
                    };
                    let step = if event.keystroke.modifiers.shift {
                        0.05
                    } else {
                        0.01
                    };
                    let centre = (portal.start + portal.end) / 2.0 + direction * step;
                    let taken = others(&portals, &fingerprint);
                    if let Some(to) = slot(
                        &screens,
                        portal.monitor,
                        portal.edge,
                        &taken,
                        centre,
                        portal.end - portal.start,
                    ) {
                        run_portal(&state, fingerprint, Some(to), false, cx);
                    }
                }
                "delete" | "backspace" => run_portal(&state, fingerprint, None, true, cx),
                _ => {}
            }
        }
    }));

    let mut tray = div()
        .id("desk-tray")
        .mt_4()
        .p_4()
        .rounded(theme.node_radius())
        .border_1()
        .border_dashed()
        .border_color(theme.line)
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.muted)
                .child(if waiting.is_empty() {
                    "Nothing is waiting. Drag a device here to take it off your screens."
                } else {
                    "Not placed yet: pick a side above, click one, or drag it beside a screen."
                }),
        );

    if !waiting.is_empty() {
        let mut row = div().flex().flex_row().flex_wrap().gap_2();
        for item in &waiting {
            row = row.child(waiting_tile(
                item.clone(),
                map_bounds.clone(),
                focus.clone(),
                theme,
                cx,
            ));
        }
        tray = tray.child(row);
    }

    // A drop in the tray takes a placed device off; a click places it on the first free side.
    tray = tray.on_mouse_up(
        MouseButton::Left,
        cx.listener({
            let state = state.clone();
            let screens = screens.to_vec();
            move |_shell, _event: &MouseUpEvent, _window, cx| {
                let drag = UI.with(|ui| ui.borrow_mut().drag.take());
                let Some(drag) = drag else { return };
                if drag.moved {
                    if drag.from.is_some() {
                        run_portal(&state, drag.item.fingerprint, None, true, cx);
                    }
                } else if drag.from_tray {
                    let portals = portals_now(&state, cx);
                    match first_fit(&screens, &portals, &drag.item.fingerprint) {
                        Some(to) => put(&state, drag.item, to, None, cx),
                        None => {
                            notice(Some("Every edge is taken: take a device off first.".into()));
                            cx.notify();
                        }
                    }
                }
            }
        }),
    );

    // The selected device's side, length and removal, plus the status line.
    let mut controls = div().flex().flex_col().gap_3().pt_2();
    if let Some(fingerprint) = selected
        .clone()
        .filter(|fingerprint| portals.contains_key(fingerprint))
    {
        let portal = portals[&fingerprint];
        let alias = placed
            .iter()
            .find(|item| item.fingerprint == fingerprint)
            .map(|item| item.alias.clone())
            .unwrap_or_else(|| fingerprint.clone());
        let mut sides = div().flex().flex_row().flex_wrap().gap_1p5();
        for edge in EDGES {
            let state = state.clone();
            let screens = screens.to_vec();
            let fingerprint = fingerprint.clone();
            sides = sides.child(chip(
                ("edge", edge as usize),
                edge_name(edge),
                portal.edge == edge,
                theme,
                cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                    if portal.edge == edge {
                        return;
                    }
                    let portals = portals_now(&state, cx);
                    let taken = others(&portals, &fingerprint);
                    match platform::fit(&screens, edge, &taken) {
                        Some(to) => run_portal(&state, fingerprint.clone(), Some(to), true, cx),
                        None => {
                            notice(Some(format!(
                                "No room left on the {} edge.",
                                edge_name(edge).to_lowercase()
                            )));
                            cx.notify();
                        }
                    }
                }),
            ));
        }
        sides = sides.child(chip(
            ("edge", 9),
            "Take off",
            false,
            theme,
            cx.listener({
                let state = state.clone();
                let fingerprint = fingerprint.clone();
                move |_shell, _: &ClickEvent, _window, cx| {
                    run_portal(&state, fingerprint.clone(), None, true, cx)
                }
            }),
        ));

        let length = portal.end - portal.start;
        let size_slider = {
            let state = state.clone();
            let screens = screens.to_vec();
            let fingerprint = fingerprint.clone();
            Slider::new(
                ("edge-length", 0usize),
                "Size",
                ((length - MIN_LENGTH) / (1.0 - MIN_LENGTH)) as f32,
            )
            .value_text(format!("{:.0}%", length * 100.0))
            .on_change(move |value, _window, cx| {
                let portals = portals_now(&state, cx);
                let Some(portal) = portals.get(&fingerprint).copied() else {
                    return;
                };
                let length = MIN_LENGTH + f64::from(value) * (1.0 - MIN_LENGTH);
                let taken = others(&portals, &fingerprint);
                if let Some(to) = slot(
                    &screens,
                    portal.monitor,
                    portal.edge,
                    &taken,
                    (portal.start + portal.end) / 2.0,
                    length,
                ) {
                    run_portal(&state, fingerprint.clone(), Some(to), false, cx);
                }
            })
            .render(theme)
        };

        controls = controls
            .child(field(format!("{alias} on"), sides, theme))
            .child(size_slider);
    }

    controls = controls.child(
        div()
            .min_h(px(20.))
            .text_size(px(13.))
            .text_color(theme.muted)
            .child(UI.with(|ui| ui.borrow().notice.clone()).unwrap_or_default()),
    );

    let has_guided = guided.is_some();
    let mut guided_card = div().flex().flex_col().gap_3();
    if let Some(item) = guided {
        let remaining = to_place.len().saturating_sub(1);
        let mut buttons = div().flex().flex_row().flex_wrap().gap_2();
        for edge in EDGES {
            let state = state.clone();
            let screens = screens.to_vec();
            let item = item.clone();
            buttons = buttons.child(chip(
                ("guided", edge as usize),
                edge_name(edge),
                false,
                theme,
                cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                    let portals = portals_now(&state, cx);
                    let taken = others(&portals, &item.fingerprint);
                    match platform::fit(&screens, edge, &taken) {
                        Some(to) => put(&state, item.clone(), to, None, cx),
                        None => {
                            notice(Some(format!(
                                "No room left on the {} edge.",
                                edge_name(edge).to_lowercase()
                            )));
                            cx.notify();
                        }
                    }
                }),
            ));
        }
        guided_card = guided_card
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.accent_text)
                    .child("PAIRED · PLACE IT"),
            )
            .child(
                div()
                    .font_family(fonts::DISPLAY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .text_color(theme.fg)
                    .child(format!("Where does {} sit?", item.alias)),
            )
            .child(
                div()
                    .max_w(px(560.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(theme.muted)
                    .child(if remaining > 0 {
                        format!("Pick the side of your screen it sits beside. Its edge light appears there, and the other computer puts this one on the matching side. {remaining} more to place after this one.")
                    } else {
                        "Pick the side of your screen it sits beside. Its edge light appears there, and the other computer puts this one on the matching side.".to_string()
                    }),
            )
            .child(buttons)
            .child(div().text_size(px(11.)).text_color(theme.faint).child("Or drag it to an edge on the map below."));
    }

    let mut section = Section::new("Where your devices sit").subtitle(
        "Drag a device beside the edge it sits on at your desk. The other computer puts this one on its matching edge; drag in a nearby device that is not paired yet to pair it first.",
    );
    if has_guided {
        section = section.child(
            guided_card
                .p_4()
                .rounded(theme.node_radius())
                .bg(theme.wash(0.04))
                .border_1()
                .border_color(theme.line),
        );
    }
    section = section
        .child(div().w_full().flex().justify_center().child(map))
        .child(tray)
        .child(controls);

    // A drag is followed on the whole page, so it keeps updating over the tray and
    // between tiles; a release outside the page cancels it instead of sticking.
    let page = div()
        .w_full()
        .min_h_full()
        .child(section.render(theme))
        .on_mouse_move(cx.listener({
            let state = state.clone();
            let screens = screens.to_vec();
            let map_bounds = map_bounds.clone();
            move |_shell, event: &MouseMoveEvent, _window, cx| {
                let Some(mut drag) = UI.with(|ui| ui.borrow().drag.clone()) else {
                    return;
                };
                let Some(bounds) = map_bounds.get() else {
                    return;
                };
                let at = (
                    (event.position.x - bounds.left()).as_f32(),
                    (event.position.y - bounds.top()).as_f32(),
                );
                if !drag.moved && (at.0 - drag.origin.0).hypot(at.1 - drag.origin.1) < 5.0 {
                    return;
                }
                let portals = portals_now(&state, cx);
                let to = snap(
                    &screens,
                    &portals,
                    &drag.item.fingerprint,
                    at.0,
                    at.1,
                    min_x,
                    min_y,
                    scale,
                    drag.length,
                );
                drag.at = at;
                drag.moved = true;
                drag.to = to;
                UI.with(|ui| ui.borrow_mut().drag = Some(drag));
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener({
                let state = state.clone();
                move |_shell, _event: &MouseUpEvent, _window, cx| {
                    let Some(drag) = UI.with(|ui| ui.borrow_mut().drag.take()) else {
                        return;
                    };
                    if !drag.moved {
                        UI.with(|ui| {
                            ui.borrow_mut().selected = Some(drag.item.fingerprint.clone())
                        });
                    } else if let Some(to) = drag.to {
                        put(&state, drag.item, to, drag.from, cx);
                    }
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|_shell, _: &MouseUpEvent, _window, cx| {
                if UI.with(|ui| ui.borrow_mut().drag.take()).is_some() {
                    cx.notify();
                }
            }),
        );

    page.into_any_element()
}

fn bar(position: Frame, theme: &Theme, selected: bool) -> Div {
    let color = theme.accent;
    let mut bar = rect_at(position).rounded_full().bg(color);
    if selected {
        bar = bar.shadow(vec![
            BoxShadow::new(px(0.), px(0.), color.alpha(0.7).into()).blur_radius(px(10.)),
            BoxShadow::new(px(0.), px(0.), color.alpha(0.3).into()).blur_radius(px(26.)),
        ]);
    } else {
        bar = bar.opacity(0.5);
    }
    bar
}

#[allow(clippy::too_many_arguments)]
fn placed_tile(
    item: &Item,
    portal: Portal,
    tile: Frame,
    selected: bool,
    state: State,
    reason: Option<String>,
    map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus: FocusHandle,
    theme: &Theme,
    cx: &Context<Shell>,
) -> impl IntoElement {
    let mark_size = (tile.w.min(tile.h) * 0.55).clamp(16.0, 40.0);
    let show_alias = tile.h > 54.0 && tile.w > 48.0;
    let show_state = state != State::Ready && tile.h > 84.0 && tile.w > 48.0;
    let dot_at = (tile.w - 14.0, 6.0);

    let item = item.clone();
    let theme_for_events = theme.clone();
    rect_at(tile)
        .id(ElementId::Name(
            format!("device-tile-{}", item.fingerprint).into(),
        ))
        .role(Role::Button)
        .aria_label(match &reason {
            Some(reason) => format!(
                "{}. {reason} Arrow keys slide it, Delete takes it off.",
                item.alias
            ),
            None => format!(
                "{}, beside the map. Arrow keys slide it, Delete takes it off.",
                item.alias
            ),
        })
        .cursor(CursorStyle::OpenHand)
        .rounded(theme.node_radius())
        .bg(theme.wash(if selected { 0.07 } else { 0.04 }))
        .border_1()
        .border_color(if selected { theme.accent } else { theme.line })
        .hover({
            let theme = theme_for_events.clone();
            move |style| style.bg(theme.wash(0.07))
        })
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .overflow_hidden()
        .child(device_mark(
            &item.fingerprint,
            mark_size,
            state,
            selected,
            theme,
        ))
        .when(show_alias, |tile| {
            tile.child(
                div()
                    .w_full()
                    .px_1()
                    .truncate()
                    .text_center()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.fg)
                    .child(item.alias.clone()),
            )
        })
        .when(show_state, |tile| {
            tile.child(
                div()
                    .w_full()
                    .px_1()
                    .truncate()
                    .text_center()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if state == State::Offline {
                        theme.muted
                    } else {
                        theme.danger
                    })
                    .child(state_label(state)),
            )
        })
        .when(state != State::Ready, |tile| {
            tile.child(peer_dot(dot_at, state, theme))
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let item = item.clone();
                let from = Some(portal);
                let map_bounds = map_bounds.clone();
                let focus = focus.clone();
                move |_shell, event: &MouseDownEvent, window, cx| {
                    let at = map_bounds.get().map_or((0.0, 0.0), |bounds| {
                        (
                            (event.position.x - bounds.left()).as_f32(),
                            (event.position.y - bounds.top()).as_f32(),
                        )
                    });
                    UI.with(|ui| {
                        let mut ui = ui.borrow_mut();
                        let from =
                            from.or_else(|| ui.pending.get(&item.fingerprint).copied().flatten());
                        ui.drag = Some(Drag {
                            item: item.clone(),
                            from,
                            length: from.map_or(0.3, |portal| portal.end - portal.start),
                            origin: at,
                            at,
                            to: from,
                            moved: false,
                            from_tray: false,
                        });
                    });
                    window.focus(&focus, cx);
                    cx.notify();
                }
            }),
        )
}

fn waiting_tile(
    item: Item,
    map_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    focus: FocusHandle,
    theme: &Theme,
    cx: &Context<Shell>,
) -> impl IntoElement {
    let has_peer = item.peer.is_some();
    let alias = item.alias.clone();
    let theme_for_hover = theme.clone();
    div()
        .id(ElementId::Name(
            format!("waiting-{}", item.fingerprint).into(),
        ))
        .role(Role::Button)
        .aria_label(if has_peer {
            format!("{alias}, not paired. Pair it and place it beside your screens.")
        } else {
            format!("{alias}. Place it beside your screens.")
        })
        .w(px(112.))
        .p_2()
        .rounded(theme.node_radius())
        .cursor(CursorStyle::OpenHand)
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .hover(move |style| style.bg(theme_for_hover.wash(0.05)))
        .child(device_mark(
            &item.fingerprint,
            40.0,
            State::Ready,
            false,
            theme,
        ))
        .child(
            div()
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.fg)
                .child(alias),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(theme.faint)
                .child(if has_peer {
                    "Drag to pair"
                } else {
                    "Needs a side"
                }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let item = item.clone();
                let map_bounds = map_bounds.clone();
                let focus = focus.clone();
                move |_shell, event: &MouseDownEvent, window, cx| {
                    let at = map_bounds.get().map_or((0.0, 0.0), |bounds| {
                        (
                            (event.position.x - bounds.left()).as_f32(),
                            (event.position.y - bounds.top()).as_f32(),
                        )
                    });
                    UI.with(|ui| {
                        ui.borrow_mut().drag = Some(Drag {
                            item: item.clone(),
                            from: None,
                            length: 0.3,
                            origin: at,
                            at,
                            to: None,
                            moved: false,
                            from_tray: true,
                        });
                    });
                    window.focus(&focus, cx);
                    cx.notify();
                }
            }),
        )
}

fn focus_handle(window: &Window, cx: &App) -> FocusHandle {
    let id = window.window_handle().window_id().as_u64();
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        match &ui.focus {
            Some((stored, handle)) if *stored == id => handle.clone(),
            _ => {
                let handle = cx.focus_handle();
                ui.focus = Some((id, handle.clone()));
                handle
            }
        }
    })
}

// ---------------------------------------------------------------------------
// Look and accent controls (the same settings the React Calibrate screen carried)
// ---------------------------------------------------------------------------

fn look_screen(
    state: &Entity<AppState>,
    look: &Look,
    theme: &Theme,
    cx: &Context<Shell>,
) -> AnyElement {
    let mut swatches = div().flex().flex_row().items_center().gap_2();
    for color in LookColor::ALL {
        let entity = state.clone();
        let active = color == look.color;
        swatches = swatches.child(
            div()
                .id(ElementId::Name(format!("accent-{color:?}").into()))
                .role(Role::Button)
                .aria_label(format!("{color:?} accent"))
                .size(px(26.))
                .rounded_full()
                .bg(rgba_from_hex(color.hex()))
                .cursor_pointer()
                .when(active, |dot| dot.border_2().border_color(theme.fg))
                .hover(|style| style.opacity(0.85))
                .on_click(cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                    entity.update(cx, |state, cx| {
                        let look = Look {
                            color,
                            ..state.look
                        };
                        state.set_look(look);
                        theme::set_accent(cx, rgba_from_hex(color.hex()));
                        cx.notify();
                    });
                })),
        );
    }

    let opacity = {
        let entity = state.clone();
        move |value: f32, _window: &mut Window, cx: &mut App| {
            entity.update(cx, |state, cx| {
                let look = Look {
                    opacity: 0.1 + value * 0.9,
                    ..state.look
                };
                state.set_look(look);
                cx.notify();
            });
        }
    };
    let width = {
        let entity = state.clone();
        move |value: f32, _window: &mut Window, cx: &mut App| {
            entity.update(cx, |state, cx| {
                let look = Look {
                    width: 0.5 + value * 1.5,
                    ..state.look
                };
                state.set_look(look);
                cx.notify();
            });
        }
    };

    let mut visible = div().flex().flex_row().gap_1p5();
    for (label, hidden) in [("Always", false), ("When near", true)] {
        let entity = state.clone();
        visible = visible.child(chip(
            ("visible", usize::from(hidden)),
            label,
            look.auto_hide == hidden,
            theme,
            cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                entity.update(cx, |state, cx| {
                    let look = Look {
                        auto_hide: hidden,
                        ..state.look
                    };
                    state.set_look(look);
                    cx.notify();
                });
            }),
        ));
    }

    let mut motion = div().flex().flex_row().gap_1p5();
    for (label, value) in [
        ("Ripple", Motion::Ripple),
        ("Pulse", Motion::Pulse),
        ("Calm", Motion::Calm),
    ] {
        let entity = state.clone();
        motion = motion.child(chip(
            ("motion", value as usize),
            label,
            look.motion == value,
            theme,
            cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                entity.update(cx, |state, cx| {
                    let look = Look {
                        motion: value,
                        ..state.look
                    };
                    state.set_look(look);
                    cx.notify();
                });
            }),
        ));
    }

    let body =
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(field("Accent", swatches, theme))
            .child(
                Slider::new(
                    ("opacity", 0usize),
                    "Opacity",
                    ((look.opacity - 0.1) / 0.9).clamp(0.0, 1.0),
                )
                .value_text(format!("{:.0}%", look.opacity * 100.0))
                .on_change(opacity)
                .render(theme),
            )
            .child(
                Slider::new(
                    ("thickness", 0usize),
                    "Thickness",
                    ((look.width - 0.5) / 1.5).clamp(0.0, 1.0),
                )
                .value_text(format!("{:.1}×", look.width))
                .on_change(width)
                .render(theme),
            )
            .child(field("Visible", visible, theme))
            .child(field("Motion", motion, theme))
            .child(div().text_size(px(11.)).text_color(theme.faint).child(
                "Saved with the rest of settings.json, so the edge glow survives a restart.",
            ));

    Section::new("Edge light and accent")
        .subtitle(
            "The colour, strength and movement of the light on the edge leading to each device.",
        )
        .child(body)
        .render(theme)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{State, slot, state_of};
    use tenkai_core::{
        kvm,
        network::discovery::Peer,
        platform::{self, Edge, Rect},
    };

    fn screen(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn a_side_slot_stays_between_the_corner_keep_outs() {
        let screens = [screen(0.0, 0.0, 1920.0, 1080.0)];
        let first =
            slot(&screens, screens[0], Edge::Right, &[], 0.5, 0.2).expect("room on the right edge");
        assert!((first.start - 0.4).abs() < 1e-9);
        assert!((first.end - 0.6).abs() < 1e-9);

        // A later placement avoids the first one's stretch.
        let second = slot(&screens, screens[0], Edge::Right, &[first], 0.5, 0.2)
            .expect("room left beside it");
        assert!(second.end <= first.start + 1e-9 || second.start >= first.end - 1e-9);
        assert!(
            second.start >= 150.0 / 1080.0 - 1e-9,
            "the caption-button corner stays free"
        );
    }

    #[test]
    fn two_monitors_use_the_free_screen_for_a_side() {
        let screens = [
            screen(0.0, 0.0, 1920.0, 1080.0),
            screen(1920.0, 0.0, 2560.0, 1440.0),
        ];
        let right = platform::fit(&screens, Edge::Right, &[])
            .expect("the second screen has a free right edge");
        assert_eq!(
            right.monitor, screens[1],
            "the first screen's right edge touches the second one"
        );
        assert!(right.start >= 150.0 / 1440.0 - 1e-9);
        assert!(right.end <= 1.0 - 150.0 / 1440.0 + 1e-9);

        let left = platform::fit(&screens, Edge::Left, &[])
            .expect("the first screen has a free left edge");
        assert_eq!(left.monitor, screens[0]);
    }

    #[test]
    fn ready_setup_offline_and_update_states_match_the_pairing_badges() {
        use tenkai_core::network::discovery::{DeviceInfo, DeviceType};

        let me = DeviceInfo {
            alias: "here".into(),
            device_type: DeviceType::Desktop,
            os: "macos".into(),
            fingerprint: "me".into(),
            aspect_ratio: 1.6,
            telemetry_port: 1,
            transfer_port: 2,
            kvm_port: 3,
            proto: kvm::PROTOCOL,
            mac: None,
            controllable: true,
            text: true,
        };
        let mut peer = Peer {
            info: me.clone(),
            addr: "127.0.0.1".parse().unwrap(),
            seen: std::time::Instant::now(),
        };

        assert_eq!(state_of(None, true, &me), State::Offline);
        assert_eq!(state_of(Some(&peer), true, &me), State::Ready);
        peer.info.proto = me.proto + 1;
        assert_eq!(state_of(Some(&peer), true, &me), State::Update);
        peer.info.proto = me.proto;
        peer.info.controllable = false;
        assert_eq!(state_of(Some(&peer), true, &me), State::Setup);
        assert_eq!(
            state_of(Some(&peer), false, &me),
            State::Ready,
            "setup only matters once paired"
        );
    }
}
