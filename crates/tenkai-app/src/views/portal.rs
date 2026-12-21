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
    future::{Future, poll_fn},
    path::PathBuf,
    sync::Arc,
    task::Poll,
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
    settings::{Look, LookColor, Motion},
};

use tenkai_app::{fonts, theme, theme::Theme, ui::Slider};

use super::{Shell, rgba_from_hex};
use crate::{
    state::{AppState, TransferState},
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

/// The Edge light card on the Feel tab: the real glow's colour, strength and movement.
pub fn render(state: &Entity<AppState>, theme: &Theme, cx: &Context<Shell>) -> AnyElement {
    let look = state.read(cx).look;

    let mut swatches = div().flex().flex_row().items_center().gap_2();
    for color in LookColor::ALL {
        let entity = state.clone();
        let active = color == look.color;
        swatches = swatches.child(
            div()
                .id(ElementId::Name(format!("accent-{color:?}").into()))
                .role(Role::Button)
                .aria_label(format!("{color:?} accent"))
                .relative()
                .size(px(28.))
                .rounded_full()
                .bg(rgba_from_hex(color.hex()))
                .cursor_pointer()
                .hover(|style| style.opacity(0.88))
                .when(active, |dot| {
                    dot.child(
                        div()
                            .absolute()
                            .top(px(-3.))
                            .left(px(-3.))
                            .size(px(34.))
                            .rounded_full()
                            .border_2()
                            .border_color(theme.fg),
                    )
                })
                .on_click(cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                    entity.update(cx, |state, cx| {
                        state.set_look(Look {
                            color,
                            ..state.look
                        });
                        theme::set_accent(cx, rgba_from_hex(color.hex()));
                        cx.notify();
                    });
                })),
        );
    }

    let opacity = {
        let entity = state.clone();
        Slider::new(
            "glow-opacity",
            "",
            ((look.opacity - 0.1) / 0.9).clamp(0.0, 1.0),
        )
        .value_text("")
        .on_change(move |value, _window, cx| {
            entity.update(cx, |state, cx| {
                state.set_look(Look {
                    opacity: 0.1 + value * 0.9,
                    ..state.look
                });
                cx.notify();
            });
        })
        .render(theme)
    };

    let thickness = {
        let entity = state.clone();
        Slider::new(
            "glow-thickness",
            "",
            ((look.width - 0.5) / 1.5).clamp(0.0, 1.0),
        )
        .value_text("")
        .on_change(move |value, _window, cx| {
            entity.update(cx, |state, cx| {
                state.set_look(Look {
                    width: 0.5 + value * 1.5,
                    ..state.look
                });
                cx.notify();
            });
        })
        .render(theme)
    };

    let mut visible = div().flex().flex_row().items_center().gap_2();
    for (label, hidden) in [("Always", false), ("When near", true)] {
        let entity = state.clone();
        visible = visible.child(chip(
            ("visible", usize::from(hidden)),
            label,
            look.auto_hide == hidden,
            theme,
            cx.listener(move |_shell, _: &ClickEvent, _window, cx| {
                entity.update(cx, |state, cx| {
                    state.set_look(Look {
                        auto_hide: hidden,
                        ..state.look
                    });
                    cx.notify();
                });
            }),
        ));
    }

    let mut motion = div().flex().flex_row().items_center().gap_2();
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
                    state.set_look(Look {
                        motion: value,
                        ..state.look
                    });
                    cx.notify();
                });
            }),
        ));
    }

    let body = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(field("Edge light", swatches, theme))
        .child(slider_row(
            "Opacity",
            format!("{:.0}%", look.opacity * 100.0),
            opacity,
            theme,
        ))
        .child(slider_row(
            "Thickness",
            format!("{:.1}×", look.width),
            thickness,
            theme,
        ))
        .child(field("Visible", visible, theme))
        .child(field("Motion", motion, theme));

    div()
        .flex_none()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap_5()
        .p(px(28.))
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.card_shadow.clone())
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(24.))
                        .text_color(theme.fg)
                        .child("Edge light"),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme.muted)
                        .child("The light at the edge of each screen."),
                ),
        )
        .child(body)
        .into_any_element()
}

/// The Edge light card is 356 px wide; its label column stays narrow so six swatches fit.
const CARD_W: f32 = 356.;
const LABEL_W: f32 = 78.;
/// `ui::Slider` draws its own label row above the track; these rows carry the label and value,
/// so the empty header is pulled out of the layout. It is the 12.5 px line plus the 4 px gap.
const SLIDER_HEAD: f32 = 19.;

fn field(label: &str, control: impl IntoElement, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(LABEL_W))
                .flex_none()
                .text_size(px(14.))
                .text_color(theme.muted)
                .child(label.to_string()),
        )
        .child(div().flex_1().min_w_0().child(control))
}

fn slider_row(label: &str, value: String, slider: Div, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(LABEL_W))
                .flex_none()
                .text_size(px(14.))
                .text_color(theme.muted)
                .child(label.to_string()),
        )
        .child(div().flex_1().min_w_0().mt(px(-SLIDER_HEAD)).child(slider))
        .child(
            div()
                .w(px(46.))
                .flex_none()
                .text_right()
                .truncate()
                .text_size(px(12.5))
                .text_color(theme.muted)
                .child(value),
        )
}

/// A 32 px pill (`radio-pills.png`): the chosen one takes the text colour as its fill.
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
        .h(px(32.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_full()
        .text_size(px(14.))
        .font_family(fonts::BODY)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(on, move |d| d.bg(selected.fg).text_color(selected.ink))
        .when(!on, move |d| {
            d.bg(idle.wash(0.06))
                .text_color(idle.muted)
                .hover(move |s| s.bg(hover.wash(0.08)).text_color(hover.fg))
        })
        .child(label)
        .on_click(on_click)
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
    reason: Option<String>,
}

/// Whether the doorway's device can be driven right now; the same rule behind Home's badge and
/// Calibrate's note (`deviceState`/`stateReason` in the React Pairing helper).
fn doorway_health(state: &AppState, fp: Option<&str>) -> Health {
    let Some(fp) = fp else {
        // the band is the way back to whoever drives this computer: always open
        return Health {
            state: HealthState::Ready,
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
            // an offline doorway keeps its faint glow, like React: there is no reason to explain
            reason: None,
        },
        Some(peer) if peer.info.proto != me.proto => Health {
            state: HealthState::Update,
            reason: Some(format!(
                "{alias} needs a Tenkai update: install the newest Tenkai on both devices."
            )),
        },
        Some(peer) if !peer.info.available => Health {
            state: HealthState::Offline,
            reason: None,
        },
        Some(peer) if !peer.info.controllable => Health {
            state: HealthState::Setup,
            reason: Some(format!("{alias} isn't ready. {}", setup_how(&peer.info.os))),
        },
        Some(_) => Health {
            state: HealthState::Ready,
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

/// Only the destination-side band draws the edge light; a portal overlay is where the cursor leaves
/// from, so it stays dark instead of re-lighting on every hover, crossing or repeated tick.
fn draws_edge_glow(to: Option<&str>) -> bool {
    to.is_none()
}

/// Whether another frame has something to move: the glow catching up to the hover target or
/// fading out must not fall into the hidden idle nap.
#[allow(clippy::too_many_arguments)]
fn glow_moving(
    busy: bool,
    fading: bool,
    target_p: f32,
    cur_p: f32,
    want: f32,
    shown: f32,
    want_label: f32,
    label_alpha: f32,
) -> bool {
    busy || fading
        || (target_p - cur_p).abs() > 0.004
        || (want - shown).abs() > 0.004
        || (want_label - label_alpha).abs() > 0.004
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
    /// wakes the idle animation loop as soon as state changes, instead of waiting out its nap
    wake: Arc<tokio::sync::Notify>,
}

impl OverlayView {
    pub fn new(
        label: String,
        to: Option<String>,
        edge: Edge,
        state: Entity<AppState>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |this, _, cx| {
            this.wake.notify_one();
            cx.notify();
        })
        .detach();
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
            wake: Arc::new(tokio::sync::Notify::new()),
        };
        view.start_animation(cx);
        view
    }

    /// One loop for the window: 60 fps while anything moves, 10 fps for the idle breathing, and a
    /// slow tick when the glow is fully hidden.
    fn start_animation(&self, cx: &mut Context<Self>) {
        let wake = self.wake.clone();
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
                let timer = cx.background_executor().timer(wait);
                let notified = wake.notified();
                let mut timer = std::pin::pin!(timer);
                let mut notified = std::pin::pin!(notified);
                notified.as_mut().enable();
                poll_fn(|cx| {
                    if notified.as_mut().poll(cx).is_ready() {
                        return Poll::Ready(());
                    }
                    if timer.as_mut().poll(cx).is_ready() {
                        return Poll::Ready(());
                    }
                    Poll::Pending
                })
                .await;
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
        let glows = draws_edge_glow(self.to.as_deref());

        // a crossing splashes once at its entry point
        if glows {
            if let Some(y) = kvm {
                if !self.kvm_lit {
                    self.poke(y, 2.2);
                    self.kvm_lit = true;
                }
            } else {
                self.kvm_lit = false;
            }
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

        if glows
            && self.look.motion == Motion::Ripple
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
        let busy = (glows && self.cur.1 > 0.02)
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
        let moving = glow_moving(
            busy,
            fading,
            self.target.1,
            self.cur.1,
            want,
            shown,
            want_label,
            self.label_alpha,
        );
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
        if !draws_edge_glow(self.to.as_deref()) {
            return;
        }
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
        let glows = draws_edge_glow(self.to.as_deref());
        let glow = if glows {
            (breathe + self.cur.1 * 0.65 + self.ripples.len() as f32 * 0.05 + flare).min(1.0)
        } else {
            0.0
        };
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
            cur_p: if glows {
                self.cur.1.clamp(0.0, 1.0)
            } else {
                0.0
            },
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
                .child(div().line_clamp(2).child(reason));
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

    // the glow: the same line at widening widths, like the canvas shadow passes. No thin,
    // full-alpha core on top: that read as a separate hard line at the edge instead of light.
    let steps = (length / 3.0).ceil().max(2.0) as usize;
    for (width, alpha) in [
        (30.0_f32, 0.14_f32),
        (22.0, 0.22),
        (14.0, 0.32),
        (8.0, 0.42),
    ] {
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
    use super::{HealthState, doorway_health, draws_edge_glow, glow_moving, pill_left, pill_top};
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
                available: true,
                text: true,
            },
            addr: "127.0.0.1".parse().unwrap(),
            seen: std::time::Instant::now(),
        }
    }

    #[test]
    fn a_hover_that_arrives_while_hidden_starts_animating_at_once() {
        assert!(
            glow_moving(false, false, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            "the first hover frame must not sleep for the hidden idle second"
        );
        assert!(
            glow_moving(false, false, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0),
            "the fade out keeps animating until the glow settles"
        );
        assert!(!glow_moving(false, false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn only_the_destination_band_draws_the_edge_glow() {
        assert!(
            draws_edge_glow(None),
            "the band is where the cursor arrives"
        );
        assert!(
            !draws_edge_glow(Some("fp-peer")),
            "a portal overlay is where the cursor leaves from"
        );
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

        let mut sleepy = peer("sleepy", kvm::PROTOCOL, true);
        sleepy.info.available = false;
        state.peers.insert("sleepy".into(), sleepy);
        let health = doorway_health(&state, Some("sleepy"));
        assert_eq!(health.state, HealthState::Offline);
    }

    #[test]
    fn the_pill_stays_inside_the_window_at_both_ends() {
        assert_eq!(pill_top(600.0, 0.0, 54.0), 8.0);
        assert!(pill_top(600.0, 1.0, 54.0) <= 600.0 - 54.0 - 8.0);
        assert_eq!(pill_left(400.0, 0.0, 248.0), 8.0);
        assert!(pill_left(400.0, 1.0, 248.0) <= 400.0 - 248.0 - 8.0);
    }
}
