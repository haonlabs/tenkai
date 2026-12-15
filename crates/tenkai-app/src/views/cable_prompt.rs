//! The virtual-cable dialog: when the microphone switch is turned on and BlackHole (macOS) or
//! VB-CABLE (Windows) is missing, this offers to download and install it, shows the download and
//! the administrator prompt, and turns the microphone on once the cable is there.
//!
//! The install itself lives in `crate::cable`; this file only paints its state (`AppState::cable`)
//! and starts the worker. While it is showing, the dialog is the last child of the shell, over the
//! tabs, like a pairing request.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::prelude::*;
use gpui::*;
use tenkai_app::fonts;
use tenkai_app::theme::Theme;
use tenkai_app::ui::{Button, Modal, Progress};
use tenkai_core::audio::CABLE;

use super::Shell;
use super::remote;
use crate::cable::{self, CableSetup, CableStage, Failure, Outcome};
use crate::state::AppState;

/// What the worker thread leaves behind for the UI to pick up.
#[derive(Default)]
struct Shared {
    stage: CableStage,
    done: u64,
    total: Option<u64>,
    result: Option<Result<Outcome, Failure>>,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// The dialog, when a cable install is being offered, run, or waiting on a restart.
pub fn modal(state: &Entity<AppState>, theme: &Theme, cx: &Context<Shell>) -> Option<AnyElement> {
    let setup = state.read(cx).cable.clone()?;
    let mac = cfg!(target_os = "macos");
    let title = "Use another computer's microphone";

    let close_entity = state.clone();
    let close = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        if close_entity
            .read(cx)
            .cable
            .as_ref()
            .is_some_and(CableSetup::is_busy)
        {
            cable::cancel();
        }
        close_entity.update(cx, |state, cx| {
            state.cable = None;
            cx.notify();
        });
    };

    let mut modal = Modal::new("cable-modal", title).width(420.).on_close(close);

    match setup.stage {
        CableStage::Offer => {
            let install = {
                let entity = state.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| start(&entity, cx)
            };
            let core = state.read(cx).core.clone();
            let size = if mac { "about 100 KB" } else { "about 1.3 MB" };
            let permission = if mac {
                "macOS asks for your administrator password to install it."
            } else {
                "Windows asks for permission (UAC); press “Install Driver” in the VB-CABLE setup window."
            };
            let close_button = {
                let entity = state.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |state, cx| {
                        state.cable = None;
                        cx.notify();
                    });
                }
            };
            modal = modal
                .body(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(paragraph(
                            theme,
                            "Tenkai plays the other computer's microphone into a virtual audio cable, and your call app picks that cable as its microphone. This computer doesn't have one yet.",
                        ))
                        .child(paragraph(
                            theme,
                            &format!(
                                "1. Tenkai downloads {} from the vendor's website ({size}) and checks it before opening it.",
                                CABLE.title
                            ),
                        ))
                        .child(paragraph(theme, &format!("2. {permission}")))
                        .child(paragraph(
                            theme,
                            &format!(
                                "3. In your call app, pick “{}” as the microphone.",
                                CABLE.device
                            ),
                        )),
                )
                .footer(
                    Button::new("cable-close", "Not now")
                        .quiet()
                        .on_click(close_button)
                        .render(theme),
                )
                .footer(
                    Button::new("cable-manual", "Download it yourself")
                        .quiet()
                        .on_click(move |_, _, _cx| {
                            let _ = core.open_url(CABLE.url.to_string());
                        })
                        .render(theme),
                )
                .footer(
                    Button::new("cable-install", format!("Install {}", CABLE.title))
                        .on_click(install)
                        .render(theme),
                );
        }
        CableStage::Downloading => {
            let mut bar = Progress::new(
                "cable-progress",
                format!("Downloading {}…", CABLE.title),
                setup.percent().unwrap_or(0.08),
            )
            .on_cancel(|_, _, _| cable::cancel());
            if let Some(percent) = setup.percent() {
                bar = bar.detail(format!("{:.0}%", percent * 100.0));
            }
            modal = modal.body(bar.render(theme)).body(paragraph(
                theme,
                if mac {
                    "Tenkai checks the download against a pinned fingerprint, then macOS asks for your administrator password to install it."
                } else {
                    "Tenkai checks the download against a pinned fingerprint, then Windows asks for permission (UAC) to run the VB-CABLE setup."
                },
            ));
        }
        CableStage::Verifying => {
            modal = modal
                .body(paragraph(
                    theme,
                    &format!("Checking the downloaded {}…", CABLE.title),
                ))
                .body(paragraph(
                    theme,
                    "Nothing is opened unless it matches the copy Tenkai expects.",
                ));
        }
        CableStage::Installing => {
            let text = if mac {
                "Type your administrator password in the macOS prompt to let the installer add BlackHole. This can take a moment."
            } else {
                "Allow the VB-CABLE setup in the Windows prompt (UAC), then press “Install Driver” in its window."
            };
            modal = modal.body(paragraph(theme, text)).body(paragraph(
                theme,
                &format!(
                    "Afterwards, pick “{}” as the microphone in your call app.",
                    CABLE.device
                ),
            ));
        }
        CableStage::NeedsRestart => {
            let retry = {
                let entity = state.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    remote::turn_mic_on(&entity, cx);
                }
            };
            let close_button = {
                let entity = state.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |state, cx| {
                        state.cable = None;
                        cx.notify();
                    });
                }
            };
            let restart = if mac { "this Mac" } else { "Windows" };
            modal = modal
                .body(paragraph(
                    theme,
                    &format!(
                        "{} is installed, but this computer needs a restart before call apps can see “{}”. Restart {restart}, then press “Check again” or turn the microphone switch on again.",
                        CABLE.title, CABLE.device
                    ),
                ))
                .footer(
                    Button::new("cable-restart-close", "Close")
                        .quiet()
                        .on_click(close_button)
                        .render(theme),
                )
                .footer(
                    Button::new("cable-restart-retry", "Check again")
                        .on_click(retry)
                        .render(theme),
                );
        }
        CableStage::Failed => {
            let retry = {
                let entity = state.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| start(&entity, cx)
            };
            let core = state.read(cx).core.clone();
            let close_button = {
                let entity = state.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |state, cx| {
                        state.cable = None;
                        cx.notify();
                    });
                }
            };
            let error = setup.error.unwrap_or_default();
            modal = modal
                .body(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(theme.danger)
                        .child(format!("Couldn't install {}. {error}", CABLE.title)),
                )
                .body(paragraph(
                    theme,
                    &format!(
                        "You can also install {} yourself from {} and then press “Try again”.",
                        CABLE.title, CABLE.url
                    ),
                ))
                .footer(
                    Button::new("cable-failed-close", "Close")
                        .quiet()
                        .on_click(close_button)
                        .render(theme),
                )
                .footer(
                    Button::new("cable-failed-manual", "Download it yourself")
                        .quiet()
                        .on_click(move |_, _, _cx| {
                            let _ = core.open_url(CABLE.url.to_string());
                        })
                        .render(theme),
                )
                .footer(
                    Button::new("cable-failed-retry", "Try again")
                        .on_click(retry)
                        .render(theme),
                );
        }
    }

    Some(modal.render(theme).into_any_element())
}

fn paragraph(theme: &Theme, text: &str) -> AnyElement {
    div()
        .font_family(fonts::BODY)
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(theme.muted)
        .child(text.to_string())
        .into_any_element()
}

/// Download, verify and run the installer on a worker thread while the dialog polls its progress.
/// A success that leaves the cable visible continues straight into turning the microphone on.
///
/// The switch starts this by itself the first time it finds the cable missing; the dialog's own
/// button only retries after the user canceled or an install failed.
pub(crate) fn start(state: &Entity<AppState>, cx: &mut App) {
    if state
        .read(cx)
        .cable
        .as_ref()
        .is_some_and(CableSetup::is_busy)
    {
        return;
    }
    state.update(cx, |state, cx| {
        state.cable = Some(CableSetup::busy(CableStage::Downloading));
        cx.notify();
    });

    let shared = Arc::new(Mutex::new(Shared::default()));
    let worker = shared.clone();
    std::thread::spawn(move || {
        let mut progress = |stage: CableStage, done: u64, total: Option<u64>| {
            let mut s = lock(&worker);
            s.stage = stage;
            s.done = done;
            s.total = total;
        };
        let result = cable::install(&mut progress);
        lock(&worker).result = Some(result);
    });

    let entity = state.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let (stage, done, total, result) = {
                let s = lock(&shared);
                (s.stage, s.done, s.total, s.result.clone())
            };
            let finished = result.is_some();
            let mut enable_mic = false;
            entity.update(cx, |state, cx| {
                if state.cable.is_none() {
                    return;
                }
                match result {
                    None => {
                        if let Some(setup) = state.cable.as_mut() {
                            setup.stage = stage;
                            setup.done = done;
                            setup.total = total;
                        }
                    }
                    Some(Ok(outcome)) if outcome.ready => {
                        state.cable = None;
                        enable_mic = true;
                    }
                    Some(Ok(_)) => state.cable = Some(CableSetup::needs_restart()),
                    Some(Err(Failure::Canceled)) => state.cable = Some(CableSetup::default()),
                    Some(Err(Failure::Message(message))) => {
                        state.cable = Some(CableSetup::failed(message));
                    }
                }
                cx.notify();
            });
            if finished {
                if enable_mic {
                    cx.update(|cx| remote::turn_mic_on(&entity, cx));
                }
                break;
            }
        }
    })
    .detach();
}
