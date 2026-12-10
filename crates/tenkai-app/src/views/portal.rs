//! The edge overlay. A2 opens these windows from `Host` and draws a plain band; S6 replaces the
//! band with the real glow, transfer pulse and blocked-reason pill.

use gpui::prelude::*;
use gpui::*;
use tenkai_core::platform::Edge;

use super::{stub_page, Shell, TEXT};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    stub_page(Route::Portal, "The edge overlay: accent glow, transfer pulse, blocked reason, and a drop target for files.", state, cx)
}

/// The colour the portal uses until `theme.rs` (A1) makes it follow `settings.look`.
const GLOW: u32 = 0xffb23e;

/// One overlay window (`edge-overlay`, `portal-<fp>`): transparent, click-through, on a portal band.
pub struct OverlayView {
    label: String,
    to: Option<String>,
    edge: Edge,
}

impl OverlayView {
    pub fn new(label: String, to: Option<String>, edge: Edge) -> Self {
        Self { label, to, edge }
    }
}

impl Render for OverlayView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let edge = self.edge;
        let side = |d: Div, on: bool, edge: Edge, border: bool| {
            if !on {
                return d;
            }
            match edge {
                Edge::Left => d.border_l(px(if border { 5. } else { 1. })),
                Edge::Right => d.border_r(px(if border { 5. } else { 1. })),
                Edge::Top => d.border_t(px(if border { 5. } else { 1. })),
                Edge::Bottom => d.border_b(px(if border { 5. } else { 1. })),
            }
        };
        let mut band = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(rgb(GLOW).alpha(0.16))
            .border_color(rgb(GLOW))
            .child(
                div()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x0f1420).alpha(0.8))
                    .text_color(rgb(TEXT))
                    .text_xs()
                    .child(self.to.clone().unwrap_or_else(|| "This computer".into())),
            )
            .child(
                div()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x0f1420).alpha(0.6))
                    .text_xs()
                    .text_color(rgb(0x9aa3b8))
                    .child(format!("{:?} · {}", edge, self.label)),
            );
        band = side(band, true, edge, true);
        band
    }
}
