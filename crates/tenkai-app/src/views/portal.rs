//! The portal: one transparent overlay window per doorway on a screen edge.
//!
//! The window itself is created by `windows::overlay` only when Core places a portal (or a session
//! starts and the band is needed). This view draws the accent glow, the transfer pulse and the
//! blocked-reason pill, and receives files dragged onto the edge.
//!
//! The React version painted a canvas at 60 fps with a bulging line and a blurred glow. GPUI has
//! no canvas shadows, so the glow is the same line stroked at several widths and alpha values; the
//! hot spot is a short, near-white stroke and a soft round bloom. GPUI also cannot rotate text, so
//! the reason pill stays horizontal beside the band instead of running along a side edge.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::*;
use tenkai_core::{
    network::{
        discovery::STALE,
        telemetry::{self, PacketType, PayloadKind, SpatialPacket},
        transfer,
    },
    platform::Edge,
    settings::{Look, Motion},
};

use tenkai_app::{fonts, theme::Theme, ui::Section};

use super::Shell;
use crate::{
    state::{AppState, Route, TransferState},
    windows::overlay::{PILL_DEPTH, PILL_REACH},
};

const BASE_DEPTH: f32 = 3.0;
/// A ripple lives this long; its wave front then leaves the edge (seconds).
const RIPPLE_LIFE: f32 = 1.6;
/// Transfer progress fades out this long after the last file finished (milliseconds).
const XFER_FADE: f32 = 900.0;
/// The pill is a fixed width so its wrap and the clamp on its position agree.
const PILL_W: f32 = 248.0;
const PILL_APPROX_H: f32 = 54.0;

/// The Portal page in the main window: the doorway list and the glow's settings in one place.
pub fn render(state: &Entity<AppState>, theme: &Theme, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let mut list = div().flex().flex_col().gap_2();

    let mut portals: Vec<(&String, tenkai_core::platform::Portal)> =
        s.device.portals.iter().map(|(fp, p)| (fp, *p)).collect();
    portals.sort_by(|a, b| a.0.cmp(b.0));
    if portals.is_empty() {
        list = list.child(div().text_size(px(13.)).text_color(theme.muted).child(
            "No doorway yet. Pair a device, then drag it to an edge of this computer's screen in Calibrate.",
        ));
    }
    for (fp, portal) in &portals {
        let alias = s
            .device
            .paired
            .iter()
            .find(|d| &d.fingerprint == *fp)
            .map_or_else(|| "A paired device".to_string(), |d| d.alias.clone());
        let health = doorway_health(s, Some(fp.as_str()));
        let status_color = match health.state {
            HealthState::Ready | HealthState::Offline => theme.muted,
            HealthState::Setup | HealthState::Update => theme.danger,
        };
        list =
            list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .rounded(px(12.))
                    .bg(theme.wash(0.04))
                    .px_3()
                    .py_2()
                    .child(div().size(px(8.)).rounded_full().bg(theme.accent))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(fonts::BODY)
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.fg)
                                    .child(alias),
                            )
                            .child(div().text_size(px(11.5)).text_color(theme.muted).child(
                                format!(
                                    "{:?} edge · reaches {:.0} px into the screen",
                                    portal.edge, portal.reach
                                ),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(status_color)
                            .child(health.label),
                    ),
            );
    }

    let doors = Section::new("Doorways")
        .subtitle("One glow per paired device that has a place on a screen edge.")
        .child(list)
        .child(calibrate_link(state, theme, cx))
        .render(theme);

    let glow = Section::new("Edge glow")
        .subtitle(s.look_line())
        .child(div().text_size(px(12.5)).text_color(theme.muted).child(
            "The glow follows the pointer, with its brighter core where the cursor is nearest the edge. A file drag lights the doorway and can be let go on it; a transfer draws its progress along the same edge.",
        ))
        .child(div().text_size(px(11.5)).text_color(theme.faint).child(
            "Motion, opacity and thickness are edited with the rest of the look in Calibrate. Auto-hide keeps the edge dark until the pointer comes near.",
        ))
        .render(theme);

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(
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
                                .text_size(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.fg)
                                .child("Portal"),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(theme.wash(0.06))
                                .text_size(px(11.))
                                .text_color(theme.muted)
                                .child(Route::Portal.piece()),
                        ),
                )
                .child(div().text_size(px(13.)).text_color(theme.muted).child(
                    "The glow on each screen edge, the reason a doorway is blocked, and the pulse of files in flight.",
                )),
        )
        .child(doors)
        .child(glow)
        .into_any_element()
}

fn calibrate_link(
    state: &Entity<AppState>,
    theme: &Theme,
    cx: &Context<Shell>,
) -> impl IntoElement {
    let entity = state.clone();
    let hover = theme.wash(0.12);
    div()
        .id("portal-calibrate")
        .px_3()
        .py_1p5()
        .rounded(px(9.))
        .bg(theme.wash(0.06))
        .text_size(px(12.5))
        .text_color(theme.fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child("Arrange them in Calibrate")
        .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
            entity.update(cx, |state, cx| {
                state.go(Route::Calibrate);
                cx.notify();
            });
        }))
}

// ---------------------------------------------------------------------------------------------
// Overlay window view
// ---------------------------------------------------------------------------------------------

/// One doorway's state as the glow shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HealthState {
    Ready,
    Setup,
    Offline,
    Update,
}

struct Health {
    state: HealthState,
    label: &'static str,
    reason: Option<String>,
}

/// Whether the doorway's device can be driven right now; the same rule behind Home's badge and
/// Calibrate's note (`deviceState`/`stateReason` in the React Pairing helper).
fn doorway_health(state: &AppState, fp: Option<&str>) -> Health {
    let Some(fp) = fp else {
        // the band is the way back to whoever drives this computer: always open
        return Health {
            state: HealthState::Ready,
            label: "Open",
            reason: None,
        };
    };
    let me = &state.device.info;
    let peer = state.peers.get(fp).filter(|p| p.seen.elapsed() < STALE);
    let alias = peer
        .map(|p| p.info.alias.clone())
        .or_else(|| {
            state
                .device
                .paired
                .iter()
                .find(|d| d.fingerprint == fp)
                .map(|d| d.alias.clone())
        })
        .unwrap_or_else(|| "That device".into());
    match peer {
        None => Health {
            state: HealthState::Offline,
            label: "Offline",
            // an offline doorway keeps its faint glow, like React: there is no reason to explain
            reason: None,
        },
        Some(peer) if peer.info.proto != me.proto => Health {
            state: HealthState::Update,
            label: "Needs update",
            reason: Some(format!(
                "{alias} needs a Tenkai update: install the newest Tenkai on both devices."
            )),
        },
        Some(peer) if !peer.info.controllable => Health {
            state: HealthState::Setup,
            label: "Needs setup",
            reason: Some(format!("{alias} isn't ready. {}", setup_how(&peer.info.os))),
        },
        Some(_) => Health {
            state: HealthState::Ready,
            label: "Ready",
            reason: None,
        },
    }
}

fn setup_how(os: &str) -> &'static str {
    match os {
        "macos" => "On the Mac: Tenkai → About → Allow Accessibility (again after each update).",
        _ => "Open Tenkai there and follow its setup.",
    }
}

/// A smoothed glow plus the splashes that have not died down yet.
struct Ripple {
    y: f32,
    born: Instant,
    strength: f32,
}

struct Pulse {
    active: bool,
    pct: f32,
    ended: Option<Instant>,
}

#[derive(Clone)]
struct Scene {
    edge: Edge,
    band: f32,
    cur_y: f32,
    cur_p: f32,
    ripples: Vec<(f32, f32, f32)>,
    ripple_motion: bool,
    glow: f32,
    flare: f32,
    thick: f32,
    dim: f32,
    accent: Rgba,
    core: Rgba,
    blocked: bool,
    xfer_alpha: f32,
    xfer_pct: f32,
}

pub struct OverlayView {
    label: String,
    /// the paired device a drop goes to; `None` for the band (its target is the current driver)
    to: Option<String>,
    edge: Edge,
    state: Entity<AppState>,
    look: Look,
    /// where the cursor was last told to be (normalized along the edge, proximity)
    target: (f32, f32),
    /// the smoothed glow position the drawing uses
    cur: (f32, f32),
    ripples: Vec<Ripple>,
    last_emit: Instant,
    flash: Option<Instant>,
    shown: Option<f32>,
    label_alpha: f32,
    pulse: Pulse,
    kvm_lit: bool,
    started: Instant,
    now: Instant,
}

impl OverlayView {
    pub fn new(
        label: String,
        to: Option<String>,
        edge: Edge,
        state: Entity<AppState>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let now = Instant::now();
        let view = Self {
            label,
            to,
            edge,
            state,
            look: Look::default(),
            target: (0.5, 0.0),
            cur: (0.5, 0.0),
            ripples: Vec::new(),
            last_emit: now,
            flash: None,
            shown: None,
            label_alpha: 0.0,
            pulse: Pulse {
                active: false,
                pct: 0.0,
                ended: None,
            },
            kvm_lit: false,
            started: now,
            now,
        };
        view.start_animation(cx);
        view
    }

    /// One loop for the window: 60 fps while anything moves, 10 fps for the idle breathing, and a
    /// slow tick when the glow is fully hidden.
    fn start_animation(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let wait = match this.update(cx, |view, cx| {
                    let wait = view.advance(cx);
                    cx.notify();
                    wait
                }) {
                    Ok(wait) => wait,
                    Err(_) => break,
                };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
    }

    fn advance(&mut self, cx: &mut Context<Self>) -> Duration {
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.now)
            .as_secs_f32()
            .min(0.25);
        self.now = now;

        let (hover, look, kvm, transfer) = {
            let s = self.state.read(cx);
            let hover = s
                .overlays
                .get(&self.label)
                .and_then(|o| o.hover)
                .unwrap_or((0.5, 0.0));
            let mut done = 0u64;
            let mut total = 0u64;
            let mut active = false;
            for row in &s.transfers {
                if matches!(row.state, TransferState::Active) {
                    active = true;
                    done += row.done;
                    total += row.total;
                }
            }
            (
                hover,
                s.look,
                s.kvm.as_ref().map(|k| k.y),
                (
                    active,
                    if total > 0 {
                        done as f32 / total as f32
                    } else {
                        1.0
                    },
                ),
            )
        };

        self.look = look;
        self.target = hover;

        // a crossing splashes once at its entry point
        if let Some(y) = kvm {
            if !self.kvm_lit {
                self.poke(y, 2.2);
                self.kvm_lit = true;
            }
        } else {
            self.kvm_lit = false;
        }

        // files in flight: the aggregate runs along the edge and fades out at the end
        if transfer.0 {
            self.pulse.active = true;
            self.pulse.pct = transfer.1;
            self.pulse.ended = None;
        } else if self.pulse.active {
            self.pulse.active = false;
            self.pulse.ended = Some(now);
        }

        // critically-damped-ish follow, so 60 Hz packets look continuous at any refresh rate
        let k_y = 1.0 - (-dt * 15.0).exp();
        let k_p = 1.0 - (-dt * 9.0).exp();
        self.cur.0 += (self.target.0 - self.cur.0) * k_y;
        self.cur.1 += (self.target.1 - self.cur.1) * k_p;

        if self.look.motion == Motion::Ripple
            && self.cur.1 > 0.15
            && now.saturating_duration_since(self.last_emit).as_millis() > 420
        {
            self.ripples.push(Ripple {
                y: self.cur.0,
                born: now,
                strength: self.cur.1,
            });
            self.last_emit = now;
        }
        self.ripples
            .retain(|r| now.saturating_duration_since(r.born).as_secs_f32() < RIPPLE_LIFE);

        let flare = self.flash.map_or(0.0, |at| {
            (1.0 - now.saturating_duration_since(at).as_secs_f32() / 0.7).max(0.0)
        });
        let busy = self.cur.1 > 0.02
            || !self.ripples.is_empty()
            || flare > 0.0
            || self.pulse.active
            || self.pulse.ended.is_some_and(|end| {
                now.saturating_duration_since(end).as_millis() < XFER_FADE as u128
            });
        let want = if !self.look.auto_hide || busy {
            1.0
        } else {
            (self.cur.1 * 1.5).min(1.0)
        };
        self.shown = Some(match self.shown {
            None => want,
            Some(shown) => shown + (want - shown) * (1.0 - (-dt * 7.5).exp()),
        });

        let reason = doorway_health(self.state.read(cx), self.to.as_deref()).reason;
        let want_label = if reason.is_some() && self.cur.1 > 0.6 {
            1.0
        } else {
            0.0
        };
        self.label_alpha += (want_label - self.label_alpha) * (1.0 - (-dt * 10.0).exp());

        let shown = self.shown.unwrap_or(1.0);
        let fading = self
            .pulse
            .ended
            .is_some_and(|end| now.saturating_duration_since(end).as_millis() < XFER_FADE as u128);
        let moving = busy
            || fading
            || (want - shown).abs() > 0.004
            || (want_label - self.label_alpha).abs() > 0.004;
        if moving {
            Duration::from_millis(16)
        } else if shown < 0.01 && self.look.auto_hide {
            Duration::from_secs(1)
        } else {
            // the idle glow keeps a slow breath, like the React canvas at 10 fps
            Duration::from_millis(100)
        }
    }

    fn poke(&mut self, y: f32, strength: f32) {
        let now = Instant::now();
        self.ripples.push(Ripple {
            y: y.clamp(0.0, 1.0),
            born: now,
            strength,
        });
        if self.look.motion != Motion::Ripple {
            self.flash = Some(now);
        }
        self.now = now;
    }

    fn scene(&self, health: &Health, theme: &tenkai_app::theme::Theme) -> Scene {
        let now = self.now;
        let ripples = self
            .ripples
            .iter()
            .map(|r| {
                (
                    r.y,
                    r.strength,
                    now.saturating_duration_since(r.born).as_secs_f32(),
                )
            })
            .collect();
        let breathe = if self.look.motion == Motion::Calm {
            0.4
        } else {
            0.35 + 0.1
                * (self.started.elapsed().as_secs_f64() as f32 / 0.9 * std::f32::consts::TAU).sin()
        };
        let flare = self.flash.map_or(0.0, |at| {
            (1.0 - now.saturating_duration_since(at).as_secs_f32() / 0.7).max(0.0)
        });
        let glow =
            (breathe + self.cur.1 * 0.65 + self.ripples.len() as f32 * 0.05 + flare).min(1.0);
        let xfer_alpha = if self.pulse.active {
            1.0
        } else {
            self.pulse.ended.map_or(0.0, |end| {
                (1.0 - now.saturating_duration_since(end).as_millis() as f32 / XFER_FADE).max(0.0)
            })
        };
        Scene {
            edge: self.edge,
            band: 0.0, // set in render from the real window size
            cur_y: self.cur.0.clamp(0.0, 1.0),
            cur_p: self.cur.1.clamp(0.0, 1.0),
            ripples,
            ripple_motion: self.look.motion == Motion::Ripple,
            glow,
            flare,
            thick: self.look.width.clamp(0.25, 4.0),
            dim: if health.reason.is_some() { 0.35 } else { 1.0 },
            accent: theme.accent,
            core: mix(theme.accent, rgb(0xffffff), 0.8),
            blocked: health.reason.is_some(),
            xfer_alpha,
            xfer_pct: self.pulse.pct.clamp(0.0, 1.0),
        }
    }
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tenkai_app::theme::current(window, cx);
        let health = doorway_health(self.state.read(cx), self.to.as_deref());
        let offline = health.state == HealthState::Offline;
        self.edge = self
            .state
            .read(cx)
            .overlays
            .get(&self.label)
            .and_then(|o| o.edge)
            .unwrap_or(self.edge);

        let bounds = window.bounds();
        let vertical = matches!(self.edge, Edge::Left | Edge::Right);
        let inner = if vertical {
            (bounds.size.width.as_f32() - PILL_REACH).max(8.0)
        } else {
            (bounds.size.height.as_f32() - PILL_DEPTH).max(8.0)
        };

        let mut scene = self.scene(&health, &theme);
        scene.band = inner;

        let shown = self.shown.unwrap_or(1.0);
        let opacity = (self.look.opacity * shown).max(self.label_alpha * 0.95)
            * if offline { 0.25 } else { 1.0 };
        let reason = health.reason.clone();
        let label_alpha = self.label_alpha;
        let cursor = self.cur.0.clamp(0.0, 1.0);

        // file drags: hover (so Core knows the drag is over this doorway), leave, and the drop
        let weak_move = cx.weak_entity();
        let weak_drop = weak_move.clone();
        let weak_exit = weak_move.clone();

        let mut root = div()
            .id("portal-surface")
            .relative()
            .size_full()
            .opacity(opacity)
            .on_drag_move::<ExternalPaths>(move |event, _window, cx| {
                if let Some(paths) = event.dragged_item().downcast_ref::<ExternalPaths>() {
                    let paths = paths.0.to_vec();
                    weak_move
                        .update(cx, |this, cx| this.drag_over(paths, cx))
                        .ok();
                }
            })
            .on_drop(move |paths: &ExternalPaths, _window, cx| {
                let paths = paths.0.to_vec();
                weak_drop
                    .update(cx, |this, cx| this.drop_files(paths, cx))
                    .ok();
            })
            .on_file_drop_exit(move |_event, _window, cx| {
                weak_exit.update(cx, |this, cx| this.drag_left(cx)).ok();
            })
            .child(
                canvas(
                    move |_bounds, _window, _cx| scene,
                    move |bounds, scene, window, _cx| paint_glow(bounds, scene, window),
                )
                .size_full(),
            );

        if let Some(reason) = reason
            && label_alpha > 0.01
        {
            let band = inner;
            let mut pill = div()
                .absolute()
                .w(px(PILL_W))
                .px_3()
                .py_1p5()
                .rounded_lg()
                .bg(theme.ink.alpha(0.92))
                .border_1()
                .border_color(theme.fg.alpha(0.16))
                .text_xs()
                .text_color(theme.fg)
                .opacity(label_alpha)
                .child(reason);
            match self.edge {
                Edge::Left => {
                    pill = pill.left(px(band + 10.0)).top(px(pill_top(
                        bounds.size.height.as_f32(),
                        cursor,
                        PILL_APPROX_H,
                    )));
                }
                Edge::Right => {
                    pill = pill.right(px(band + 10.0)).top(px(pill_top(
                        bounds.size.height.as_f32(),
                        cursor,
                        PILL_APPROX_H,
                    )));
                }
                Edge::Top => {
                    pill = pill.top(px(band + 10.0)).left(px(pill_left(
                        bounds.size.width.as_f32(),
                        cursor,
                        PILL_W,
                    )));
                }
                Edge::Bottom => {
                    pill = pill.bottom(px(band + 10.0)).left(px(pill_left(
                        bounds.size.width.as_f32(),
                        cursor,
                        PILL_W,
                    )));
                }
            }
            root = root.child(pill);
        }

        root
    }
}

impl OverlayView {
    /// Files are moving over this doorway: Core's tracker reads `State::hover` to tell a file drag
    /// from a plain held button at the edge.
    fn drag_over(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let core = self.state.read(cx).core.clone();
        core.state.lock().unwrap().hover = Some(paths);
    }

    fn drag_left(&mut self, cx: &mut Context<Self>) {
        let core = self.state.read(cx).core.clone();
        core.state.lock().unwrap().hover = None;
    }

    /// A drop on the doorway: hand the files to the device behind it. Our own carried drag (files
    /// already in the cache) and the synthetic drop that ends a hand-off are ignored, exactly as
    /// Core's tracker expects.
    fn drop_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let state = self.state.read(cx);
        let core = state.core.clone();
        let cache = core.host.cache_dir().join("clipboard");
        let y = self.cur.0;

        let (target, telemetry_to) = {
            let mut s = core.state.lock().unwrap();
            s.hover = None;
            if std::mem::take(&mut s.handoff) || paths.iter().any(|p| p.starts_with(&cache)) {
                return;
            }
            let Some(fp) = self
                .to
                .clone()
                .or_else(|| s.session.as_ref().map(|(fp, _)| fp.clone()))
            else {
                return;
            };
            let target = s.addr(&fp, |i| i.transfer_port).map(|addr| (addr, fp));
            let telemetry_to = if self.to.is_some() {
                target
                    .as_ref()
                    .and_then(|(_, fp)| s.addr(fp, |i| i.telemetry_port))
            } else {
                None
            };
            (target, telemetry_to)
        };
        let Some((addr, fp)) = target else { return };

        self.poke(y, 2.2);
        cx.notify();

        let packet = SpatialPacket {
            kind: PacketType::Drop,
            normalized_y: y,
            proximity: 1.0,
            payload: PayloadKind::File,
        };
        let core_task = core.clone();
        core.spawn(async move {
            if let Some(to) = telemetry_to
                && let Ok(sock) = telemetry::sender().await
            {
                telemetry::send(&sock, to, &packet).await;
            }
            let files = tokio::task::spawn_blocking(move || transfer::expand(&paths))
                .await
                .unwrap_or_default();
            tenkai_core::api::transfers::send_files(&core_task, addr, fp, files, None).await;
        });
    }
}

fn paint_glow(bounds: Bounds<Pixels>, scene: Scene, window: &mut Window) {
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let vertical = matches!(scene.edge, Edge::Left | Edge::Right);
    let length = if vertical { h } else { w };
    if length <= 1.0 {
        return;
    }
    let depth = if vertical { w } else { h };
    let band = scene.band.max(8.0).min(depth);
    let cur = scene.cur_y * length;
    let sigma = (length * 0.09).max(1.0);
    let max_bulge = if scene.ripple_motion {
        (band * 0.7).min(90.0)
    } else {
        0.0
    };
    let flare = scene.flare;

    let offset_at = |t: f32| -> f32 {
        let d = t - cur;
        let mut offset = scene.cur_p * max_bulge * (-(d * d) / (2.0 * sigma * sigma)).exp();
        for (ry, strength, age) in &scene.ripples {
            let front = age * length * 0.9;
            let d = (t - ry * length).abs() - front;
            let env =
                (-(d * d) / (2.0 * (length * 0.05).powi(2))).exp() * (1.0 - age / RIPPLE_LIFE);
            offset += strength * 14.0 * env * (d * 0.08).sin();
        }
        offset.max(0.0)
    };

    let point_at = |t: f32, inset: f32| -> Point<Pixels> {
        match scene.edge {
            Edge::Left => point(px(inset), px(t)),
            Edge::Right => point(px(w - inset), px(t)),
            Edge::Top => point(px(t), px(inset)),
            Edge::Bottom => point(px(t), px(h - inset)),
        }
    };

    let draw_line = |window: &mut Window, width: f32, inset: f32, color: Rgba, steps: usize| {
        let mut builder = PathBuilder::stroke(px(width.max(0.5)));
        for i in 0..=steps {
            let t = length * i as f32 / steps as f32;
            let p = point_at(t, inset + offset_at(t));
            if i == 0 {
                builder.move_to(p);
            } else {
                builder.line_to(p);
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };

    // the glow: the same line at three widths, like the canvas shadow passes
    let steps = (length / 3.0).ceil().max(2.0) as usize;
    for (width, alpha) in [(10.0_f32, 0.10_f32), (6.0, 0.18), (3.0, 0.35)] {
        let color = scene
            .accent
            .alpha((alpha * scene.glow * scene.dim).clamp(0.0, 1.0));
        draw_line(
            window,
            width * scene.thick * (1.0 + flare),
            BASE_DEPTH,
            color,
            steps,
        );
    }

    // a crisp core line keeps the edge readable over a light window
    let core_line = scene.accent.alpha((scene.glow * scene.dim).clamp(0.0, 1.0));
    draw_line(
        window,
        (1.6 * scene.thick).max(0.75),
        BASE_DEPTH,
        core_line,
        steps,
    );

    // the white-hot spot where the cursor is nearest the edge
    if scene.cur_p > 0.01 {
        let half = (sigma * 0.55).max(6.0);
        let from = (cur - half).max(0.0);
        let to = (cur + half).min(length);
        let mut builder = PathBuilder::stroke(px((3.5 * scene.thick).max(1.0)));
        let steps = 24;
        for i in 0..=steps {
            let t = from + (to - from) * i as f32 / steps as f32;
            let p = point_at(t, BASE_DEPTH + offset_at(t));
            if i == 0 {
                builder.move_to(p);
            } else {
                builder.line_to(p);
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(
                path,
                scene
                    .core
                    .alpha((0.85 * scene.glow * scene.dim).clamp(0.0, 1.0)),
            );
        }
        let bloom = scene
            .core
            .alpha((0.30 * scene.glow * scene.dim * scene.cur_p).clamp(0.0, 1.0));
        let p = point_at(cur, BASE_DEPTH + offset_at(cur));
        let diameter = 26.0 + 26.0 * scene.cur_p;
        let b = Bounds::new(
            point(
                px(p.x.as_f32() - diameter / 2.0),
                px(p.y.as_f32() - diameter / 2.0),
            ),
            size(px(diameter), px(diameter)),
        );
        window.paint_quad(fill(b, bloom).corner_radii(px(diameter / 2.0)));
    }

    // a dashed line says "you cannot cross here"
    if scene.blocked {
        let mut builder = PathBuilder::stroke(px((2.5 * scene.thick).max(1.0)))
            .dash_array(&[px(12.0 * scene.thick), px(10.0 * scene.thick)]);
        for i in 0..=steps {
            let t = length * i as f32 / steps as f32;
            let p = point_at(t, BASE_DEPTH + offset_at(t));
            if i == 0 {
                builder.move_to(p);
            } else {
                builder.line_to(p);
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(
                path,
                scene
                    .accent
                    .alpha((0.55 * scene.glow * scene.dim).clamp(0.0, 1.0)),
            );
        }
    }

    // transfer progress along the edge, a little inside the glow line with a bright head
    if scene.xfer_alpha > 0.001 {
        let end = length * scene.xfer_pct;
        let inset = BASE_DEPTH + 4.0;
        let steps = 32;
        for (width, alpha) in [(9.0_f32, 0.30_f32), (4.5, 0.95)] {
            let mut builder = PathBuilder::stroke(px((width * scene.thick).max(1.0)));
            for i in 0..=steps {
                let t = end * i as f32 / steps as f32;
                let p = point_at(t, inset);
                if i == 0 {
                    builder.move_to(p);
                } else {
                    builder.line_to(p);
                }
            }
            if let Ok(path) = builder.build() {
                window.paint_path(
                    path,
                    scene.core.alpha((scene.xfer_alpha * alpha).clamp(0.0, 1.0)),
                );
            }
        }
        let head = point_at(end, inset);
        let head_size = 14.0;
        window.paint_quad(
            fill(
                Bounds::new(
                    point(
                        px(head.x.as_f32() - head_size / 2.0),
                        px(head.y.as_f32() - head_size / 2.0),
                    ),
                    size(px(head_size), px(head_size)),
                ),
                scene.core.alpha((scene.xfer_alpha * 0.9).clamp(0.0, 1.0)),
            )
            .corner_radii(px(head_size / 2.0)),
        );
    }
}

fn pill_top(height: f32, cursor: f32, pill: f32) -> f32 {
    (cursor * height - pill / 2.0).clamp(8.0, (height - pill - 8.0).max(8.0))
}

fn pill_left(width: f32, cursor: f32, pill: f32) -> f32 {
    (cursor * width - pill / 2.0).clamp(8.0, (width - pill - 8.0).max(8.0))
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r * (1.0 - t) + b.r * t,
        g: a.g * (1.0 - t) + b.g * t,
        b: a.b * (1.0 - t) + b.b * t,
        a: a.a * (1.0 - t) + b.a * t,
    }
}

#[cfg(test)]
mod tests {
    use super::{HealthState, doorway_health, pill_left, pill_top};
    use crate::state::AppState;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use tenkai_core::{
        Host, SharedState, State, kvm,
        network::{
            discovery::{DeviceInfo, DeviceType, Peer},
            secure::Identity,
        },
        platform::{Portal, Rect},
        settings::Settings,
    };

    struct TestHost;

    impl Host for TestHost {
        fn screens(&self) -> Vec<Rect> {
            Vec::new()
        }
        fn open_overlay(
            &self,
            _: &str,
            _: Option<String>,
            _: tenkai_core::platform::Edge,
        ) -> Result<(), String> {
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

    fn test_state() -> AppState {
        let tls = Arc::new(tenkai_core::network::secure::Tls::new(&Identity::generate()));
        let me = DeviceInfo {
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
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: Vec::new(),
        }));
        let (me, _) = tokio::sync::watch::channel(me);
        let core = Arc::new(tenkai_core::Core::new(Arc::new(TestHost), state, me, tls));
        AppState::new(core, std::env::temp_dir(), Vec::new())
    }

    fn peer(alias: &str, proto: u32, controllable: bool) -> Peer {
        Peer {
            info: DeviceInfo {
                alias: alias.into(),
                device_type: DeviceType::Desktop,
                os: "macos".into(),
                fingerprint: format!("fp-{alias}"),
                aspect_ratio: 1.6,
                telemetry_port: 1,
                transfer_port: 2,
                kvm_port: 3,
                proto,
                mac: None,
                controllable,
                text: true,
            },
            addr: "127.0.0.1".parse().unwrap(),
            seen: std::time::Instant::now(),
        }
    }

    #[test]
    fn the_band_is_always_open() {
        let health = doorway_health(&test_state(), None);
        assert_eq!(health.state, HealthState::Ready);
        assert!(health.reason.is_none());
    }

    #[test]
    fn a_missing_peer_is_offline_and_keeps_its_faded_doorway() {
        let health = doorway_health(&test_state(), Some("nobody"));
        assert_eq!(health.state, HealthState::Offline);
        assert!(
            health.reason.is_none(),
            "offline fades the glow instead of explaining it"
        );
    }

    #[test]
    fn update_and_setup_states_get_their_own_reason() {
        let mut state = test_state();
        state
            .peers
            .insert("old".into(), peer("old", kvm::PROTOCOL + 1, true));
        let health = doorway_health(&state, Some("old"));
        assert_eq!(health.state, HealthState::Update);
        assert!(health.reason.unwrap().contains("needs a Tenkai update"));

        state
            .peers
            .insert("raw".into(), peer("raw", kvm::PROTOCOL, false));
        let health = doorway_health(&state, Some("raw"));
        assert_eq!(health.state, HealthState::Setup);
        assert!(health.reason.unwrap().contains("Allow Accessibility"));

        state
            .peers
            .insert("ok".into(), peer("ok", kvm::PROTOCOL, true));
        let health = doorway_health(&state, Some("ok"));
        assert_eq!(health.state, HealthState::Ready);
        assert!(health.reason.is_none());
    }

    #[test]
    fn the_pill_stays_inside_the_window_at_both_ends() {
        assert_eq!(pill_top(600.0, 0.0, 54.0), 8.0);
        assert!(pill_top(600.0, 1.0, 54.0) <= 600.0 - 54.0 - 8.0);
        assert_eq!(pill_left(400.0, 0.0, 248.0), 8.0);
        assert!(pill_left(400.0, 1.0, 248.0) <= 400.0 - 248.0 - 8.0);
    }
}
