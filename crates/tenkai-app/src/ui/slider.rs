//! `Slider`: a controlled 0..1 track (scroll speed, glow opacity, …) painted
//! with a canvas so the 18 px knob sits exactly on the value.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui::prelude::*;
use gpui::{
    BorderStyle, Bounds, CursorStyle, DispatchPhase, Div, ElementId, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, SharedString, Window, canvas,
    point, px, quad, size,
};

use crate::fonts;
use crate::sound;
use crate::theme::Theme;

type Change = Rc<dyn Fn(f32, &mut Window, &mut gpui::App) + 'static>;

/// The knob's diameter; its centre travels over the track minus one knob, so both ends stay on it.
const KNOB: f32 = 18.0;

/// `0..1` at window x `x`, from the track bounds a paint pass stored. `None` before the first paint,
/// or on a track too narrow to travel.
fn value_at(bounds: &Rc<Cell<Option<Bounds<Pixels>>>>, x: Pixels) -> Option<f32> {
    let bounds = bounds.get()?;
    let travel = bounds.size.width - px(KNOB);
    if travel <= px(0.) {
        return None;
    }
    Some(((x - bounds.left() - px(KNOB * 0.5)) / travel).clamp(0.0, 1.0))
}

thread_local! {
    /// Which sliders are being dragged, by id. A render rebuilds the handlers each frame, so the
    /// flag cannot live next to them: it would reset to false as soon as the value changed.
    static DRAGS: RefCell<HashMap<ElementId, Rc<Cell<bool>>>> = RefCell::new(HashMap::new());
}

/// The drag flag for slider `id`, shared by every render of it.
fn drag_state(id: &ElementId) -> Rc<Cell<bool>> {
    DRAGS.with(|drags| drags.borrow_mut().entry(id.clone()).or_default().clone())
}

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
        let dragging = drag_state(&self.id);
        let on_change = self.on_change;
        let theme = theme.clone();

        let paint_theme = theme.clone();
        let paint_slot = bounds_slot.clone();
        let paint_read_slot = bounds_slot.clone();
        let paint_dragging = dragging.clone();
        let paint_change = on_change.clone();
        let track = canvas(
            move |bounds, _window, _cx| {
                paint_slot.set(Some(bounds));
            },
            move |bounds, _, window, _cx| {
                let middle = bounds.center().y;
                let knob_size = px(KNOB);
                // The knob's centre travels between the end caps, so at 0 and 1 it stays fully
                // on the track instead of hanging half outside it.
                let travel = (bounds.size.width - knob_size).max(px(0.));
                let filled = travel * value;
                let knob_center_x = bounds.left() + knob_size * 0.5 + filled;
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

                let fill_width = knob_center_x - bounds.left();
                if fill_width > px(0.) {
                    let fill = Bounds::new(track.origin, size(fill_width, track_height));
                    window.paint_quad(quad(
                        fill,
                        track_height * 0.5,
                        paint_theme.accent,
                        px(0.),
                        gpui::transparent_black(),
                        BorderStyle::default(),
                    ));
                }

                // A drag that leaves the 22 px row must keep controlling the slider. The element's
                // own move handler only sees the pointer while it is over the track, so a window
                // listener takes over outside it; at the row's end that maps to 1.0.
                if let Some(change) = paint_change.clone() {
                    let dragging = paint_dragging.clone();
                    let read = {
                        let bounds_slot = paint_read_slot.clone();
                        Rc::new(move |x: Pixels| value_at(&bounds_slot, x))
                    };
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || !dragging.get()
                            || event.pressed_button != Some(MouseButton::Left)
                            || bounds.contains(&event.position)
                        {
                            return;
                        }
                        if let Some(value) = read(event.position.x) {
                            change(value, window, cx);
                        }
                    });
                    let dragging = paint_dragging.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
                        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                            dragging.set(false);
                        }
                    });
                }

                let knob_center = point(knob_center_x, middle);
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
            move |x: Pixels| value_at(&bounds_slot, x)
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
                    .gap(px(8.))
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(fonts::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(12.5))
                            .text_color(theme.fg)
                            .child(self.label),
                    )
                    .child(
                        gpui::div()
                            .flex_none()
                            .font_family(fonts::BODY)
                            .text_size(px(11.5))
                            .text_color(theme.muted)
                            .child(self.value_text),
                    ),
            )
            .child(track_row)
    }
}

#[cfg(test)]
mod tests {
    use super::{KNOB, value_at};
    use gpui::{Bounds, point, px, size};
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn both_ends_of_the_track_reach_the_ends_of_the_range() {
        let bounds = Bounds::new(point(px(10.), px(0.)), size(px(200.), px(22.)));
        let track = Rc::new(Cell::new(Some(bounds)));
        assert_eq!(value_at(&track, px(10.)), Some(0.0));
        assert_eq!(value_at(&track, px(210.)), Some(1.0));
        assert!((value_at(&track, px(110.)).unwrap() - 0.5).abs() < 1e-6);
        // past the track (a drag that left the row) clamps instead of returning nothing
        assert_eq!(value_at(&track, px(400.)), Some(1.0));

        let narrow = Bounds::new(point(px(0.), px(0.)), size(px(KNOB), px(22.)));
        let tiny = Rc::new(Cell::new(Some(narrow)));
        assert_eq!(value_at(&tiny, px(5.)), None, "no travel, no value");
    }
}
