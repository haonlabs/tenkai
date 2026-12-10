//! Accent and glow settings live in `settings.look`; the desk map itself is S5. The swatches here
//! prove the setting persists without inventing S5's canvas.

use gpui::prelude::*;
use gpui::*;
use tenkai_core::settings::{Look, LookColor};

use super::{card, hex_color, link, page_heading, Shell, FAINT, MUTED, TEXT};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let current = s.look.color;

    let mut swatches = div().flex().flex_row().flex_wrap().gap_2();
    for color in LookColor::ALL {
        let entity = state.clone();
        let active = color == current;
        swatches = swatches.child(
            div()
                .id(ElementId::Name(format!("swatch-{color:?}").into()))
                .size_8()
                .rounded_full()
                .bg(rgb(hex_color(color.hex())))
                .cursor_pointer()
                .when(active, |d| d.border_2().border_color(rgb(TEXT)))
                .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                    entity.update(cx, |state, cx| {
                        let look = Look { color, ..state.look };
                        state.set_look(look);
                        tenkai_app::theme::set_accent(cx, super::rgba_from_hex(color.hex()));
                        cx.notify();
                    });
                })),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(page_heading(
            Route::Calibrate,
            "The desk map: drag each device to an edge, with snapping and free spans (S5).",
        ))
        .child(
            card()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Accent"))
                .child(div().text_sm().text_color(rgb(MUTED)).child(
                    "Saved as settings.look in settings.json, so the accent and the portal glow survive a restart.",
                ))
                .child(swatches),
        )
        .child(div().text_xs().text_color(rgb(FAINT)).child(s.look_line()))
        .child(link(state, Route::Home, "← Home", cx))
        .into_any_element()
}
