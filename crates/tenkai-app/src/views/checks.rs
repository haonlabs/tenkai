//! The selected device's connection check and the failures from its last troubleshoot.

use gpui::prelude::*;
use gpui::{AnyElement, BorrowAppContext, ClickEvent, Context, ElementId, Entity, div, px};
use tenkai_core::api::checks::Step;

use super::{
    Shell,
    pairing::{CheckState, DiagnoseUi, StepState, run_core},
};
use crate::state::AppState;
use tenkai_app::ui::Button;

/// The device panel's connection check and the failures from its last diagnostics.
pub fn connection(state: &Entity<AppState>, fingerprint: &str, cx: &Context<Shell>) -> AnyElement {
    let theme = tenkai_app::theme::current_for_app(cx);
    let ui = cx.try_global::<DiagnoseUi>();
    let running = matches!(
        ui.and_then(|ui| ui.checks.get(fingerprint)),
        Some(CheckState::Running)
    );
    let entity = state.clone();
    let app_state = state.read(cx);
    let core = app_state.core.clone();
    let alias = app_state
        .device
        .paired
        .iter()
        .find(|device| device.fingerprint == fingerprint)
        .map_or_else(|| "this device".to_string(), |device| device.alias.clone());
    let fp = fingerprint.to_string();
    let mut failures = Vec::new();
    let mut checked = false;
    match ui.and_then(|ui| ui.checks.get(fingerprint)) {
        Some(CheckState::Running) => {}
        Some(CheckState::Done(check)) => {
            checked = true;
            for (name, probe) in [
                ("Mouse and keyboard", &check.kvm),
                ("File transfer", &check.transfer),
            ] {
                if !probe.ok {
                    failures.push(format!(
                        "{name}: not reached{}",
                        probe
                            .error
                            .as_ref()
                            .map(|e| format!(" ({e})"))
                            .unwrap_or_default()
                    ));
                }
            }
        }
        Some(CheckState::Failed(error)) => failures.push(error.clone()),
        None => {}
    }
    if let Some(StepState::Done(steps)) = ui.and_then(|ui| ui.steps.get(fingerprint)) {
        failures.extend(
            steps
                .iter()
                .filter(|step| step.result == "failed")
                .map(step_failure),
        );
    }
    let mut result = div().flex().flex_col().gap(px(3.));
    if failures.is_empty() && checked {
        result = result.child(line(
            format!("Mouse and keyboard and file transfer both reached {alias}."),
            theme.muted,
        ));
    } else {
        for failure in failures {
            result = result.child(line(failure, theme.danger));
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    Button::new(
                        ElementId::Name(format!("check-connection-{fingerprint}").into()),
                        if running {
                            "Checking…"
                        } else {
                            "Check connection"
                        },
                    )
                    .small()
                    .quiet()
                    .disabled(running)
                    .on_click(move |_event: &ClickEvent, _window, cx| {
                        cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                            ui.checks.insert(fp.clone(), CheckState::Running);
                        });
                        let call = core.clone();
                        let target = fp.clone();
                        let key = fp.clone();
                        run_core(
                            cx,
                            core.clone(),
                            entity.clone(),
                            async move { call.check_device(target).await },
                            move |_app, cx, outcome| {
                                cx.update_default_global::<DiagnoseUi, _>(|ui, _| {
                                    ui.checks.insert(
                                        key,
                                        match outcome {
                                            Ok(check) => CheckState::Done(check),
                                            Err(error) => CheckState::Failed(error),
                                        },
                                    );
                                });
                            },
                        );
                    })
                    .render(&theme),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.faint)
                        .child(format!(
                            "The pointer visits {alias} for a moment and comes back."
                        )),
                ),
        )
        .child(result)
        .into_any_element()
}

fn line(text: impl Into<gpui::SharedString>, color: gpui::Rgba) -> gpui::Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(color)
        .child(text.into())
}

fn step_failure(step: &Step) -> String {
    format!("{}: {}", step.title, step.detail)
}
