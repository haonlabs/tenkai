//! Pairing (S4): the sheet that asks this user to accept another device, the badges and notes that
//! say whether a device can be driven, and the connection check. The troubleshoot steps live next
//! door in `checks.rs`, which shares this file's tiny result cache.
//!
//! Behaviour is ported from `src/Pairing.tsx`; the words are Tenkai's own. Every colour comes from
//! the theme the shell resolves, so the screen follows Aqua and Dark Aqua.

use std::{collections::HashMap, future::Future, sync::Arc, time::Duration};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BorrowAppContext, ClickEvent, Context, Div, ElementId, Entity, FontWeight,
    Global, Hsla, Role, div, px, rgba,
};
use tenkai_core::{
    Core,
    api::checks::{Check, Probe},
    network::discovery::{DeviceInfo, Peer, STALE},
};

use super::Shell;
use crate::state::{AppState, PairPrompt, Route};
use tenkai_app::{
    fonts,
    theme::Theme,
    ui::{Badge, Button, Section, Tone},
};

/// How a device can be driven right now: the one answer behind every badge and note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeviceState {
    Ready,
    /// paired, but it does not accept input yet (Accessibility, Android setup, …)
    Setup,
    /// not heard on the network
    Offline,
    /// a different wire version, so it cannot pair or connect
    Update,
}

impl DeviceState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            DeviceState::Ready => "Ready",
            DeviceState::Setup => "Needs setup",
            DeviceState::Offline => "Offline",
            DeviceState::Update => "Needs update",
        }
    }
}

/// `deviceState` from Pairing.tsx: offline first, then the wire version, then whether it takes input.
pub(crate) fn device_state(peer: Option<&Peer>, paired: bool, me: &DeviceInfo) -> DeviceState {
    let Some(peer) = peer else {
        return DeviceState::Offline;
    };
    if peer.info.proto != me.proto {
        return DeviceState::Update;
    }
    if paired && !peer.info.controllable {
        return DeviceState::Setup;
    }
    DeviceState::Ready
}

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

/// `setupHow`: the one fix that makes a `controllable: false` device drivable.
fn setup_how(os: &str) -> &'static str {
    match os {
        "android" => "On the phone: open Tenkai → Set up.",
        "linux" => "On it: About → Allow input access, or run sudo tenkai --allow-input.",
        "macos" => {
            "On the Mac: Tenkai → About → Allow Accessibility (again after each Tenkai update)."
        }
        _ => "Open Tenkai there and follow its setup.",
    }
}

/// `stateReason`: why `alias` cannot be driven, and the fix; `None` when ready.
pub(crate) fn state_reason(state: DeviceState, alias: &str, os: &str) -> Option<String> {
    match state {
        DeviceState::Ready => None,
        DeviceState::Setup => Some(format!("{alias} isn't ready. {}", setup_how(os))),
        DeviceState::Update => Some(format!(
            "{alias} needs a Tenkai update: install the newest Tenkai on both devices."
        )),
        DeviceState::Offline => Some(format!(
            "{alias} isn't on the network: turn it on and open Tenkai there."
        )),
    }
}

/// The badge for a blocked or offline state; nothing when ready.
pub(crate) fn state_badge(state: DeviceState, theme: &Theme) -> Option<AnyElement> {
    if state == DeviceState::Ready {
        return None;
    }
    let tone = match state {
        DeviceState::Offline => Tone::Muted,
        _ => Tone::Danger,
    };
    Some(
        Badge::new(state.label())
            .tone(tone)
            .dot(true)
            .render(theme)
            .into_any_element(),
    )
}

/// What the last connection check or troubleshoot produced, kept across renders.
///
/// A free-function view has nowhere else to hold interaction state; a GPUI global is small and
/// avoids growing the shared `AppState` for values Core never hears about.
#[derive(Default)]
pub(crate) struct DiagnoseUi {
    pub(crate) checks: HashMap<String, CheckState>,
    pub(crate) steps: HashMap<String, StepState>,
    /// Windows only: the last firewall read or change.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) firewall: Option<Result<String, String>>,
    /// Windows only: the lock screen service, once read.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) lock: Option<Result<bool, String>>,
    /// A permissions action running: `firewall`, `lock` or `accessibility`.
    pub(crate) fixing: Option<&'static str>,
    /// The last permissions action's outcome.
    pub(crate) fix: Option<(bool, String)>,
}

impl Global for DiagnoseUi {}

pub(crate) enum CheckState {
    Running,
    Done(Check),
    Failed(String),
}

pub(crate) enum StepState {
    Running,
    Done(Vec<tenkai_core::api::checks::Step>),
}

/// Run one Core call on Core's own tokio runtime, then apply the result on the GPUI thread.
///
/// The call cannot run on GPUI's executor (it creates tokio sockets), and the UI cannot be touched
/// from a tokio thread, so the result crosses back over a oneshot channel.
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
    let (tx, rx) = tokio::sync::oneshot::channel();
    core.handle().spawn(async move {
        let _ = tx.send(work.await);
    });
    cx.spawn(async move |cx| {
        let Ok(value) = rx.await else { return };
        state.update(cx, |state, cx| {
            apply(state, cx, value);
            cx.notify();
        });
    })
    .detach();
}

/// The live peer for `fingerprint`, if it was heard within `STALE`.
pub(crate) fn live_peer<'a>(state: &'a AppState, fingerprint: &str) -> Option<&'a Peer> {
    state
        .peers
        .get(fingerprint)
        .filter(|peer| peer.seen.elapsed() < STALE)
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

    let other = initial(&prompt.alias);
    let mine = initial(&s.device.info.alias);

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
        .w(px(376.))
        .p(px(26.))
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
                .child(device_tile(&other, theme.accent_text, theme.accent))
                .child(dots)
                .child(device_tile(&mine, theme.fg, theme.line)),
        )
        .child(
            div()
                .mt(px(20.))
                .w_full()
                .text_center()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(24.))
                .line_height(px(30.))
                .text_color(theme.fg)
                .child(format!("Pair with {}?", prompt.alias)),
        )
        .child(
            div()
                .mt(px(6.))
                .max_w(px(308.))
                .text_center()
                .text_size(px(12.5))
                .line_height(px(19.))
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
                .child(prompt.code.clone()),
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
            .bg(Hsla::from(theme.ink.alpha(0.72)))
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
        code: "481203".into(),
    })
}

#[cfg(not(debug_assertions))]
fn demo_prompt() -> Option<PairPrompt> {
    None
}

fn initial(alias: &str) -> String {
    alias
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

fn device_tile(initial: &str, text: gpui::Rgba, ring: gpui::Rgba) -> Div {
    div()
        .flex_none()
        .size(px(52.))
        .rounded_full()
        .border_2()
        .border_color(ring)
        .bg(rgba(0xffffff08))
        .flex()
        .items_center()
        .justify_center()
        .font_family(fonts::DISPLAY)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(20.))
        .text_color(text)
        .child(initial.to_string())
}

/// The Pairing page: incoming requests, requests this computer sent, and each paired device's
/// connection check.
pub fn render(state: &Entity<AppState>, theme: &Theme, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let ui = cx.try_global::<DiagnoseUi>();

    let mut waiting = div().flex().flex_col().gap(px(10.));
    if s.prompts.is_empty() {
        waiting = waiting.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.muted)
                .child("No pairing request is waiting."),
        );
    }
    for prompt in &s.prompts {
        let id = prompt.id;
        let core = s.core.clone();
        waiting = waiting.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .rounded(theme.node_radius())
                .bg(theme.wash(0.04))
                .border_1()
                .border_color(theme.line)
                .p(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .min_w_0()
                        .child(
                            div()
                                .font_family(fonts::DISPLAY)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(15.))
                                .text_color(theme.fg)
                                .child(format!("{} wants to pair", prompt.alias)),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.muted)
                                .child(format!("{} · {}", os_label(&prompt.os), prompt.addr)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .font_family(fonts::DISPLAY)
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(22.))
                                .text_color(theme.accent_text)
                                .child(prompt.code.clone()),
                        )
                        .child(
                            Button::new(
                                ElementId::Name(format!("pair-list-accept-{id}").into()),
                                "Pair",
                            )
                            .small()
                            .on_click(move |_event: &ClickEvent, _window, _cx| {
                                core.answer_pair(id, true)
                            })
                            .render(theme),
                        )
                        .child(
                            Button::new(
                                ElementId::Name(format!("pair-list-decline-{id}").into()),
                                "Not now",
                            )
                            .small()
                            .quiet()
                            .on_click({
                                let core = s.core.clone();
                                move |_event: &ClickEvent, _window, _cx| core.answer_pair(id, false)
                            })
                            .render(theme),
                        ),
                ),
        );
    }

    // Requests started from this side: Core knows the code both screens show.
    let mut asking = div().flex().flex_col().gap(px(10.));
    let mut sent = 0;
    let mut codes: Vec<(&String, &String)> = s
        .pair_codes
        .iter()
        .filter(|(fp, _)| !s.is_paired(fp) && live_peer(s, fp).is_some())
        .collect();
    codes.sort_by_key(|(fp, _)| fp.to_string());
    for (fp, code) in codes {
        sent += 1;
        let alias = live_peer(s, fp).map_or(fp.as_str(), |p| p.info.alias.as_str());
        asking =
            asking.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .rounded(theme.node_radius())
                    .bg(theme.wash(0.04))
                    .border_1()
                    .border_color(theme.line)
                    .p(px(14.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(fonts::DISPLAY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .text_color(theme.fg)
                                    .child(format!("Asking {alias}")),
                            )
                            .child(div().text_size(px(11.5)).text_color(theme.muted).child(
                                format!("Check that {alias} shows this code, then accept there."),
                            )),
                    )
                    .child(
                        div()
                            .font_family(fonts::DISPLAY)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(22.))
                            .text_color(theme.accent_text)
                            .child(code.clone()),
                    ),
            );
    }
    if sent == 0 {
        asking = asking.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.muted)
                .child("Nothing is waiting for another device's answer."),
        );
    }

    let mut paired = div().flex().flex_col().gap(px(14.));
    if s.device.paired.is_empty() {
        paired = paired.child(
            div()
                .text_size(px(12.5))
                .text_color(theme.muted)
                .child("No device is paired yet. Pair one from Home, then it appears here and on the layout map."),
        );
    }
    for (index, device) in s.device.paired.iter().enumerate() {
        let peer = live_peer(s, &device.fingerprint);
        let state_now = device_state(peer, true, &s.device.info);
        let os = peer.map_or("", |p| p.info.os.as_str());
        let wakeable = s.device.wakeable.iter().any(|fp| fp == &device.fingerprint);
        paired = paired.child(
            div()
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
                                        "not heard".into()
                                    } else {
                                        os_label(os).to_string()
                                    },
                                )),
                        )
                        .child(check_block(
                            state,
                            &device.fingerprint,
                            index,
                            theme,
                            cx,
                            ui,
                        )),
                )
                .when_some(
                    device_note(
                        state,
                        &device.fingerprint,
                        &device.alias,
                        os,
                        state_now,
                        wakeable,
                        theme,
                        cx,
                    ),
                    |el, note| el.child(note),
                ),
        );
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
            Section::new("Waiting for this user")
                .subtitle("Answer from the sheet; it closes itself when the other side gives up.")
                .child(waiting)
                .render(theme),
        )
        .child(
            Section::new("Asking someone else")
                .subtitle("Both screens must show the same six digits before either side accepts.")
                .child(asking)
                .render(theme),
        )
        .child(
            Section::new("Paired devices")
                .subtitle("Test whether mouse, keyboard and files get through to a device.")
                .child(paired)
                .render(theme),
        )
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
                .child(Route::Pairing.title()),
        )
        .child(
            div()
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(theme.muted)
                .child("Pair two computers only when both show the same code; then test the link they made."),
        )
}

/// "Test connection" for one paired device, with the last result underneath.
fn check_block(
    state: &Entity<AppState>,
    fingerprint: &str,
    index: usize,
    theme: &Theme,
    cx: &Context<Shell>,
    ui: Option<&DiagnoseUi>,
) -> Div {
    let running = matches!(
        ui.and_then(|ui| ui.checks.get(fingerprint)),
        Some(CheckState::Running)
    );
    let label = if running {
        "Testing…"
    } else {
        "Test connection"
    };

    let entity = state.clone();
    let core = state.read(cx).core.clone();
    let fp = fingerprint.to_string();

    let mut result = div().flex().flex_col().gap(px(2.));
    match ui.and_then(|ui| ui.checks.get(fingerprint)) {
        Some(CheckState::Running) => {
            result = result.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.muted)
                    .child("Reaching it on the input link and the file link…"),
            );
        }
        Some(CheckState::Done(check)) => {
            result = result
                .child(probe_line("Mouse and keyboard", &check.kvm, theme))
                .child(probe_line("Files", &check.transfer, theme));
            if let Some(hint) = &check.hint {
                result = result.child(
                    div()
                        .text_size(px(11.))
                        .line_height(px(16.))
                        .text_color(theme.fg)
                        .child(hint.clone()),
                );
            }
        }
        Some(CheckState::Failed(error)) => {
            result = result.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.danger)
                    .child(error.clone()),
            );
        }
        None => {}
    }

    div()
        .flex()
        .flex_col()
        .items_end()
        .gap(px(4.))
        .max_w(px(260.))
        .child(
            Button::new(
                ElementId::NamedInteger("check-device".into(), index as u64),
                label,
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
            .render(theme),
        )
        .child(result)
}

fn probe_line(name: &str, probe: &Probe, theme: &Theme) -> Div {
    let text = if probe.ok {
        match probe.ms {
            Some(ms) => format!("{name}: reached in {ms} ms"),
            None => format!("{name}: reached"),
        }
    } else {
        match &probe.error {
            Some(error) => format!("{name}: not reached ({error})"),
            None => format!("{name}: not reached"),
        }
    };
    div()
        .text_size(px(11.))
        .line_height(px(16.))
        .text_color(if probe.ok { theme.muted } else { theme.danger })
        .child(text)
}

/// The selected device's state spelled out, plus Wake up when it is offline and wakeable.
#[allow(clippy::too_many_arguments)]
pub(crate) fn device_note(
    state: &Entity<AppState>,
    fingerprint: &str,
    alias: &str,
    os: &str,
    state_now: DeviceState,
    wakeable: bool,
    theme: &Theme,
    cx: &Context<Shell>,
) -> Option<AnyElement> {
    let reason = state_reason(state_now, alias, os)?;
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .rounded(theme.node_radius())
        .bg(theme.wash(0.05))
        .p(px(12.))
        .child(
            div()
                .min_w(px(180.))
                .flex_1()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(theme.muted)
                .child(reason),
        );
    if state_now == DeviceState::Offline && wakeable {
        let entity = state.clone();
        let core = state.read(cx).core.clone();
        let fp = fingerprint.to_string();
        row = row.child(
            Button::new(
                gpui::ElementId::Name(format!("wake-{fingerprint}").into()),
                "Wake up",
            )
            .small()
            .quiet()
            .on_click(move |_event: &ClickEvent, _window, cx| {
                let call = core.clone();
                let target = fp.clone();
                run_core(
                    cx,
                    core.clone(),
                    entity.clone(),
                    async move { call.wake(target).await },
                    move |app, _cx, outcome| {
                        if let Err(error) = outcome {
                            app.notices.push(format!("Wake up: {error}"));
                        }
                    },
                );
            })
            .render(theme),
        );
    }
    Some(row.into_any_element())
}

/// The troubleshoot steps' marker and colour, shared with `checks.rs`.
pub(crate) fn step_mark(result: &str) -> &'static str {
    match result {
        "fixed" => "↻",
        "failed" => "✕",
        _ => "✓",
    }
}

pub(crate) fn step_color(result: &str, theme: &Theme) -> gpui::Rgba {
    match result {
        "failed" => theme.danger,
        "fixed" => theme.fg,
        _ => theme.muted,
    }
}

/// A duration as the one thing a person reads: seconds under a minute, then minutes.
pub(crate) fn ago(duration: Duration) -> String {
    let secs = duration.as_secs();
    if secs < 60 {
        format!("{secs} s ago")
    } else {
        format!("{} min ago", secs / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tenkai_core::{kvm, network::discovery::DeviceType};

    fn me() -> DeviceInfo {
        DeviceInfo {
            alias: "this mac".into(),
            device_type: DeviceType::Desktop,
            os: "macos".into(),
            fingerprint: "me".into(),
            aspect_ratio: 1.6,
            telemetry_port: 1,
            transfer_port: 2,
            kvm_port: 3,
            proto: kvm::PROTOCOL,
            mac: None,
            controllable: true,
            text: true,
        }
    }

    fn peer(proto: u32, controllable: bool) -> Peer {
        Peer {
            info: DeviceInfo {
                proto,
                controllable,
                ..me()
            },
            addr: "127.0.0.1".parse().unwrap(),
            seen: std::time::Instant::now(),
        }
    }

    #[test]
    fn device_state_follows_offline_update_setup_and_ready() {
        let me = me();
        assert_eq!(device_state(None, true, &me), DeviceState::Offline);
        assert_eq!(
            device_state(Some(&peer(0, true)), false, &me),
            DeviceState::Update
        );
        // setup only matters once paired
        assert_eq!(
            device_state(Some(&peer(kvm::PROTOCOL, false)), false, &me),
            DeviceState::Ready
        );
        assert_eq!(
            device_state(Some(&peer(kvm::PROTOCOL, false)), true, &me),
            DeviceState::Setup
        );
        assert_eq!(
            device_state(Some(&peer(kvm::PROTOCOL, true)), true, &me),
            DeviceState::Ready
        );
    }

    #[test]
    fn reasons_name_the_device_and_its_fix() {
        assert!(state_reason(DeviceState::Ready, "x", "macos").is_none());
        assert!(
            state_reason(DeviceState::Setup, "Phone", "android")
                .unwrap()
                .contains("Set up")
        );
        assert!(
            state_reason(DeviceState::Update, "Old", "")
                .unwrap()
                .contains("update")
        );
        assert!(
            state_reason(DeviceState::Offline, "Gone", "")
                .unwrap()
                .contains("open Tenkai")
        );
        assert_eq!(os_label("macos"), "macOS");
        assert_eq!(os_label("beos"), "beos");
    }
}
