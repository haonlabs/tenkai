//! The drag strip, the app name and the click-sound toggle (S1 replaces this with the full title bar).

use gpui::prelude::*;
use gpui::*;

use super::{accent, Shell, BORDER, FAINT, MUTED};
use crate::state::AppState;

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let accent_color = accent(cx);
    let sound = s.sound;

    let toggle = state.clone();
    let sound_label = if sound { "Sound on" } else { "Sound off" };

    div()
        .id("titlebar")
        .window_control_area(WindowControlArea::Drag)
        .h(px(52.))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .pl(px(84.))
        .pr(px(14.))
        .border_b_1()
        .border_color(rgba(BORDER))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(div().size_2().rounded_full().bg(accent_color))
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Tenkai"))
                .child(div().text_xs().text_color(rgb(MUTED)).child("GPUI shell · A2")),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().text_xs().text_color(rgb(FAINT)).child("Cmd+Q / close hides · tray Quit exits"))
                .child(
                    div()
                        .id("sound")
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .bg(rgba(0xffffff10))
                        .hover(|s| s.bg(rgba(0xffffff1f)))
                        .cursor_pointer()
                        .text_xs()
                        .child(sound_label)
                        .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                            toggle.update(cx, |state, cx| {
                                let next = !state.sound;
                                state.set_sound(next);
                                tenkai_app::sound::set_enabled(next);
                                tenkai_app::sound::tick();
                                cx.notify();
                            });
                        })),
                )
                .child(
                    div()
                        .id("hide")
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .bg(rgba(0xffffff10))
                        .hover(|s| s.bg(rgba(0xffffff1f)))
                        .cursor_pointer()
                        .text_xs()
                        .child("Hide")
                        .on_click(cx.listener(|_this, _: &ClickEvent, window, _cx| {
                            window.remove_window();
                        })),
                ),
        )
        .into_any_element()
}
