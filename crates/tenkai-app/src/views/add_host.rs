//! Add by IP: reach a device when discovery multicast is blocked (guest Wi-Fi, client isolation).
//!
//! The same row appears as a disclosure under Home's device list and as its own page; both use the
//! one field entity in this file, so a half-typed address survives switching between them.

use std::{
    cell::RefCell,
    net::{IpAddr, Ipv4Addr},
};

use gpui::prelude::*;
use gpui::{App, ClickEvent, Context, Div, Entity, Window, div, px};
use tenkai_core::Core;

use super::Shell;
use super::devices::{Snapshot, heading, palette, section};
use tenkai_app::fonts;
use tenkai_app::theme::Theme;
use tenkai_app::ui::{Button, Disclosure, TextInput};

use crate::state::{AppState, Route};

#[derive(Default)]
struct AddState {
    open: bool,
    input: Option<Entity<TextInput>>,
    error: Option<String>,
}

thread_local! {
    static ADD: RefCell<AddState> = RefCell::new(AddState::default());
}

pub fn render(state: &Entity<AppState>, cx: &mut Context<Shell>) -> gpui::AnyElement {
    let theme = palette(cx);
    let snap = Snapshot::read(state, cx);
    let input = input(state, cx);
    let value = input.read(cx).value().to_string();
    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(heading(
            Route::AddHost,
            "Tenkai by address, for networks that drop discovery multicast.",
            &theme,
        ))
        .child(
            section(
                "Reach a device by address",
                "Works when discovery is blocked, such as on guest Wi-Fi or a network that isolates clients.",
                &theme,
            )
            .child(form(state, &input, &value, &snap, &theme))
            .render(&theme),
        )
        .into_any_element()
}

/// Home's "Not showing up?" disclosure.
pub fn disclosure(
    state: &Entity<AppState>,
    cx: &mut Context<Shell>,
    theme: &Theme,
) -> gpui::AnyElement {
    let snap = Snapshot::read(state, cx);
    let open = ADD.with(|add| add.borrow().open);
    let input = input(state, cx);
    let value = input.read(cx).value().to_string();
    let toggle_state = state.clone();

    Disclosure::new("add-host", "Not showing up?", open)
        .on_toggle(move |open, _window, cx| {
            ADD.with(|add| add.borrow_mut().open = open);
            toggle_state.update(cx, |_, cx| cx.notify());
        })
        .child(
            div()
                .text_size(px(11.5))
                .line_height(px(18.))
                .text_color(theme.faint)
                .child(
                    "Reach a device by its address when discovery is blocked, such as on guest Wi-Fi or a network that isolates clients.",
                ),
        )
        .child(form(state, &input, &value, &snap, theme))
        .render(theme)
        .into_any_element()
}

/// The field entity is created on first paint; clearing it (after a successful add) drops it so the
/// next paint starts empty.
fn input(state: &Entity<AppState>, cx: &mut Context<Shell>) -> Entity<TextInput> {
    let existing = ADD.with(|add| add.borrow().input.clone());
    if let Some(input) = existing {
        return input;
    }
    let notify = state.clone();
    let input = cx.new(|cx| {
        TextInput::new("192.168.1.20", cx).on_change(move |_value, _window, cx| {
            notify.update(cx, |_, cx| cx.notify());
        })
    });
    ADD.with(|add| add.borrow_mut().input = Some(input.clone()));
    input
}

fn form(
    state: &Entity<AppState>,
    input: &Entity<TextInput>,
    value: &str,
    snap: &Snapshot,
    theme: &Theme,
) -> Div {
    let can_add = !value.trim().is_empty();
    let error = ADD.with(|add| add.borrow().error.clone());

    let field = input.clone();
    let add_state = state.clone();
    let add = Button::new("add-host-add", "Add")
        .quiet()
        .disabled(!can_add)
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let ip = field.read(cx).value().trim().to_string();
            if !ip.is_empty() {
                submit(add_state.clone(), ip, cx);
            }
        })
        .render(theme);

    let mut root = div().flex().flex_col().gap_2();
    root = root.child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(div().w(px(172.)).child(input.clone()))
            .child(add),
    );
    if !snap.ips.is_empty() {
        root = root.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .text_size(px(11.5))
                .text_color(theme.faint)
                .child("This device's address: ")
                .child(
                    div()
                        .font_family(fonts::BODY)
                        .text_color(theme.fg)
                        .child(ips_text(&snap.ips)),
                ),
        );
    }
    if let Some(error) = error {
        root = root.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.danger)
                .child(error),
        );
    }
    if !snap.hosts.is_empty() {
        let mut chips = div().mt_1().flex().flex_row().flex_wrap().gap_2();
        for (index, host) in snap.hosts.iter().enumerate() {
            chips = chips.child(host_chip(*host, index, state, theme));
        }
        root = root.child(chips);
    }
    root
}

fn ips_text(ips: &[Ipv4Addr]) -> String {
    ips.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn host_chip(host: IpAddr, index: usize, state: &Entity<AppState>, theme: &Theme) -> Div {
    let remove_state = state.clone();
    let remove = div()
        .id(gpui::ElementId::Name(format!("remove-host-{host}").into()))
        .flex()
        .items_center()
        .justify_center()
        .size(px(22.))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(theme.faint)
        .hover(|hover| hover.bg(theme.wash(0.08)).text_color(theme.danger))
        .child("×")
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let core = remove_state.read(cx).core.clone();
            core.remove_host(host);
            remove_state.update(cx, |state, cx| {
                state.sync();
                cx.notify();
            });
        });
    let _ = index;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .py_0p5()
        .pl_3()
        .pr_1()
        .rounded_full()
        .bg(theme.wash(0.06))
        .border_1()
        .border_color(theme.line)
        .text_size(px(11.5))
        .text_color(theme.muted)
        .child(host.to_string())
        .child(remove)
}

fn submit(state: Entity<AppState>, ip: String, cx: &mut App) {
    let core: std::sync::Arc<Core> = state.read(cx).core.clone();
    ADD.with(|add| add.borrow_mut().error = None);
    state.update(cx, |_, cx| cx.notify());
    cx.spawn(async move |cx| match core.add_host(ip).await {
        Ok(()) => {
            ADD.with(|add| {
                let mut add = add.borrow_mut();
                add.input = None;
                add.error = None;
            });
            state.update(cx, |state, cx| {
                state.sync();
                cx.notify();
            });
        }
        Err(error) => {
            ADD.with(|add| add.borrow_mut().error = Some(error));
            state.update(cx, |_, cx| cx.notify());
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_text_joins_addresses() {
        let ips = vec![Ipv4Addr::new(192, 168, 1, 20), Ipv4Addr::new(10, 0, 0, 4)];
        assert_eq!(ips_text(&ips), "192.168.1.20, 10.0.0.4");
    }
}
