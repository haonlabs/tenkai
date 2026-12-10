//! Home: this computer, every Tenkai nearby, and the doors to the panels it hosts.
//!
//! The device list is `devices::devices_section`, the same component the Devices page uses. Add by
//! IP sits under it in a disclosure. Sharing and the panel links replace the React Home's stacked
//! areas, with each area now a route of its own in the shell's sidebar.

use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, Entity, FontWeight, Window, div, px};

use super::devices::{self, Snapshot, palette};
use super::{Shell, add_host};
use tenkai_app::fonts;
use tenkai_app::theme::Theme;
use tenkai_app::ui::Button;

use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &mut Context<Shell>) -> AnyElement {
    let theme = palette(cx);
    let snap = Snapshot::read(state, cx);
    let core = state.read(cx).core.clone();

    let mut root = div()
        .flex()
        .flex_col()
        .gap_6()
        .child(header(&snap, state, &theme));

    let mut devices_card = devices::section(
        "Devices",
        "Pair a computer, then place it around your screens.",
        &theme,
    )
    .child(devices::devices_section(&snap, state, &core, &theme, true))
    .child(add_host::disclosure(state, cx, &theme));
    if !snap.offline.is_empty() {
        devices_card = devices_card.child(
            div()
                .text_size(px(11.))
                .text_color(theme.faint)
                .child("Offline devices stay listed until you forget them. Tenkai wakes one that announced its network address."),
        );
    }
    root = root.child(devices_card.render(&theme));

    root = root.child(
        devices::section(
            "Sharing",
            "What this computer offers, and what has moved between devices.",
            &theme,
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(panel_link(
                    "sharing-link",
                    "Sharing",
                    Route::Sharing,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "clip-history-link",
                    "Clip history",
                    Route::ClipHistory,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "transfers-link",
                    "Transfers",
                    Route::Transfers,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "outbox-link",
                    "Outbox",
                    Route::Outbox,
                    state,
                    &theme,
                )),
        )
        .render(&theme),
    );

    root = root.child(
        devices::section(
            "Around this computer",
            "The desk map, the connection check, pointer feel, and what runs across the link.",
            &theme,
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(panel_link(
                    "calibrate-link",
                    "Calibrate",
                    Route::Calibrate,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "checks-link",
                    "Checks",
                    Route::Checks,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "marks-link",
                    "Marks",
                    Route::Mark,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "pointer-link",
                    "Pointer",
                    Route::Pointer,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "remote-link",
                    "Remote",
                    Route::Remote,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "pairing-link",
                    "Pairing",
                    Route::Pairing,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "portal-link",
                    "Portal",
                    Route::Portal,
                    state,
                    &theme,
                ))
                .child(panel_link(
                    "terminal-link",
                    "Terminal",
                    Route::Terminal,
                    state,
                    &theme,
                )),
        )
        .render(&theme),
    );

    if let Some(strip) = kvm_strip(&snap, &theme) {
        root = root.child(strip);
    }

    root.into_any_element()
}

fn header(snap: &Snapshot, state: &Entity<AppState>, theme: &Theme) -> Div {
    let about_state = state.clone();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(devices::self_mark(&snap.me.fingerprint, 38., theme))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(17.))
                        .text_color(theme.fg)
                        .child(snap.me.alias.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.muted)
                        .child("This computer"),
                ),
        )
        .child(
            Button::new("home-about", "About")
                .quiet()
                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                    about_state.update(cx, |state, cx| {
                        state.go(Route::About);
                        cx.notify();
                    });
                })
                .render(theme),
        )
}

fn panel_link(
    id: &'static str,
    label: &'static str,
    route: Route,
    state: &Entity<AppState>,
    theme: &Theme,
) -> AnyElement {
    let entity = state.clone();
    let hover = theme.wash(0.08);
    div()
        .id(id)
        .px_3()
        .py_1p5()
        .rounded_full()
        .bg(theme.wash(0.06))
        .border_1()
        .border_color(theme.line)
        .text_size(px(12.5))
        .text_color(theme.fg)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label)
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
            entity.update(cx, |state, cx| {
                state.go(route);
                cx.notify();
            });
        })
        .into_any_element()
}

/// The React app's bottom toast: crossing now, locked here, or why the move failed.
fn kvm_strip(snap: &Snapshot, theme: &Theme) -> Option<Div> {
    let (mark, text, tone) = if let Some(kvm) = &snap.kvm {
        let alias = snap
            .peers
            .iter()
            .find(|p| p.info.fingerprint == kvm.device)
            .map(|p| p.info.alias.clone())
            .unwrap_or_else(|| "the other device".into());
        let release = if cfg!(target_os = "macos") {
            "⌃⌥Esc"
        } else {
            "Ctrl Alt Esc"
        };
        (
            devices::mark(&kvm.device, devices::Mood::Happy, false, 26., theme),
            format!("Using {alias} · {release} to return"),
            theme.fg,
        )
    } else if snap.locked {
        let release = if cfg!(target_os = "macos") {
            "F14"
        } else {
            "Scroll Lock"
        };
        (
            devices::self_mark(&snap.me.fingerprint, 26., theme),
            format!("Pointer locked here · {release} to release"),
            theme.fg,
        )
    } else {
        let last = snap.notices.last()?;
        (
            devices::self_mark(&snap.me.fingerprint, 26., theme),
            last.clone(),
            theme.muted,
        )
    };

    Some(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .p_2()
            .pl_2()
            .pr_4()
            .rounded_full()
            .bg(theme.raised)
            .border_1()
            .border_color(theme.line)
            .shadow(theme.pop_shadow.clone())
            .child(mark)
            .child(div().text_size(px(12.5)).text_color(tone).child(text)),
    )
}
