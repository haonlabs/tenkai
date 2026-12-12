//! Pairing (S4): the sheet that asks this user to accept another device, the badges and notes that
//! say whether a device can be driven, and the connection check. The troubleshoot steps live next
//! door in `checks.rs`, which shares this file's tiny result cache.
//!
//! Behaviour is ported from `src/Pairing.tsx`; the words are Tenkai's own. Every colour comes from
//! the theme the shell resolves, so the screen follows Aqua and Dark Aqua.

use std::{collections::HashMap, future::Future, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FontWeight, Global, Hsla, Role, div,
    px,
};
use tenkai_core::{Core, api::checks::Check};

use super::Shell;
use crate::state::{AppState, PairPrompt};
use tenkai_app::{fonts, theme::Theme, ui::Button};

/// `osLabel`: the two or three letters a person recognises.
pub(crate) fn os_label(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        "android" => "Android",
        "ios" => "iOS",
        "sim" => "Simulator",
        other => other,
    }
}

/// What the last connection check produced, kept across renders.
///
/// A free-function view has nowhere else to hold interaction state; a GPUI global is small and
/// avoids growing the shared `AppState` for values Core never hears about.
#[derive(Default)]
pub(crate) struct DiagnoseUi {
    pub(crate) checks: HashMap<String, CheckState>,
}

impl Global for DiagnoseUi {}

pub(crate) enum CheckState {
    Running,
    Done(Check),
    Failed(String),
}

/// Await a Core call that needs tokio (sockets, timers, blocking work) from GPUI's executor, which is
/// not a tokio runtime. Without this the call fails at once ("no async runtime found"); with it, the
/// work runs on Core's runtime and only the result crosses back.
///
/// `Err` means the Core task never delivered a result (it panicked, or Tenkai is shutting down): the
/// caller shows that as an ordinary failure instead of taking the window down with it.
pub(crate) async fn on_core<T: Send + 'static>(
    core: &Arc<Core>,
    work: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    core.handle().spawn(async move {
        let _ = tx.send(work.await);
    });
    rx.await.map_err(|_| {
        "Tenkai's background task stopped before that finished. Try again.".to_string()
    })
}

/// Run one Core call on Core's own tokio runtime, then apply the result on the GPUI thread.
///
/// The call cannot run on GPUI's executor (it creates tokio sockets), and the UI cannot be touched
/// from a tokio thread, so the result crosses back over a oneshot channel (`on_core`).
pub(crate) fn run_core<T, F>(
    cx: &mut App,
    core: Arc<Core>,
    state: Entity<AppState>,
    work: impl Future<Output = T> + Send + 'static,
    apply: F,
) where
    T: Send + 'static,
    F: FnOnce(&mut AppState, &mut Context<AppState>, T) + Send + 'static,
{
    cx.spawn(async move |cx| {
        let Ok(value) = on_core(&core, work).await else {
            return;
        };
        state.update(cx, |state, cx| {
            apply(state, cx, value);
            cx.notify();
        });
    })
    .detach();
}

/// The sheet over everything: a pairing request waits for this user's answer.
///
/// Rendered by the shell as the last child of the window, so it covers the sidebar too. There is no
/// backdrop dismiss: the answer is Pair or Not now.
pub fn prompt_modal(
    state: &Entity<AppState>,
    theme: &Theme,
    cx: &Context<Shell>,
) -> Option<AnyElement> {
    let s = state.read(cx);
    let demo = demo_prompt();
    let prompt = s.prompts.first().or(demo.as_ref())?;
    let id = prompt.id;
    let core = s.core.clone();

    let dots = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .children((0..3).map(|i| {
            div()
                .size(px(4.))
                .rounded_full()
                .bg(theme.accent.alpha(0.35 + i as f32 * 0.25))
        }));

    let card = div()
        .id(("pair-card", id))
        .role(Role::Dialog)
        .aria_label(format!("Pair with {}?", prompt.alias))
        .flex()
        .flex_col()
        .items_center()
        .w(px(384.))
        .max_h(px(500.))
        .overflow_y_scroll()
        .p(px(28.))
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.pop_shadow.clone())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(super::devices::mark(
                    &prompt.alias,
                    super::devices::Mood::Happy,
                    false,
                    44.,
                    theme,
                ))
                .child(dots)
                .child(super::devices::self_mark(
                    &s.device.info.fingerprint,
                    44.,
                    theme,
                )),
        )
        .child(
            div()
                .mt(px(20.))
                .w_full()
                .text_center()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(26.))
                .line_height(px(32.))
                .text_color(theme.fg)
                .child(format!("Pair with {}?", prompt.alias)),
        )
        .child(
            div()
                .mt(px(6.))
                .max_w(px(308.))
                .text_center()
                .text_size(px(14.))
                .line_height(px(21.))
                .text_color(theme.muted)
                .child(format!(
                    "{} ({}, {}) will be able to use this device's mouse and keyboard and send it files. Pair only if it shows the same code:",
                    prompt.alias,
                    os_label(&prompt.os),
                    prompt.addr,
                )),
        )
        .child(
            div()
                .mt(px(12.))
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::BOLD)
                .text_size(px(34.))
                .text_color(theme.accent_text)
                .child(format_pair_code(&prompt.code)),
        )
        .child(
            div()
                .mt(px(22.))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    Button::new(ElementId::Name(format!("pair-accept-{id}").into()), "Pair")
                        .on_click(move |_event: &ClickEvent, _window, _cx| core.answer_pair(id, true))
                        .render(theme),
                )
                .child(
                    Button::new(ElementId::Name(format!("pair-decline-{id}").into()), "Not now")
                        .quiet()
                        .on_click({
                            let core = s.core.clone();
                            move |_event: &ClickEvent, _window, _cx| core.answer_pair(id, false)
                        })
                        .render(theme),
                ),
        );

    Some(
        div()
            .id(("pair-backdrop", id))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(Hsla::from(theme.ink.alpha(0.70)))
            .occlude()
            .child(card)
            .into_any_element(),
    )
}

/// A sheet to look at without a second Mac: `TENKAI_S4_DEMO=1` shows one pairing request.
/// Debug builds only; release builds never see it.
#[cfg(debug_assertions)]
fn demo_prompt() -> Option<PairPrompt> {
    std::env::var_os("TENKAI_S4_DEMO").map(|_| PairPrompt {
        id: 0,
        alias: "HAONBOOK".into(),
        os: "windows".into(),
        addr: "192.168.1.24".into(),
        code: "482913".into(),
    })
}

#[cfg(not(debug_assertions))]
fn demo_prompt() -> Option<PairPrompt> {
    None
}

fn format_pair_code(code: &str) -> String {
    if code.len() == 6 {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::os_label;

    #[test]
    fn os_labels_are_the_names_people_recognise() {
        assert_eq!(os_label("macos"), "macOS");
        assert_eq!(os_label("beos"), "beos");
    }
}
