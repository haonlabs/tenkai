//! Checks (S4): why the pointer may not cross, and what can be put right on this computer.
//!
//! The per-device "Troubleshoot" is Core's real walk (paired, heard, same protocol, controllable,
//! connection, cursor lock, portal, a crossing through the portal and back), ported from
//! `src/Pairing.tsx`. The permissions below are the one-time fixes `src/About.tsx` offered.
//! Colours come from the theme the shell resolves, so Aqua and Dark Aqua both work.

use gpui::prelude::*;
use gpui::{
    AnyElement, BorrowAppContext, ClickEvent, Context, Div, ElementId, Entity, FontWeight, div, px,
};
use tenkai_core::api::checks::Step;

use super::{
    Shell,
    pairing::{
        DiagnoseUi, StepState, ago, device_note, device_state, live_peer, run_core, state_badge,
        step_color, step_mark,
    },
};
use crate::state::AppState;
use tenkai_app::{
    fonts,
    theme::Theme,
    ui::{Button, Section},
};

/// The device panel's "Check connection" slot. P5 fills this in.
pub fn connection(
    _state: &Entity<AppState>,
    _fingerprint: &str,
    _cx: &Context<Shell>,
) -> AnyElement {
    div().into_any_element()
}

pub fn render(state: &Entity<AppState>, theme: &Theme, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let ui = cx.try_global::<DiagnoseUi>();

    let mut devices = div().flex().flex_col().gap(px(14.));
    if s.device.paired.is_empty() {
        devices = devices.child(
            div()
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(theme.muted)
                .child("No device is paired yet. Pair one from Home first; then this page can walk the whole crossing."),
        );
    }
    for (index, device) in s.device.paired.iter().enumerate() {
        let peer = live_peer(s, &device.fingerprint);
        let state_now = device_state(peer, true, &s.device.info);
        let os = peer.map_or("", |p| p.info.os.as_str());
        let wakeable = s.device.wakeable.iter().any(|fp| fp == &device.fingerprint);
        let running = matches!(
            ui.and_then(|ui| ui.steps.get(&device.fingerprint)),
            Some(StepState::Running)
        );

        let entity = state.clone();
        let core = s.core.clone();
        let fp = device.fingerprint.clone();
        let alias = device.alias.clone();

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(theme.node_radius())
            .bg(theme.wash(0.04))
            .border_1()
            .border_color(theme.line)
            .p(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(fonts::DISPLAY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .text_color(theme.fg)
                                    .child(device.alias.clone()),
                            )
                            .children(state_badge(state_now, theme))
                            .child(div().text_size(px(11.5)).text_color(theme.muted).child(
                                if os.is_empty() {
                                    "not heard".to_string()
                                } else {
                                    super::pairing::os_label(os).to_string()
                                },
                            )),
                    )
                    .child(
                        Button::new(
                            ElementId::NamedInteger("troubleshoot".into(), index as u64),
                            if running {
                                "Checking…"
                            } else {
                                "Troubleshoot"
                            },
                        )
                        .small()
                        .quiet()
                        .disabled(running)
                        .on_click(move |_event: &ClickEvent, _window, cx| {
                            cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                                ui.steps.insert(fp.clone(), StepState::Running);
                            });
                            let call = core.clone();
                            let target = fp.clone();
                            let key = fp.clone();
                            run_core(
                                cx,
                                core.clone(),
                                entity.clone(),
                                async move { call.troubleshoot(target).await },
                                move |_app, cx, steps| {
                                    cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                                        ui.steps.insert(key, StepState::Done(steps));
                                    });
                                },
                            );
                        })
                        .render(theme),
                    ),
            );

        if let Some(note) = device_note(
            state,
            &device.fingerprint,
            &device.alias,
            os,
            state_now,
            wakeable,
            theme,
            cx,
        ) {
            card = card.child(note);
        }

        match ui.and_then(|ui| ui.steps.get(&device.fingerprint)) {
            Some(StepState::Running) => {
                card = card.child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(18.))
                        .text_color(theme.muted)
                        .child(format!(
                            "Your cursor goes into {alias} for a moment and comes back."
                        )),
                );
            }
            Some(StepState::Done(steps)) => {
                card = card.child(steps_list(steps, theme));
            }
            None => {}
        }

        devices = devices.child(card);
    }

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .min_h_full()
        .bg(theme.ink)
        .text_color(theme.fg)
        .child(page_heading(theme))
        .child(
            Section::new("Paired devices")
                .subtitle("Every reason the cursor might not cross, then a real crossing through the portal.")
                .child(devices)
                .render(theme),
        )
        .child(own_permissions(state, theme, cx, ui))
        .into_any_element()
}

fn page_heading(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(24.))
                .text_color(theme.fg)
                .child("Checks"),
        )
        .child(
            div()
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(theme.muted)
                .child("Find why input or files don't get through, fix what can be fixed here, and copy a report if it still doesn't."),
        )
}

fn steps_list(steps: &[Step], theme: &Theme) -> Div {
    let mut list = div().flex().flex_col().gap(px(3.)).pt(px(2.));
    for step in steps {
        list = list.child(
            div()
                .flex()
                .gap(px(6.))
                .w_full()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(step_color(step.result, theme))
                .child(step_mark(step.result))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(format!("{}: {}", step.title, step.detail)),
                ),
        );
    }
    list
}

fn own_permissions(
    state: &Entity<AppState>,
    theme: &Theme,
    cx: &Context<Shell>,
    ui: Option<&DiagnoseUi>,
) -> Div {
    let mut section = Section::new("This computer")
        .subtitle("What has to be allowed once, on this side of the link.");

    #[cfg(target_os = "macos")]
    {
        let allowed = state.read(cx).device.info.controllable;
        let fixing = ui.and_then(|ui| ui.fixing) == Some("accessibility");
        let entity = state.clone();
        let button = Button::new(
            ElementId::Name("allow-accessibility".into()),
            if fixing {
                "Opening…"
            } else {
                "Open Accessibility settings"
            },
        )
        .quiet()
        .disabled(fixing)
        .on_click(move |_event: &ClickEvent, _window, cx| {
            cx.update_default_global::<DiagnoseUi, _>(|ui, _| ui.fixing = Some("accessibility"));
            let result = tenkai_core::platform::allow_input();
            cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                ui.fixing = None;
                ui.fix = Some(match &result {
                    Ok(()) => (
                        true,
                        "Turn Tenkai on in the list, then come back here.".into(),
                    ),
                    Err(error) => (false, error.clone()),
                });
            });
            entity.update(cx, |_, cx| cx.notify());
        })
        .render(theme);

        section = section.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .text_color(theme.fg)
                        .child("Mouse and keyboard"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(theme.muted)
                        .child("Another device can move the cursor and type here only when Tenkai is allowed under Accessibility. macOS forgets that after every Tenkai update."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(if allowed { theme.muted } else { theme.danger })
                                .child(if allowed { "Allowed now." } else { "Not allowed: input from other devices is off." }),
                        )
                        .child(button),
                ),
        );
    }

    #[cfg(target_os = "windows")]
    {
        section = section.child(windows_firewall(state, cx, theme, ui));
        section = section.child(windows_lock_screen(state, cx, theme, ui));
    }

    if let Some((ok, message)) = ui.and_then(|ui| ui.fix.as_ref()) {
        section = section.child(
            div()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(if *ok { theme.muted } else { theme.danger })
                .child(message.clone()),
        );
    }

    let crossing = match tenkai_core::last_crossing() {
        Some((reason, at)) => format!("Last failed crossing, {}: {reason}", ago(at)),
        None => "No crossing has failed since this Tenkai started.".to_string(),
    };
    section
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .pt(px(10.))
                .border_t_1()
                .border_color(theme.line)
                .child(
                    div()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .text_color(theme.fg)
                        .child("Last crossing"),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .child(crossing),
                ),
        )
        .render(theme)
}

/// Windows: the inbound firewall rule on every profile, which is a one-time UAC prompt.
#[cfg(target_os = "windows")]
fn windows_firewall(
    state: &Entity<AppState>,
    cx: &Context<Shell>,
    theme: &Theme,
    ui: Option<&DiagnoseUi>,
) -> Div {
    let status = ui.and_then(|ui| ui.firewall.clone());
    let fixing = ui.and_then(|ui| ui.fixing) == Some("firewall");
    let text = match &status {
        Some(Ok(state)) => match state.as_str() {
            "allowed" => "Allow on every network profile.".to_string(),
            "blocked" => "A Windows Firewall rule blocks Tenkai; allowing replaces it.".to_string(),
            _ => "No inbound rule yet; Windows may ask on the private network only.".to_string(),
        },
        Some(Err(error)) => error.clone(),
        None => "Status not read yet.".to_string(),
    };

    let entity = state.clone();
    let core = state.read(cx).core.clone();
    let check_entity = state.clone();
    let check_core = core.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.))
                .text_color(theme.fg)
                .child("Network"),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(theme.muted)
                .child("Other computers can't find this one, or can't move over? Windows Firewall may be blocking Tenkai on this network."),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.muted)
                .child(text),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    Button::new(ElementId::Name("firewall-check".into()), "Check")
                        .small()
                        .quiet()
                        .on_click(move |_event: &ClickEvent, _window, cx| {
                            let call = check_core.clone();
                            run_core(
                                cx,
                                check_core.clone(),
                                check_entity.clone(),
                                async move {
                                    let firewall = call.firewall_status().await;
                                    let lock = call.lock_screen(None).await;
                                    (firewall, lock)
                                },
                                |_app, cx, (firewall, lock)| {
                                    cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                                        ui.firewall = Some(firewall);
                                        ui.lock = Some(lock);
                                    });
                                },
                            );
                        })
                        .render(theme),
                )
                .child(
                    Button::new(ElementId::Name("firewall-allow".into()), if fixing { "Allowing…" } else { "Allow through Windows Firewall" })
                        .small()
                        .quiet()
                        .disabled(fixing)
                        .on_click(move |_event: &ClickEvent, _window, cx| {
                            cx.update_default_global::<DiagnoseUi, _>(|ui, _| ui.fixing = Some("firewall"));
                            let call = core.clone();
                            run_core(
                                cx,
                                core.clone(),
                                entity.clone(),
                                async move { call.allow_firewall().await },
                                |_app, cx, result| {
                                    cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                                        ui.fixing = None;
                                        ui.fix = Some(match result {
                                            Ok(()) => (true, "Windows Firewall now allows Tenkai.".into()),
                                            Err(error) => (false, error),
                                        });
                                    });
                                },
                            );
                        })
                        .render(theme),
                ),
        )
}

/// Windows: the small service that lets a paired keyboard type on the lock screen.
#[cfg(target_os = "windows")]
fn windows_lock_screen(
    state: &Entity<AppState>,
    cx: &Context<Shell>,
    theme: &Theme,
    ui: Option<&DiagnoseUi>,
) -> Div {
    let installed = ui.and_then(|ui| ui.lock.clone());
    let fixing = ui.and_then(|ui| ui.fixing) == Some("lock");
    let (label, detail): (&str, String) = match &installed {
        Some(Ok(true)) => (
            "Turn off",
            "On: a paired device can type on the lock screen.".to_string(),
        ),
        Some(Ok(false)) => (
            "Turn on",
            "Off: only this computer's own keyboard can type there.".to_string(),
        ),
        Some(Err(error)) => ("Turn on", error.clone()),
        None => (
            "Turn on",
            "Status not read yet; press Check above.".to_string(),
        ),
    };
    let on = matches!(installed, Some(Ok(true)));
    let entity = state.clone();
    let core = state.read(cx).core.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(10.))
        .border_t_1()
        .border_color(theme.line)
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.))
                .text_color(theme.fg)
                .child("Lock screen"),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(theme.muted)
                .child("Let paired devices use this computer's lock screen too, so you can type its password from the other keyboard. This adds a small Windows service and asks for an administrator once; administrator prompts still need this computer's own mouse."),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.muted)
                .child(detail),
        )
        .child(
            Button::new(ElementId::Name("lock-screen-toggle".into()), if fixing { "Working…" } else { label })
                .small()
                .quiet()
                .disabled(fixing)
                .on_click(move |_event: &ClickEvent, _window, cx| {
                    cx.update_default_global::<DiagnoseUi, _>(|ui, _| ui.fixing = Some("lock"));
                    let call = core.clone();
                    run_core(
                        cx,
                        core.clone(),
                        entity.clone(),
                        async move { call.lock_screen(Some(!on)).await },
                        |_app, cx, result| {
                            cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                                ui.fixing = None;
                                match result {
                                    Ok(now) => ui.lock = Some(Ok(now)),
                                    Err(error) => ui.fix = Some((false, error)),
                                }
                            });
                        },
                    );
                })
                .render(theme),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_marks_name_each_outcome() {
        assert_eq!(step_mark("ok"), "✓");
        assert_eq!(step_mark("fixed"), "↻");
        assert_eq!(step_mark("failed"), "✕");
    }

    #[test]
    fn durations_read_as_seconds_then_minutes() {
        assert_eq!(ago(std::time::Duration::from_secs(9)), "9 s ago");
        assert_eq!(ago(std::time::Duration::from_secs(125)), "2 min ago");
    }
}
