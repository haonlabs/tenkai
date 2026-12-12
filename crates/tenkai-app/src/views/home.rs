//! The tab shell: this computer's header row, the three tab pills, About, and the tab body.
//!
//! There is no sidebar. Devices hosts the device list and the add-by-IP disclosure; Feel holds the
//! pointer and edge-light cards; Sharing holds what this computer shares and the clipboard. The
//! floating transfer card and the using/locked pill are drawn by the shell over every tab.

use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, Entity, FontWeight, Window, div, px};

use super::devices::{self, Snapshot, palette};
use super::{Shell, clip_history, pointer, portal, sharing};
use tenkai_app::fonts;
use tenkai_app::theme::Theme;
#[cfg(target_os = "macos")]
use tenkai_app::ui::Button;
use tenkai_app::ui::Toggle;

use crate::state::{AppState, Sheet, Tab};

pub fn render(state: &Entity<AppState>, window: &Window, cx: &mut Context<Shell>) -> AnyElement {
    let theme = palette(cx);
    let snap = Snapshot::read(state, cx);
    let core = state.read(cx).core.clone();
    let tab = state.read(cx).tab;

    let body = match tab {
        Tab::Devices => div()
            .flex()
            .flex_col()
            .gap_4()
            .child(devices::devices_section(
                &snap, state, &core, &theme, window, cx,
            ))
            .into_any_element(),
        Tab::Feel => div()
            .flex()
            .flex_row()
            .items_start()
            .gap_4()
            .child(pointer::render(state, cx))
            .child(portal::render(state, &theme, cx))
            .into_any_element(),
        Tab::Sharing => div()
            .flex()
            .flex_row()
            .items_start()
            .gap_4()
            .child(sharing::render(state, cx))
            .child(clip_history::render(state, &theme, cx))
            .into_any_element(),
    };

    div()
        .flex()
        .flex_col()
        .child(header(&snap, state, tab, &theme, cx))
        .when_some(
            access_card(state.read(cx).input_access, &theme),
            |el, card| el.child(div().pt(px(16.)).child(card)),
        )
        .child(div().pt(px(20.)).child(body))
        .into_any_element()
}

/// The card shown on every tab until macOS lets Tenkai move the pointer and type. Access is
/// polled while the card is up, so it clears itself the moment the switch is turned on.
#[cfg(target_os = "macos")]
fn access_card(granted: bool, theme: &Theme) -> Option<Div> {
    if granted {
        return None;
    }
    let allow = Button::new("home-allow-accessibility", "Open System Settings")
        .on_click(|_: &ClickEvent, _: &mut Window, _: &mut gpui::App| {
            // shows the system prompt (adds Tenkai to the list) and opens the Accessibility pane
            if let Err(e) = tenkai_core::platform::allow_input() {
                log::warn!("opening System Settings failed: {e}");
            }
        })
        .render(theme);
    Some(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(14.))
            .p(px(16.))
            .rounded(theme.card_radius())
            .bg(theme.raised)
            .border_1()
            .border_color(theme.line)
            .shadow(theme.card_shadow.clone())
            .child(
                div()
                    .size(px(8.))
                    .rounded_full()
                    .bg(theme.accent)
                    .flex_none(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .font_family(fonts::DISPLAY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .text_color(theme.fg)
                            .child("Turn on Tenkai in Accessibility"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(theme.muted)
                            .child(
                                "macOS lets Tenkai move the pointer and type here only after you \
                                 turn it on in System Settings → Privacy & Security → Accessibility. \
                                 After an update, turn it back on; this card goes away by itself \
                                 once it is on.",
                            ),
                    ),
            )
            .child(allow),
    )
}

#[cfg(not(target_os = "macos"))]
fn access_card(_granted: bool, _theme: &Theme) -> Option<Div> {
    None
}

fn header(
    snap: &Snapshot,
    state: &Entity<AppState>,
    tab: Tab,
    theme: &Theme,
    cx: &mut Context<Shell>,
) -> Div {
    let update = state.read(cx).update.is_some();
    let about_state = state.clone();
    let hover = theme.fg;
    let mut about = div().relative().child(
        div()
            .id("home-about")
            .px_3()
            .py_1p5()
            .rounded_full()
            .text_size(px(14.))
            .text_color(theme.muted)
            .cursor_pointer()
            .hover(move |s| s.text_color(hover))
            .child("About")
            .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                about_state.update(cx, |state, cx| {
                    state.open(Sheet::About);
                    cx.notify();
                });
            }),
    );
    if update {
        about = about.child(
            div()
                .absolute()
                .top(px(5.))
                .right(px(7.))
                .size(px(6.))
                .rounded_full()
                .bg(theme.accent),
        );
    }

    div()
        .h(px(40.))
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_none()
                .max_w(px(260.))
                .gap_3()
                .child(devices::self_mark(&snap.me.fingerprint, 34., theme))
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
                                .text_size(px(15.))
                                .text_color(theme.fg)
                                .child(snap.me.alias.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .child("This computer"),
                        ),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_5()
                .child(tabs(state, tab, theme, cx))
                .child(pause_switch(state, theme, cx)),
        )
        .child(div().flex_1())
        .child(about)
}

/// The header's Pause switch: one manual pause for the whole app, saved across restarts.
fn pause_switch(
    state: &Entity<AppState>,
    theme: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let paused = state.read(cx).paused;
    let entity = state.clone();
    Toggle::new("header-pause", "Pause", paused)
        .on_change(move |on, _window, cx| {
            entity.update(cx, |state, cx| {
                state.set_paused(on);
                cx.notify();
            });
        })
        .render(theme)
}

fn tabs(state: &Entity<AppState>, current: Tab, theme: &Theme, cx: &mut Context<Shell>) -> Div {
    let mut row = div().flex().flex_row().items_center().gap_2();
    for (index, tab) in Tab::ALL.into_iter().enumerate() {
        let selected = tab == current;
        let entity = state.clone();
        let hover = theme.fg;
        row = row.child(
            div()
                .id(("tab", index))
                .flex()
                .items_center()
                .h(px(32.))
                .px(px(14.))
                .rounded_full()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(selected, |d| d.bg(theme.fg).text_color(theme.ink))
                .when(!selected, |d| {
                    d.bg(theme.wash(0.06))
                        .text_color(theme.muted)
                        .hover(move |s| s.text_color(hover))
                })
                .child(tab.label())
                .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                    entity.update(cx, |state, cx| {
                        state.show(tab);
                        cx.notify();
                    });
                })),
        );
    }
    row
}

/// The React app's bottom toast: crossing now, locked here, or why the move failed.
/// The shell pins it 20 px from the bottom over every tab.
pub fn kvm_strip(snap: &Snapshot, theme: &Theme) -> Option<Div> {
    let (mark, text, tone) = if snap.paused {
        (
            devices::self_mark(&snap.me.fingerprint, 26., theme),
            if snap.pause_reason == Some(tenkai_core::PauseReason::Auto) {
                "Paused for a full-screen game · Resume".to_string()
            } else {
                "Paused".to_string()
            },
            theme.fg,
        )
    } else if let Some(kvm) = &snap.kvm {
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
            .max_w_full()
            .rounded_full()
            .bg(theme.raised)
            .border_1()
            .border_color(theme.line)
            .shadow(theme.pop_shadow.clone())
            .child(mark)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .text_color(tone)
                    .child(text),
            ),
    )
}
