//! Transfers (S7): the downloads-style stack Core fills through `Event::Transfer`.
//!
//! Every file crossing the portal, sending or receiving, gets one row: name, a bar, the
//! speed and time left, Cancel while it runs and "Show in folder" once it lands. The
//! estimate is recomputed on the event and on a one-second repaint, so a stalled transfer
//! does not show a stale "3 s left".

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::*;
use tenkai_app::ui::Button;
use tenkai_app::{fonts, theme};
use tenkai_core::api::transfers::cancel;

use super::Shell;
use crate::state::{AppState, Route, TransferRow, TransferState};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let theme = theme::current_for_app(cx);
    let now = Instant::now();
    keep_clock(cx);

    let s = state.read(cx);
    let mut stack = div().flex().flex_col().gap_2().w_full().max_w(px(520.));

    if s.transfers.is_empty() {
        stack = stack.child(
            div()
                .p_4()
                .rounded(theme.node_radius())
                .border_1()
                .border_color(theme.line)
                .bg(theme.raised)
                .text_sm()
                .text_color(theme.muted)
                .child("No transfers yet. Files you send or receive appear here while they cross."),
        );
    }

    // newest first, as the React stack showed them
    for row in s.transfers.iter().rev() {
        stack = stack.child(transfer_row(row, now, &theme, state, cx));
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(heading(
            &theme,
            Route::Transfers.title(),
            "Files in flight across the link, with speed, time left and the way back.",
        ))
        .child(stack)
        .into_any_element()
}

fn transfer_row(
    row: &TransferRow,
    now: Instant,
    theme: &theme::Theme,
    state: &Entity<AppState>,
    cx: &Context<Shell>,
) -> Div {
    let id = row.id as usize;
    let raw_id = row.id;
    let pct = if row.total > 0 {
        (row.done as f32 / row.total as f32).clamp(0.0, 1.0)
    } else {
        match row.state {
            TransferState::Sent | TransferState::Saved(_) => 1.0,
            _ => 0.0,
        }
    };
    let (status, failed) = status_line(row, now);
    let bar = if failed { theme.danger } else { theme.accent };
    let status_color = if failed { theme.danger } else { theme.muted };

    let action = if matches!(row.state, TransferState::Active) {
        Button::new(("cancel", id), "Cancel")
            .quiet()
            .small()
            .on_click(cx.listener(move |_this, _: &ClickEvent, _window, _cx| {
                cancel(raw_id);
            }))
            .render(theme)
            .into_any_element()
    } else {
        let entity = state.clone();
        Button::new(("dismiss", id), "✕")
            .quiet()
            .small()
            .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                entity.update(cx, |state, cx| {
                    state.dismiss_transfer(raw_id);
                    cx.notify();
                });
            }))
            .render(theme)
            .into_any_element()
    };

    let mut footer = div().flex().flex_row().items_center().gap_2().child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_xs()
            .text_color(status_color)
            .child(status),
    );

    if let TransferState::Saved(path) = &row.state {
        let path = path.clone();
        footer = footer.child(
            Button::new(("reveal", id), "Show in folder")
                .quiet()
                .small()
                .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                    cx.reveal_path(&path);
                }))
                .render(theme)
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_3p5()
        .rounded(theme.node_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.pop_shadow.clone())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(fonts::BODY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_sm()
                        .text_color(theme.fg)
                        .child(row.name.clone()),
                )
                .child(action),
        )
        .child(
            div()
                .h(px(6.))
                .w_full()
                .rounded_full()
                .overflow_hidden()
                .bg(theme.wash(0.10))
                .child(div().h_full().rounded_full().bg(bar).w(relative(pct))),
        )
        .child(footer)
}

fn status_line(row: &TransferRow, now: Instant) -> (String, bool) {
    match &row.state {
        TransferState::Failed(error) if error == "cancelled" => ("Cancelled".to_string(), false),
        TransferState::Failed(error) => (format!("Failed: {error}"), true),
        TransferState::Sent => (format!("Sent · {}", size(row.total)), false),
        TransferState::Saved(path) => {
            let folder = path
                .parent()
                .and_then(|parent| parent.file_name())
                .map(|name| name.to_string_lossy().into_owned());
            (
                folder.map_or_else(|| "Saved".to_string(), |folder| format!("Saved · {folder}")),
                false,
            )
        }
        TransferState::Active => {
            let mut parts = vec![format!(
                "{} {:.0}%",
                if row.outgoing { "Sending" } else { "Receiving" },
                progress(row) * 100.0
            )];
            let secs = now.saturating_duration_since(row.start).as_secs_f64();
            let rate = if secs > 0.3 && row.done > 0 {
                row.done as f64 / secs
            } else {
                0.0
            };
            if rate > 0.0 {
                parts.push(format!("{}/s", size(rate as u64)));
                if row.total > row.done {
                    parts.push(format!(
                        "{} left",
                        duration((row.total - row.done) as f64 / rate)
                    ));
                }
            }
            (parts.join(" · "), false)
        }
    }
}

fn progress(row: &TransferRow) -> f32 {
    if row.total > 0 {
        (row.done as f32 / row.total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// 1536 → "1.5 KB"; whole numbers above 10, one decimal below, as the React panel did.
fn size(bytes: u64) -> String {
    let mut unit = 0;
    let mut value = bytes as f64;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 10.0 && unit > 0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{} {}", value.round() as u64, UNITS[unit])
    }
}

fn duration(secs: f64) -> String {
    if secs < 60.0 {
        format!("{:.0} s", secs.max(1.0).ceil())
    } else {
        format!("{:.0} min", (secs / 60.0).ceil())
    }
}

fn heading(theme: &theme::Theme, title: &str, note: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_xl()
                .text_color(theme.fg)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted)
                .child(note.to_string()),
        )
}

/// One repaint a second while this screen is open, so "time left" follows the clock between
/// progress events. Started once per shell; a new window gets its own clock.
fn keep_clock(cx: &Context<Shell>) {
    thread_local! {
        static CLOCK: Cell<Option<EntityId>> = const { Cell::new(None) };
    }
    let id = cx.entity_id();
    if CLOCK.with(|clock| clock.get()) == Some(id) {
        return;
    }
    CLOCK.with(|clock| clock.set(Some(id)));
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{duration, size};

    #[test]
    fn sizes_and_durations_read_like_the_panel() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(15 * 1024 * 1024), "15 MB");
        assert_eq!(duration(1.2), "2 s");
        assert_eq!(duration(61.0), "2 min");
    }
}
