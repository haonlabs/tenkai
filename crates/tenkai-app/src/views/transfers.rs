//! Transfer rows from the state bridge. Cancel, reveal and the speed/time estimate are S7's.

use gpui::prelude::*;
use gpui::*;

use super::{accent, card, link, page_heading, Shell, BORDER, FAINT, MUTED, OK, RAISED, TEXT, WARN};
use crate::state::{AppState, Route, TransferState};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let accent_color = accent(cx);

    let mut rows = div().flex().flex_col().gap_2();
    if s.transfers.is_empty() {
        rows = rows.child(div().text_sm().text_color(rgb(MUTED)).child(
            "No transfers yet. A2 shows the rows Core emits; cancel, reveal and the speed estimate come with S7.",
        ));
    }
    for row in &s.transfers {
        let (status, color) = match &row.state {
            TransferState::Active if row.total > 0 => (format!("{}%", row.done * 100 / row.total), accent_color),
            TransferState::Active => ("starting".to_string(), accent_color),
            TransferState::Sent => ("sent".to_string(), rgb(OK)),
            TransferState::Saved(path) => (format!("saved to {}", path.display()), rgb(OK)),
            TransferState::Failed(error) => (error.clone(), rgb(WARN)),
        };
        let direction = if row.outgoing { "outgoing" } else { "incoming" };
        rows = rows.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .p_3()
                .rounded_lg()
                .bg(rgb(RAISED))
                .border_1()
                .border_color(rgba(BORDER))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(row.name.clone()))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                            "#{} · {direction} · {} of {} bytes",
                            row.id, row.done, row.total
                        ))),
                )
                .child(div().text_xs().text_color(color).child(status)),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(page_heading(Route::Transfers, "Files in flight, as Core reports them."))
        .child(card().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Transfers")).child(rows))
        .child(div().text_xs().text_color(rgb(FAINT)).child("The rows come from Event::Transfer through Entity<AppState>."))
        .child(link(state, Route::Home, "← Home", cx))
        .into_any_element()
}
