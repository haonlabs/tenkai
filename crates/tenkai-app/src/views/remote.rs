//! Remote (S10): what this computer can use on one paired device — the viewer side of that device's
//! sharing switches. Ported from `src/Remote.tsx`: its sound, microphone, notification mirroring,
//! shared folder and terminal, plus the stops Core reports on its own.
//!
//! The panel acts on one paired device at a time. Unlike React's copy (mounted under the selected
//! device on Home), the GPUI shell gives it its own page, so the device picker lives here.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::*;
use tenkai_app::fonts;
use tenkai_app::theme::{self, Theme};
use tenkai_app::ui::{Button, Section, Toggle};
use tenkai_core::{Core, settings::PairedDevice};

use super::{Shell, link, page_heading};
use crate::state::{AppState, Sheet, Tab};

/// One Core call the panel can make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Sound,
    Mic,
    Mirror,
    Share,
}

/// The three switches, in React's order.
const TOGGLES: [(Action, &str); 3] = [
    (Action::Sound, "Play its sound here"),
    (Action::Mic, "Use its microphone"),
    (Action::Mirror, "Show its notifications here"),
];

/// The device panel's "From <device>" slot. P4 fills this in.
pub fn controls(
    _state: &Entity<AppState>,
    _fingerprint: &str,
    _cx: &Context<Shell>,
) -> AnyElement {
    div().into_any_element()
}

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let theme = theme::current_for_app(cx);
    let mac = s.device.info.os == "macos";
    let target = target_device(s);
    let chosen = target
        .as_deref()
        .and_then(|fp| s.device.paired.iter().find(|p| p.fingerprint == fp));

    let mut page = div().flex().flex_col().gap_4().child(page_heading(
        "Remote",
        "S10",
        "What this computer can use on a paired device, when that device shares it.",
        &theme,
    ));

    if s.device.paired.is_empty() {
        page = page.child(
            Section::new("Remote")
                .child(note(
                    "Nothing to use yet. Pair a device first; this panel then shows its sound, microphone, notifications and shared folder.",
                    &theme,
                ))
                .child(link(state, Tab::Devices, "Pair a device", &theme, cx))
                .render(&theme),
        );
        return page.into_any_element();
    }

    // With more than one pairing, pick the device the panel acts on.
    if s.device.paired.len() > 1 {
        page = page.child(device_picker(
            &s.device.paired,
            target.as_deref(),
            state,
            &theme,
        ));
    }

    let alias = chosen.map_or_else(|| "that device".to_string(), |p| p.alias.clone());
    let panel = &s.remote;
    // switches only belong to the device they were turned on for
    let same_device = panel.device.as_deref() == target.as_deref();
    let (sound, mic, mirror) = if same_device {
        (panel.sound, panel.mic, panel.mirror)
    } else {
        (false, false, false)
    };
    let on_of = |action: Action| match action {
        Action::Sound => sound,
        Action::Mic => mic,
        Action::Mirror => mirror,
        Action::Share => false,
    };
    // the virtual cable that turns a played sound into a microphone for call apps
    let (cable, cable_device, cable_url) = if mac {
        (
            "BlackHole",
            "BlackHole 2ch",
            "https://existential.audio/blackhole/",
        )
    } else {
        ("VB-CABLE", "CABLE Output", "https://vb-audio.com/Cable/")
    };

    let mut toggles = div().flex().flex_col().gap_5();
    for (i, (action, label)) in TOGGLES.into_iter().enumerate() {
        let entity = state.clone();
        let core = s.core.clone();
        let device = target.clone();
        let mut toggle = Toggle::new(("remote-toggle", i), label, on_of(action))
            .disabled(panel.busy || device.is_none())
            .on_change(move |want, _window, cx| {
                if let Some(device) = device.clone() {
                    perform(action, want, device, entity.clone(), core.clone(), cx);
                }
            });
        if action == Action::Mic {
            toggle = toggle.hint(format!(
                "In your call app, pick “{cable_device}” as the microphone"
            ));
        }
        toggles = toggles.child(toggle.render(&theme));
    }

    let mut actions = div().flex().flex_row().flex_wrap().gap_1().mt_5();
    {
        let entity = state.clone();
        let core = s.core.clone();
        let device = target.clone();
        actions = actions.child(
            Button::new("remote-share", "Open its shared folder")
                .quiet()
                .disabled(panel.busy || device.is_none())
                .on_click(move |_, _window, cx| {
                    if let Some(device) = device.clone() {
                        perform(
                            Action::Share,
                            true,
                            device,
                            entity.clone(),
                            core.clone(),
                            cx,
                        );
                    }
                })
                .render(&theme),
        );
    }
    {
        let entity = state.clone();
        let device = target.clone();
        actions = actions.child(
            Button::new("remote-terminal", "Open a terminal")
                .quiet()
                .on_click(move |_, _, cx| {
                    let device = device.clone();
                    entity.update(cx, |state, cx| {
                        // T1's page has no picker of its own yet; leave the panel pointed at this device
                        if let Some(device) = device {
                            state.remote.select(&device);
                        }
                        state.open(Sheet::Terminal);
                        cx.notify();
                    });
                })
                .render(&theme),
        );
    }

    let error = same_device.then(|| panel.error.clone()).flatten();
    let mut section = Section::new(format!("From {alias}"))
        .subtitle(format!(
            "Works when {alias} shares it (Tenkai there → This computer shares)."
        ))
        .child(toggles)
        .child(actions);
    if let Some(error) = error {
        let needle = format!("needs {cable}");
        let offers_cable = error.contains(needle.as_str());
        let mut alert = div()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .mt_3()
            .text_sm()
            .text_color(theme.danger)
            .font_family(fonts::BODY)
            .child(error);
        if offers_cable {
            let core = s.core.clone();
            let url = cable_url.to_string();
            alert = alert.child(
                Button::new("remote-get-cable", format!("Get {cable}"))
                    .quiet()
                    .small()
                    .on_click(move |_, _, _cx| {
                        let _ = core.open_url(url.clone());
                    })
                    .render(&theme),
            );
        }
        section = section.child(alert);
    }

    page.child(section.render(&theme)).into_any_element()
}

/// The device the panel acts on: its last pick while that is still paired, else the first pairing.
fn target_device(state: &AppState) -> Option<String> {
    let paired = &state.device.paired;
    state
        .remote
        .device
        .clone()
        .filter(|fp| paired.iter().any(|p| p.fingerprint == *fp))
        .or_else(|| paired.first().map(|p| p.fingerprint.clone()))
}

fn device_picker(
    paired: &[PairedDevice],
    target: Option<&str>,
    state: &Entity<AppState>,
    theme: &Theme,
) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.faint)
                .font_family(fonts::BODY)
                .child("Device"),
        );
    for (i, device) in paired.iter().enumerate() {
        let entity = state.clone();
        let fingerprint = device.fingerprint.clone();
        let active = target == Some(device.fingerprint.as_str());
        let mut chip = Button::new(("remote-device", i), device.alias.clone()).small();
        chip = if active { chip.accent() } else { chip.quiet() };
        row = row.child(
            chip.on_click(move |_, _, cx| {
                entity.update(cx, |state, cx| {
                    state.remote.select(&fingerprint);
                    cx.notify();
                });
            })
            .render(theme),
        );
    }
    row
}

/// Run one Core call off the UI thread, then put the switch back on the panel. While it runs the
/// panel is busy so a second press cannot race the first.
fn perform(
    action: Action,
    want: bool,
    device: String,
    entity: Entity<AppState>,
    core: Arc<Core>,
    cx: &mut App,
) {
    entity.update(cx, |state, cx| {
        state.remote.select(&device);
        state.remote.busy = true;
        state.remote.error = None;
        cx.notify();
    });

    // the Core call awaits network and audio I/O, so it belongs on Core's tokio runtime; the
    // one-shot brings only the result back to the UI
    let (tx, rx) = tokio::sync::oneshot::channel();
    let c = core.clone();
    let fp = device.clone();
    core.handle().spawn(async move {
        let result = match action {
            Action::Sound => c.set_listening(fp, want).await,
            Action::Mic => c.set_mic(fp, want).await,
            Action::Mirror => c.set_mirroring(fp, want).await,
            Action::Share => c.open_share(fp).await.map(drop),
        };
        let _ = tx.send(result);
    });

    cx.spawn(async move |cx| {
        let result = rx
            .await
            .unwrap_or_else(|_| Err("Tenkai closed before that finished".into()));
        entity.update(cx, |state, cx| {
            // the pick may have changed while the call ran; then its result is for a device the
            // panel no longer shows
            if state.remote.device.as_deref() == Some(device.as_str()) {
                state.remote.busy = false;
                match result {
                    Ok(()) => match action {
                        Action::Sound => state.remote.sound = want,
                        Action::Mic => state.remote.mic = want,
                        Action::Mirror => state.remote.mirror = want,
                        Action::Share => {}
                    },
                    Err(error) => state.remote.error = Some(error),
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn note(text: &'static str, theme: &Theme) -> Div {
    div()
        .text_sm()
        .text_color(theme.muted)
        .font_family(fonts::BODY)
        .child(text)
}
