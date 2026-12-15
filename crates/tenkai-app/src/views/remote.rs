//! Remote (S10): what this computer can use on one paired device — the viewer side of that device's
//! sharing switches. Ported from `src/Remote.tsx`: its sound, microphone, notification mirroring
//! and shared folder, plus the stops Core reports on its own.
//!
//! This is the "From <device>" column of the Devices tab's device panel. It acts on the
//! fingerprint the panel hands it; switching tiles switches the device.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::*;
use tenkai_app::fonts;
use tenkai_app::theme;
use tenkai_app::ui::{Button, Toggle};
use tenkai_core::Core;
use tenkai_core::audio::CABLE;

use super::Shell;
use super::cable_prompt;
use crate::state::AppState;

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

/// The device panel's "From <device>" slot: three sharing switches and the shared folder button.
pub fn controls(state: &Entity<AppState>, fingerprint: &str, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let theme = theme::current_for_app(cx);
    let mac = s.device.info.os == "macos";
    let panel = &s.remote;
    // switches only belong to the device they were turned on for
    let same_device = panel.device.as_deref() == Some(fingerprint);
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
    let busy = same_device && panel.busy;
    let error = same_device.then(|| panel.error.clone()).flatten();
    let error_row = error.as_deref().and_then(error_row);
    let caption = |text: &str| {
        div()
            .text_size(px(12.))
            .text_color(theme.danger)
            .font_family(fonts::BODY)
            .child(text.to_string())
    };
    // the cable that turns a played sound into a microphone for call apps
    let cable = CABLE.title;
    let cable_device = CABLE.device;
    let cable_url = CABLE.url;

    let mut column = div().flex().flex_col().gap(px(14.));

    for (i, (action, label)) in TOGGLES.into_iter().enumerate() {
        let entity = state.clone();
        let core = s.core.clone();
        let device = fingerprint.to_string();
        let mut toggle = Toggle::new(("remote-toggle", i), label, on_of(action))
            .disabled(busy)
            .on_change(move |want, _window, cx| {
                perform(
                    action,
                    want,
                    device.clone(),
                    entity.clone(),
                    core.clone(),
                    cx,
                );
            });
        if action == Action::Mic && mac {
            toggle = toggle.hint(format!(
                "In your call app, pick “{cable_device}” as the microphone"
            ));
        }
        let mut row = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(toggle.render(&theme));
        if error_row == Some(action)
            && let Some(error) = error.as_deref()
        {
            row = row.child(caption(error));
        }
        column = column.child(row);
    }

    column = column.child(
        Button::new("remote-share", "Open its shared folder")
            .secondary()
            .disabled(busy)
            .on_click({
                let entity = state.clone();
                let core = s.core.clone();
                let device = fingerprint.to_string();
                move |_, _, cx| {
                    perform(
                        Action::Share,
                        true,
                        device.clone(),
                        entity.clone(),
                        core.clone(),
                        cx,
                    );
                }
            })
            .render(&theme),
    );

    // an error that names no row (a lost link, the shared folder) sits at the bottom
    if let Some(error) = error.as_deref() {
        if error_row.is_none() || error_row == Some(Action::Share) {
            column = column.child(caption(error));
        }
        let needle = format!("needs {cable}");
        if error.contains(needle.as_str()) {
            let core = s.core.clone();
            let url = cable_url.to_string();
            column = column.child(
                Button::new("remote-get-cable", format!("Get {cable}"))
                    .quiet()
                    .small()
                    .on_click(move |_, _, _cx| {
                        let _ = core.open_url(url.clone());
                    })
                    .render(&theme),
            );
        }
    }

    column.into_any_element()
}

/// Which control a Core error belongs to, from its wording. Core's stops name the thing they
/// stopped ("The other computer stopped sharing its sound", "… isn't sharing notifications"), so
/// the caption can sit under that row. Unrecognised wording goes to the bottom of the column.
// ponytail: wording match, not a typed error; upgrade path is an `error_row` field on RemotePanel.
fn error_row(error: &str) -> Option<Action> {
    let error = error.to_lowercase();
    if error.contains("microphone") || error.contains("mic") {
        Some(Action::Mic)
    } else if error.contains("notification") || error.contains("mirror") {
        Some(Action::Mirror)
    } else if error.contains("sound") || error.contains("audio") {
        Some(Action::Sound)
    } else if error.contains("folder") || error.contains("file") || error.contains("share") {
        Some(Action::Share)
    } else {
        None
    }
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
            // The switch only connects when the cable call apps need is installed; otherwise the
            // dialog offers to install it, and this same call continues once it is.
            Action::Mic if want && crate::cable::supported() => {
                if c.mic_cable_installed().await == Ok(false) {
                    Err(CABLE.hint.to_string())
                } else {
                    c.set_mic(fp, want).await
                }
            }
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
        let mut auto_install = false;
        entity.update(cx, |state, cx| {
            // the pick may have changed while the call ran; then its result is for a device the
            // panel no longer shows
            if state.remote.device.as_deref() == Some(device.as_str()) {
                state.remote.busy = false;
                match result {
                    Ok(()) => match action {
                        Action::Sound => state.remote.sound = want,
                        Action::Mic => {
                            state.remote.mic = want;
                            // the switch's own success ends the cable dialog
                            state.cable = None;
                        }
                        Action::Mirror => state.remote.mirror = want,
                        Action::Share => {}
                    },
                    Err(error)
                        if action == Action::Mic
                            && crate::cable::supported()
                            && error == CABLE.hint =>
                    {
                        // a failed connect also reaches here (the cable vanished between the
                        // check and the call); treat it as the missing cable so the dialog can
                        // install it instead of showing a red caption
                        let setup = crate::cable::CableSetup::missing_after(state.cable.as_ref());
                        // Turning the switch on is the request: the download starts by itself.
                        // A canceled or failed install comes back to the dialog's own button.
                        auto_install = setup.stage == crate::cable::CableStage::Offer;
                        state.cable = Some(setup);
                    }
                    Err(error) => {
                        if action == Action::Mic {
                            // any other microphone failure ends a cable prompt; the caption under
                            // the switch says what went wrong
                            state.cable = None;
                        }
                        state.remote.error = Some(error);
                    }
                }
            }
            cx.notify();
        });
        if auto_install {
            cx.update(|cx| cable_prompt::start(&entity, cx));
        }
    })
    .detach();
}

/// Check the cable and turn the microphone on: the cable dialog's "Try again", its automatic
/// continue after an install, and nothing when the panel names no device.
pub(crate) fn turn_mic_on(state: &Entity<AppState>, cx: &mut App) {
    let (device, core) = {
        let s = state.read(cx);
        (s.remote.device.clone(), s.core.clone())
    };
    if let Some(device) = device {
        perform(Action::Mic, true, device, state.clone(), core, cx);
    }
}
