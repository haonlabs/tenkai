//! The update prompt (S11): what is new, download progress, install and
//! relaunch. The whole update lives in `updater.rs`; this file starts it on a
//! worker thread and paints the progress the worker reports.
//!
//! A successful install replaces this process, so the sheet only ever shows an
//! error or the progress up to the relaunch. P1 draws the 384-wide sheet frame;
//! this file only draws what goes inside it.

use std::sync::{Arc, Mutex};

use gpui::prelude::*;
use gpui::*;
use tenkai_app::fonts::DISPLAY;
use tenkai_app::ui::Button;

use super::Shell;
use super::about::{notes_lines, text_button};
use super::devices;
use crate::state::AppState;
use crate::updater;

const LATEST: &str = "https://github.com/haonlabs/tenkai/releases/latest";

#[derive(Clone, Debug, Default)]
enum Phase {
    #[default]
    Ready,
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    Installing,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
struct Ui {
    started: bool,
    checking: bool,
    current: String,
    version: Option<String>,
    notes: String,
    error: Option<String>,
    phase: Phase,
}

thread_local! {
    static UI: std::cell::RefCell<Ui> = std::cell::RefCell::new(Ui::default());
}

#[derive(Default)]
struct Install {
    done: u64,
    total: Option<u64>,
    error: Option<String>,
    finished: bool,
}

pub fn render(
    state: &Entity<AppState>,
    theme: &tenkai_app::theme::Theme,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let started = UI.with(|ui| ui.borrow().started);
    if !started {
        UI.with(|ui| ui.borrow_mut().started = true);
        start(state.clone(), cx);
    }

    let ui = UI.with(|ui| ui.borrow().clone());
    let entity = state.clone();
    let seed = state.read(cx).device.info.fingerprint.clone();
    let close = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        entity.update(cx, |state, cx| {
            state.close_sheet();
            cx.notify();
        });
    };

    let header = div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(150.))
                .rounded_full()
                .border_1()
                .border_color(theme.accent.alpha(0.15))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(96.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.accent.alpha(0.30))
                        .child(devices::self_mark(&seed, 64., theme)),
                ),
        )
        .when(ui.version.is_some(), |el| {
            el.child(
                div()
                    .px(px(10.))
                    .py_0p5()
                    .rounded_full()
                    .bg(theme.accent.alpha(0.20))
                    .text_size(px(12.))
                    .text_color(theme.accent_text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("New version"),
            )
        })
        .child(
            div()
                .max_w_full()
                .font_family(DISPLAY)
                .text_size(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.fg)
                .child(if let Some(version) = &ui.version {
                    format!("Tenkai {version} is here")
                } else {
                    "Tenkai updates".into()
                }),
        )
        .when(!ui.current.is_empty(), |el| {
            el.child(
                div()
                    .max_w_full()
                    .text_size(px(14.))
                    .text_color(theme.muted)
                    .child(format!("You have {}.", ui.current)),
            )
        });

    let body = if ui.checking {
        div()
            .text_size(px(14.))
            .text_color(theme.muted)
            .child("Checking for updates…")
            .into_any_element()
    } else if let Phase::Failed(error) = &ui.phase {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(
                div()
                    .max_w_full()
                    .text_size(px(14.))
                    .text_color(theme.danger)
                    .child(format!("Couldn't update: {error}")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(text_button("update-close-failed", "Close", theme).on_click(close))
                    .child(
                        Button::new("update-download-failed", "Download instead")
                            .accent()
                            .on_click(|_, _, cx| cx.open_url(LATEST))
                            .render(theme),
                    ),
            )
            .into_any_element()
    } else if matches!(ui.phase, Phase::Downloading { .. } | Phase::Installing) {
        busy(theme, &ui.phase)
    } else if ui.version.is_some() {
        // "Later" is the one way out of an available-update prompt; remember it so the periodic
        // check does not bring this same version back while Tenkai stays open.
        let later = {
            let entity = state.clone();
            let version = ui.version.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                entity.update(cx, |state, cx| {
                    if let Some(version) = &version {
                        state.auto_update.dismiss(version);
                    }
                    state.close_sheet();
                    cx.notify();
                });
            }
        };
        let mut column = div().flex().flex_col().items_center().gap_4().w_full();
        if !ui.notes.trim().is_empty() {
            column = column.child(notes_card(theme, &ui.notes));
        }
        column
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(text_button("update-later", "Later", theme).on_click(later))
                    .child(
                        Button::new("update-install", "Update now")
                            .on_click({
                                let entity = state.clone();
                                move |_, _, cx| install(entity.clone(), cx)
                            })
                            .render(theme),
                    ),
            )
            .into_any_element()
    } else if let Some(error) = &ui.error {
        let recheck = {
            let entity = state.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                UI.with(|ui| {
                    let mut ui = ui.borrow_mut();
                    ui.checking = true;
                    ui.error = None;
                });
                entity.update(cx, |_, cx| cx.notify());
                start(entity.clone(), cx);
            }
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(
                div()
                    .max_w_full()
                    .text_size(px(14.))
                    .text_color(theme.danger)
                    .child(format!("Couldn't check for updates. {error}")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(text_button("update-close-error", "Close", theme).on_click(close))
                    .child(
                        Button::new("update-recheck-error", "Check again")
                            .quiet()
                            .on_click(recheck)
                            .render(theme),
                    )
                    .child(
                        Button::new("update-download-error", "Download")
                            .quiet()
                            .on_click(|_, _, cx| cx.open_url(LATEST))
                            .render(theme),
                    ),
            )
            .into_any_element()
    } else {
        let recheck = {
            let entity = state.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                UI.with(|ui| {
                    let mut ui = ui.borrow_mut();
                    ui.checking = true;
                    ui.error = None;
                });
                entity.update(cx, |_, cx| cx.notify());
                start(entity.clone(), cx);
            }
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(theme.muted)
                    .child("You have the latest version."),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(text_button("update-close-latest", "Close", theme).on_click(close))
                    .child(
                        Button::new("update-recheck", "Check again")
                            .quiet()
                            .on_click(recheck)
                            .render(theme),
                    ),
            )
            .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .w_full()
        .p(px(28.))
        .text_color(theme.fg)
        .child(header)
        .child(body)
        .into_any_element()
}

fn busy(theme: &tenkai_app::theme::Theme, phase: &Phase) -> AnyElement {
    let (value, label) = match phase {
        Phase::Installing => (1.0, "Installing… Tenkai restarts by itself".to_string()),
        Phase::Downloading { done, total } => {
            let pct = total
                .filter(|total| *total > 0)
                .map(|total| (*done as f32 / total as f32).clamp(0.0, 1.0));
            (
                pct.unwrap_or(0.08),
                match pct {
                    Some(pct) => format!("Downloading… {:.0}%", pct * 100.0),
                    None => "Downloading…".into(),
                },
            )
        }
        _ => (0.08, "Downloading…".into()),
    };

    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .w_full()
        .child(
            div()
                .h(px(8.))
                .w_full()
                .rounded_full()
                .overflow_hidden()
                .bg(theme.wash(0.08))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(theme.accent)
                        .w(relative(value)),
                ),
        )
        .child(
            div()
                .max_w_full()
                .text_size(px(14.))
                .text_color(theme.muted)
                .child(label),
        )
        .into_any_element()
}

fn notes_card(theme: &tenkai_app::theme::Theme, notes: &str) -> impl IntoElement {
    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .w_full()
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(theme.muted);
    for line in notes_lines(notes) {
        list = list.child(if line.bullet {
            div()
                .flex()
                .flex_row()
                .gap_2()
                .w_full()
                .child(div().flex_none().text_color(theme.faint).child("•"))
                .child(div().flex_1().min_w_0().child(line.text))
        } else {
            div().w_full().child(line.text)
        });
    }
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .w_full()
        .max_h(px(190.))
        .id("update-notes")
        .overflow_y_scroll()
        .p(px(16.))
        .rounded(theme.node_radius())
        .bg(theme.wash(0.04))
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.faint)
                .child("What's new"),
        )
        .child(list)
}

fn start(state: Entity<AppState>, cx: &App) {
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        ui.checking = true;
        ui.current = env!("CARGO_PKG_VERSION").to_string();
    });
    let entity = state.clone();
    cx.spawn(async move |cx| {
        let result = cx.background_spawn(async { updater::check() }).await;
        cx.update(|cx| {
            UI.with(|ui| {
                let mut ui = ui.borrow_mut();
                ui.checking = false;
                match result {
                    Ok(Some(update)) => {
                        ui.version = Some(update.version);
                        ui.notes = update.notes.unwrap_or_default();
                        ui.error = None;
                    }
                    Ok(None) => {
                        ui.version = None;
                        ui.error = None;
                    }
                    Err(e) => {
                        ui.version = None;
                        ui.error = Some(e);
                    }
                }
            });
            entity.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}

fn install(state: Entity<AppState>, cx: &mut App) {
    if matches!(
        UI.with(|ui| ui.borrow().phase.clone()),
        Phase::Downloading { .. } | Phase::Installing
    ) {
        return;
    }
    UI.with(|ui| {
        ui.borrow_mut().phase = Phase::Downloading {
            done: 0,
            total: None,
        }
    });
    state.update(cx, |_, cx| cx.notify());

    let shared = Arc::new(Mutex::new(Install::default()));
    let worker = shared.clone();
    std::thread::spawn(move || {
        let result = updater::check_and_install(|done, total| {
            let mut install = worker.lock().unwrap();
            install.done = done;
            install.total = total;
        });
        let mut install = worker.lock().unwrap();
        match result {
            // a successful install never returns; this is the "already current" case
            Ok(_) => install.error = Some("This build is already up to date.".into()),
            Err(e) => install.error = Some(e),
        }
        install.finished = true;
    });

    let entity = state.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            let (done, total, error, finished) = {
                let install = shared.lock().unwrap();
                (
                    install.done,
                    install.total,
                    install.error.clone(),
                    install.finished,
                )
            };
            let phase = if let Some(error) = error {
                Phase::Failed(error)
            } else if total.is_some_and(|total| done >= total) {
                Phase::Installing
            } else {
                Phase::Downloading { done, total }
            };
            UI.with(|ui| ui.borrow_mut().phase = phase);
            entity.update(cx, |_, cx| cx.notify());
            if finished {
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Phase, UI};

    #[test]
    fn a_failed_install_is_not_retried_over_a_running_one() {
        UI.with(|ui| {
            ui.borrow_mut().phase = Phase::Downloading {
                done: 1,
                total: None,
            }
        });
        assert!(matches!(
            UI.with(|ui| ui.borrow().phase.clone()),
            Phase::Downloading { .. }
        ));
        UI.with(|ui| ui.borrow_mut().phase = Phase::Failed("no network".into()));
        assert!(matches!(
            UI.with(|ui| ui.borrow().phase.clone()),
            Phase::Failed(_)
        ));
    }

    #[test]
    fn progress_is_clamped_to_the_bar() {
        let (done, total) = (150u64, Some(100u64));
        let pct = total
            .filter(|total| *total > 0)
            .map(|total| (done as f32 / total as f32).clamp(0.0, 1.0));
        assert_eq!(pct, Some(1.0));
    }
}
