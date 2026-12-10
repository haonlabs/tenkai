//! The pending pairing prompts, listed from the state bridge. The sheet that asks accept/decline is S4.

use gpui::prelude::*;
use gpui::*;

use super::{accent, card, link, page_heading, stub_page, Shell, FAINT, MUTED, TEXT};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    if s.prompts.is_empty() {
        return stub_page(Route::Pairing, "The 6-digit code sheet, badges and notes for both sides of a pairing.", state, cx);
    }
    let accent_color = accent(s);
    let mut prompts = div().flex().flex_col().gap_2();
    for prompt in &s.prompts {
        prompts = prompts.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_4()
                .p_3()
                .rounded_lg()
                .bg(rgba(0xffffff08))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(format!("{} wants to pair", prompt.alias)))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} · request {} · answer from the sheet (S4)", prompt.os, prompt.id))),
                )
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded_lg()
                        .bg(rgb(accent_color).alpha(0.18))
                        .text_lg()
                        .text_color(rgb(accent_color))
                        .child(prompt.code.clone()),
                ),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(page_heading(Route::Pairing, "Incoming requests, straight from Core's Event channel."))
        .child(card().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Waiting for this user")).child(prompts))
        .child(card().child(div().text_xs().text_color(rgb(FAINT)).child("Sheets, badges and the connection check land with S4.")).child(link(state, Route::Home, "← Home", cx)))
        .into_any_element()
}
