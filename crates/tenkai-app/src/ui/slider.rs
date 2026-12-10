//! `Slider`: a controlled 0..1 track (scroll speed, glow opacity, …) painted
//! with a canvas so the 18 px knob sits exactly on the value.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    BorderStyle, Bounds, CursorStyle, Div, ElementId, FontWeight, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Role, SharedString, Window, canvas, point, px, quad, size,
};

use crate::fonts;
use crate::sound;
use crate::theme::Theme;

type Change = Rc<dyn Fn(f32, &mut Window, &mut gpui::App) + 'static>;

pub struct Slider {
    id: ElementId,
    value: f32,
    label: SharedString,
    value_text: SharedString,
    on_change: Option<Change>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: f32) -> Self {
        let value = value.clamp(0.0, 1.0);
        Self {
            id: id.into(),
            value,
            label: label.into(),
            value_text: format!("{:.0}%", value * 100.0).into(),
            on_change: None,
        }
    }

    pub fn value_text(mut self, text: impl Into<SharedString>) -> Self {
        self.value_text = text.into();
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(f32, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn render(self, theme: &Theme) -> Div {
        let value = self.value;
        let bounds_slot: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let dragging = Rc::new(Cell::new(false));
        let on_change = self.on_change;
        let theme = theme.clone();

        let paint_theme = theme.clone();
        let paint_slot = bounds_slot.clone();
        let track = canvas(
            move |bounds, _window, _cx| {
                paint_slot.set(Some(bounds));
            },
            move |bounds, _, window, _cx| {
                let middle = bounds.center().y;
                let track_height = px(4.);
                let track = Bounds::new(
                    point(bounds.left(), middle - track_height * 0.5),
                    size(bounds.size.width, track_height),
                );
                window.paint_quad(quad(
                    track,
                    track_height * 0.5,
                    paint_theme.wash(0.12),
                    px(0.),
                    gpui::transparent_black(),
                    BorderStyle::default(),
                ));

                let filled = bounds.size.width * value;
                if filled > px(0.) {
                    let fill = Bounds::new(track.origin, size(filled, track_height));
                    window.paint_quad(quad(
                        fill,
                        track_height * 0.5,
                        paint_theme.accent,
                        px(0.),
                        gpui::transparent_black(),
                        BorderStyle::default(),
                    ));
                }

                let knob_size = px(18.);
                let knob_center = point(bounds.left() + filled, middle);
                let knob = Bounds::new(
                    point(knob_center.x - knob_size * 0.5, middle - knob_size * 0.5),
                    size(knob_size, knob_size),
                );
                let ring = if paint_theme.dark {
                    gpui::rgba(0x00000080)
                } else {
                    paint_theme.line
                };
                window.paint_quad(quad(
                    knob,
                    knob_size * 0.5,
                    paint_theme.knob,
                    px(1.),
                    ring,
                    BorderStyle::default(),
                ));
            },
        )
        .size_full();

        let read = {
            let bounds_slot = bounds_slot.clone();
            move |x: Pixels| {
                bounds_slot
                    .get()
                    .filter(|bounds| bounds.size.width > px(0.))
                    .map(|bounds| ((x - bounds.left()) / bounds.size.width).clamp(0.0, 1.0))
            }
        };

        let mut track_row = gpui::div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(self.label.clone())
            .aria_numeric_value((value * 100.0).round() as f64)
            .aria_numeric_value_step(1.0)
            .h(px(22.))
            .w_full()
            .relative()
            .cursor(CursorStyle::PointingHand)
            .child(track);

        if let Some(on_change) = on_change {
            let read_down = read.clone();
            let dragging_down = dragging.clone();
            let change_down = on_change.clone();
            track_row = track_row.on_mouse_down(
                gpui::MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    dragging_down.set(true);
                    if let Some(value) = read_down(event.position.x) {
                        sound::tick();
                        change_down(value, window, cx);
                    }
                },
            );

            let read_move = read.clone();
            let dragging_move = dragging.clone();
            let change_move = on_change.clone();
            track_row = track_row.on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                if dragging_move.get()
                    && let Some(value) = read_move(event.position.x)
                {
                    change_move(value, window, cx);
                }
            });

            let change_up = on_change;
            let dragging_up = dragging.clone();
            let dragging_out = dragging;
            track_row = track_row.on_mouse_up(
                gpui::MouseButton::Left,
                move |event: &MouseUpEvent, window, cx| {
                    dragging_up.set(false);
                    if let Some(value) = read(event.position.x) {
                        change_up(value, window, cx);
                    }
                },
            );
            track_row = track_row.on_mouse_up_out(
                gpui::MouseButton::Left,
                move |_: &MouseUpEvent, _window, _cx| dragging_out.set(false),
            );
        }

        gpui::div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w_full()
            .child(
                gpui::div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(
                        gpui::div()
                            .font_family(fonts::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(12.5))
                            .text_color(theme.fg)
                            .child(self.label),
                    )
                    .child(
                        gpui::div()
                            .font_family(fonts::BODY)
                            .text_size(px(11.5))
                            .text_color(theme.muted)
                            .child(self.value_text),
                    ),
            )
            .child(track_row)
    }
}
