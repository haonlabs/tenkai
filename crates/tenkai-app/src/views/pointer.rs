//! Pointer (S8): how this computer's mouse, wheel and shortcuts behave on the device it drives.
//!
//! The card on the Feel tab. The sliders are the kit's `Slider` over the real fields in
//! `settings.cursor`; each change saves through `Core::set_cursor_prefs` and applies from the next
//! crossing on. The scroll slider is logarithmic so 1× sits in the middle of 0.25–4×, as in the
//! React panel.

use gpui::prelude::*;
use gpui::*;
use tenkai_app::ui::{Slider, Toggle};
use tenkai_app::{fonts, theme};
use tenkai_core::settings::CursorPrefs;

use super::Shell;
use crate::state::AppState;

/// The card is 332 px wide in the design; the label column leaves room for the slider and value.
const CARD_W: f32 = 332.;
const LABEL_W: f32 = 100.;
/// `ui::Slider` draws its own label row above the track; these rows carry the label and value,
/// so the empty header is pulled out of the layout. It is the 12.5 px line plus the 4 px gap.
const SLIDER_HEAD: f32 = 19.;

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let theme = theme::current_for_app(cx);
    let prefs = state.read(cx).device.cursor;
    let auto_pause_for_games = state.read(cx).auto_pause_for_games;
    let auto_pause_without_device = state.read(cx).auto_pause_without_device;
    let mac = cfg!(target_os = "macos");

    let speed = {
        let entity = state.clone();
        Slider::new("pointer-speed", "", speed_norm(prefs.speed))
            .value_text("")
            .on_change(move |value, _window, cx| {
                change(&entity, |prefs| prefs.speed = speed_at(value), cx);
            })
            .render(&theme)
    };

    let scroll = {
        let entity = state.clone();
        Slider::new(
            "pointer-scroll",
            "",
            scroll_step(prefs.scroll_speed) as f32 / 100.0,
        )
        .value_text("")
        .on_change(move |value, _window, cx| {
            change(
                &entity,
                |prefs| prefs.scroll_speed = scroll_at(value * 100.0),
                cx,
            );
        })
        .render(&theme)
    };

    let delay = {
        let entity = state.clone();
        Slider::new("pointer-delay", "", prefs.edge_delay_ms as f32 / 600.0)
            .value_text("")
            .on_change(move |value, _window, cx| {
                change(
                    &entity,
                    |prefs| prefs.edge_delay_ms = ((value * 600.0 / 25.0).round() * 25.0) as u32,
                    cx,
                );
            })
            .render(&theme)
    };

    let smooth = {
        let entity = state.clone();
        Toggle::new(
            "pointer-smooth",
            "Scroll in small steps",
            prefs.smooth_scroll,
        )
        .on_change(move |on, _window, cx| {
            change(&entity, |prefs| prefs.smooth_scroll = on, cx);
        })
        .render(&theme)
    };

    let swap = {
        let entity = state.clone();
        let label = if mac {
            "⌘ acts as Ctrl on a PC"
        } else {
            "Ctrl acts as ⌘ on a Mac"
        };
        Toggle::new("pointer-swap", label, prefs.swap_ctrl_cmd)
            .on_change(move |on, _window, cx| {
                change(&entity, |prefs| prefs.swap_ctrl_cmd = on, cx);
            })
            .render(&theme)
    };

    let stay = if mac { "F14" } else { "Scroll Lock" };
    let home = if mac { "⌃⌥Esc" } else { "Ctrl Alt Esc" };
    let tap = if mac { "⌃" } else { "Ctrl" };

    let auto_pause = {
        let entity = state.clone();
        Toggle::new(
            "pointer-auto-pause",
            "Pause automatically during full-screen games",
            auto_pause_for_games,
        )
        .hint("Tenkai steps aside while a game is in full screen.")
        .on_change(move |on, _window, cx| {
            entity.update(cx, |state, cx| {
                state.set_auto_pause_for_games(on);
                cx.notify();
            });
        })
        .render(&theme)
    };

    let auto_pause_without_device = {
        let entity = state.clone();
        Toggle::new(
            "pointer-auto-pause-without-device",
            "Pause automatically when no paired device is nearby",
            auto_pause_without_device,
        )
        .hint(
            "Tenkai steps aside while your paired devices are away, and resumes when one returns.",
        )
        .on_change(move |on, _window, cx| {
            entity.update(cx, |state, cx| {
                state.set_auto_pause_without_device(on);
                cx.notify();
            });
        })
        .render(&theme)
    };

    let delay_value = if prefs.edge_delay_ms == 0 {
        "Off".to_string()
    } else {
        format!("{} ms", prefs.edge_delay_ms)
    };

    let body = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(slider_row(
            "Speed",
            format!("{:.2}×", prefs.speed),
            speed,
            &theme,
        ))
        .child(slider_row(
            "Scroll speed",
            format!("{:.2}×", prefs.scroll_speed),
            scroll,
            &theme,
        ))
        .child(toggle_row("Smooth", smooth, &theme))
        .child(slider_row("Edge delay", delay_value, delay, &theme))
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_3()
                .child(div().w(px(LABEL_W)).flex_none())
                .child(div().flex_1().min_w_0().child(caption(
                    "How long the cursor rests on the glow before it moves over, so a quick flick past the edge stays here.",
                    &theme,
                ))),
        )
        .child(toggle_row("Shortcuts", swap, &theme))
        .child(
            div()
                .pt(px(4.))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(kbd(stay, &theme))
                .child(note("keeps the pointer on the screen it's on.", &theme))
                .child(note("Tap", &theme))
                .child(kbd(tap, &theme))
                .child(note("twice, or", &theme))
                .child(kbd(home, &theme))
                .child(note("to bring it home.", &theme))
                .child(note("Two-finger trackpad swipes (browser", &theme))
                .child(note("back/forward), swipes between desktops,", &theme))
                .child(note("Mission Control and pinch-to-zoom work", &theme))
                .child(note("over there too.", &theme)),
        )
        .child(div().h(px(1.)).bg(theme.line))
        .child(auto_pause)
        .child(auto_pause_without_device);

    div()
        .flex_none()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap_5()
        .p(px(28.))
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.card_shadow.clone())
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::BOLD)
                .text_size(px(24.))
                .text_color(theme.fg)
                .child("Pointer and scrolling"),
        )
        .child(body)
        .into_any_element()
}

fn slider_row(label: &str, value: String, slider: Div, theme: &theme::Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(row_label(label, theme))
        .child(div().flex_1().min_w_0().mt(px(-SLIDER_HEAD)).child(slider))
        .child(
            div()
                .w(px(48.))
                .flex_none()
                .text_right()
                .truncate()
                .text_size(px(12.5))
                .text_color(theme.muted)
                .child(value),
        )
}

fn toggle_row(label: &str, toggle: impl IntoElement, theme: &theme::Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(row_label(label, theme))
        .child(div().flex_1().min_w_0().child(toggle))
}

fn row_label(text: &str, theme: &theme::Theme) -> Div {
    div()
        .w(px(LABEL_W))
        .flex_none()
        .text_size(px(14.))
        .text_color(theme.muted)
        .child(text.to_string())
}

/// One paragraph line; the 4 px wrap gap takes the 14 px line box up to the design's 18 px step.
fn note(text: &str, theme: &theme::Theme) -> Div {
    div()
        .line_height(px(14.))
        .text_size(px(12.))
        .text_color(theme.faint)
        .child(text.to_string())
}

/// A wrapped caption that carries its own line step.
fn caption(text: &str, theme: &theme::Theme) -> Div {
    div()
        .line_height(px(18.))
        .text_size(px(12.))
        .text_color(theme.faint)
        .child(text.to_string())
}

fn change(entity: &Entity<AppState>, set: impl FnOnce(&mut CursorPrefs), cx: &mut App) {
    entity.update(cx, |state, cx| {
        let mut prefs = state.device.cursor;
        set(&mut prefs);
        state.core.set_cursor_prefs(prefs);
        state.device.cursor = prefs;
        cx.notify();
    });
}

const MIN_SPEED: f32 = 0.5;
const MAX_SPEED: f32 = 2.0;

/// 0..1 track → 0.5–2× in 0.05 steps, the range the React slider allowed.
fn speed_at(value: f32) -> f32 {
    (((MIN_SPEED + value.clamp(0.0, 1.0) * (MAX_SPEED - MIN_SPEED)) / 0.05).round() * 0.05 * 100.0)
        .round()
        / 100.0
}

fn speed_norm(speed: f32) -> f32 {
    ((speed - MIN_SPEED) / (MAX_SPEED - MIN_SPEED)).clamp(0.0, 1.0)
}

/// 0.25–4× on a log scale: 0.5 is 25, 1× is 50, 2× is 75.
fn scroll_step(speed: f32) -> u32 {
    ((speed.clamp(0.25, 4.0) / 0.25).ln() / 16f32.ln() * 100.0)
        .round()
        .clamp(0.0, 100.0) as u32
}

fn scroll_at(step: f32) -> f32 {
    let speed = 0.25 * 16f32.powf(step.clamp(0.0, 100.0) / 100.0);
    (speed * 100.0).round() / 100.0
}

fn kbd(label: &str, theme: &theme::Theme) -> Div {
    div()
        .px(px(6.))
        .py(px(2.))
        .rounded_md()
        .bg(theme.wash(0.10))
        .font_family(fonts::BODY)
        .text_size(px(11.))
        .text_color(theme.fg)
        .child(label.to_string())
}

#[cfg(test)]
mod tests {
    use super::{scroll_at, scroll_step, speed_at, speed_norm};

    #[test]
    fn the_sliders_map_to_the_settings_ranges() {
        assert_eq!(speed_at(0.0), 0.5);
        assert_eq!(speed_at(1.0), 2.0);
        assert!((speed_at(0.5) - 1.25).abs() < 0.001);
        assert_eq!(speed_norm(0.5), 0.0);
        assert_eq!(speed_norm(2.0), 1.0);

        assert_eq!(scroll_step(0.25), 0);
        assert_eq!(scroll_step(1.0), 50);
        assert_eq!(scroll_step(4.0), 100);
        for step in [0u32, 25, 50, 75, 100] {
            assert_eq!(scroll_step(scroll_at(step as f32)), step);
        }
    }
}
