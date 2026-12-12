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

use std::{cell::RefCell, collections::HashMap};

use gpui::prelude::*;
use gpui::*;
use tenkai_core::{
    kvm,
    network::discovery::Peer,
    platform::{self, Edge, Portal, Rect},
};

use super::{Shell, devices};
use crate::state::AppState;
use tenkai_app::{
    theme::{self, Theme},
    ui::Slider,
};

const MIN_LENGTH: f64 = 0.05;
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

/// The free stretch of `edge` nearest `centre` a portal can use: not under another portal, not
/// against a neighbouring screen, and past the 150 px corner keep-outs.
fn free_span(
    screens: &[Rect],
    monitor: Rect,
    edge: Edge,
    taken: &[Portal],
    centre: f64,
) -> Option<(f64, f64)> {
    let distance = |(a, b): (f64, f64)| {
        if centre < a {
            a - centre
        } else if centre > b {
            centre - b
        } else {
            0.0
        }
    };
    platform::free_spans(screens, monitor, edge, taken)
        .into_iter()
        .filter(|(a, b)| b - a >= MIN_LENGTH)
        .min_by(|x, y| distance(*x).total_cmp(&distance(*y)))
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
    let (a, b) = free_span(screens, monitor, edge, taken, centre)?;
    let len = length.max(MIN_LENGTH).min(b - a);
    // `b - len` can round a hair below `a` when len is the whole span; `clamp` would then panic,
    // which is how a full-size drag crashed Tenkai on 1080p/1440p/4K Windows screens.
    let last = (b - len).max(a);
    let start = (centre - len / 2.0).max(a).min(last);
    Some(Portal {
        edge,
        monitor,
        start,
        end: start + len,
        reach: 120.0,
    })
}

/// The size slider's range for a portal: the smallest portal `MIN_LENGTH` and the whole free
/// stretch nearest it. Normalising to the free stretch (rather than the whole edge) is what lets
/// the handle reach the end and stay under the pointer once the portal is full.
fn size_range(screens: &[Rect], portal: Portal, taken: &[Portal]) -> (f64, f64) {
    let current = (portal.end - portal.start).max(MIN_LENGTH);
    let centre = (portal.start + portal.end) / 2.0;
    let max = free_span(screens, portal.monitor, portal.edge, taken, centre)
        .map_or(current, |(a, b)| b - a)
        .max(current);
    (MIN_LENGTH, max)
}

/// Slider position (`0..1`) for `length` in `(min, max)`.
fn size_value(length: f64, (min, max): (f64, f64)) -> f32 {
    if max <= min + 1e-9 {
        return 1.0;
    }
    ((length - min) / (max - min)).clamp(0.0, 1.0) as f32
}

/// A slider position (`0..1`) back to a portal length. `1.0` snaps to the whole free stretch.
fn size_length(value: f32, (min, max): (f64, f64)) -> f64 {
    let value = f64::from(value.clamp(0.0, 1.0));
    if value >= 0.98 {
        return max;
    }
    min + value * (max - min)
}

#[derive(Clone, Copy)]
struct Frame {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

// ---------------------------------------------------------------------------
// UI-local state: these views are plain functions, so a drag belongs to the screen
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Item {
    fingerprint: String,
    alias: String,
    peer: Option<Peer>,
}

#[derive(Default)]
struct Ui {
    selected: Option<String>,
    notice: Option<String>,
    /// A placement that has been sent to Core but is not in the snapshot yet.
    pending: HashMap<String, Option<Portal>>,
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

fn rect_at(position: Frame) -> Div {
    div()
        .absolute()
        .left(px(position.x))
        .top(px(position.y))
        .w(px(position.w))
        .h(px(position.h))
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
    let span_x = (max_x - min_x).max(1.0);
    let span_y = (max_y - min_y).max(1.0);

    let horizontal = portal.is_some_and(|portal| vertical(portal.edge));
    let chip_space = MINI_CHIP + MINI_GAP;
    let avail_w = if horizontal {
        MINI_W - chip_space
    } else {
        MINI_W
    };
    let avail_h = if horizontal {
        MINI_H
    } else {
        MINI_H - chip_space
    };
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

    let mut map = div().relative().flex_none().w(px(MINI_W)).h(px(MINI_H));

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
        let taken = others(&portals, fingerprint);
        let range = size_range(&screens, portal, &taken);
        let value = size_value(length, range);
        let entity = state.clone();
        let screens = screens.clone();
        let fingerprint = fingerprint.to_string();
        // the end of the slider is the whole free stretch, not the whole edge: at 100% the portal
        // fills it corner to corner and the handle sits under the pointer instead of jumping back
        let shown = if value >= 0.98 {
            "Full".to_string()
        } else {
            format!("{:.0}%", length * 100.0)
        };
        let size = Slider::new(("placement-size", 0usize), "Size", value)
            .value_text(shown)
            .on_change(move |value, _window, cx| {
                let portals = portals_now(&entity, cx);
                let Some(portal) = portals.get(&fingerprint).copied() else {
                    return;
                };
                let taken = others(&portals, &fingerprint);
                let length = size_length(value, size_range(&screens, portal, &taken));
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

        column = column.child(size);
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

#[cfg(test)]
mod tests {
    use super::{size_length, size_range, size_value, slot};
    use tenkai_core::platform::{self, Edge, Portal, Rect};

    fn screen(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn portal(start: f64, end: f64) -> Portal {
        Portal {
            edge: Edge::Right,
            monitor: screen(0.0, 0.0, 1920.0, 1080.0),
            start,
            end,
            reach: 120.0,
        }
    }

    #[test]
    fn dragging_to_full_fills_a_1080p_edge_without_panicking() {
        let screens = [screen(0.0, 0.0, 1920.0, 1080.0)];
        let full =
            slot(&screens, screens[0], Edge::Right, &[], 0.5, 1.0).expect("a free right edge");
        let c = 150.0 / 1080.0;
        assert!((full.start - c).abs() < 1e-12);
        assert!((full.end - (1.0 - c)).abs() < 1e-12);

        // the slider's whole range is the free stretch, so 1.0 is exactly full even though the
        // old mapping stored a fraction of the whole edge
        let range = size_range(&screens, full, &[]);
        assert!((size_value(full.end - full.start, range) - 1.0).abs() < 1e-6);
        assert!((size_length(1.0, range) - (full.end - full.start)).abs() < 1e-12);
        assert_eq!(
            size_length(0.99, range),
            range.1,
            "close to the end snaps full"
        );
        assert!(size_length(0.9, range) < range.1);
    }

    #[test]
    fn a_short_portal_maps_to_the_start_of_the_slider() {
        let screens = [screen(0.0, 0.0, 1920.0, 1080.0)];
        let p = portal(0.4, 0.45);
        let range = size_range(&screens, p, &[]);
        assert_eq!(size_value(0.05, range), 0.0);
        assert_eq!(size_length(0.0, range), 0.05);
        let half = size_value(0.5, range);
        assert!((size_length(half, range) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_full_portal_never_overlaps_another() {
        let screens = [screen(0.0, 0.0, 1920.0, 1080.0)];
        let other = portal(0.2, 0.4);
        let range = size_range(&screens, portal(0.5, 0.6), &[other]);
        let p = slot(
            &screens,
            screens[0],
            Edge::Right,
            &[other],
            0.55,
            size_length(1.0, range),
        )
        .expect("the rest of the edge is free");
        assert!(p.start >= 0.4 - 1e-9 || p.end <= 0.2 + 1e-9);
        assert!(p.start >= 150.0 / 1080.0 - 1e-9);
        assert!(p.end <= 1.0 - 150.0 / 1080.0 + 1e-9);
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
}
