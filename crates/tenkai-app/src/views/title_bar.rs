//! The window's own title bar (S1).
//!
//! A drag strip with the Tenkai wordmark, a click-sound toggle, and — on
//! Windows — minimize / maximize / close drawn as SVG glyphs. The Windows
//! buttons carry `WindowControlArea::{Min, Max, Close}`, so the system keeps
//! Snap Layouts on hover and handles the click itself; the drag strip is
//! `WindowControlArea::Drag`, and a double-click asks the window for its
//! configured title-bar action (zoom or minimize, per System Settings).
//!
//! macOS keeps its native traffic lights, so the strip starts past them and
//! shows only the wordmark and the sound toggle. Closing hides the window to
//! the menu bar on both systems; the tray's Quit is the one exit.

use gpui::prelude::*;
use gpui::*;

use super::Shell;
use crate::state::AppState;
use tenkai_app::theme::Theme;

/// Height on macOS leaves room for the traffic lights at their current position;
/// Windows uses the compact strip from the React app.
#[cfg(target_os = "macos")]
const HEIGHT: f32 = 52.0;
#[cfg(not(target_os = "macos"))]
const HEIGHT: f32 = 32.0;

#[cfg(target_os = "macos")]
const LEADING: f32 = 84.0;
#[cfg(not(target_os = "macos"))]
const LEADING: f32 = 16.0;

/// The speaker from the React title bar, with and without the sound waves.
const SPEAKER_ON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6h2.2L8 3.3v9.4L4.7 10H2.5z" fill="#000" fill-opacity="0.15"/><path d="M10.6 5.6a3.4 3.4 0 0 1 0 4.8M12.4 3.9a5.8 5.8 0 0 1 0 8.2"/></svg>"##;
const SPEAKER_MUTED: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6h2.2L8 3.3v9.4L4.7 10H2.5z" fill="#000" fill-opacity="0.15"/><path d="M11 6.2l3.6 3.6M14.6 6.2L11 9.8"/></svg>"##;

/// Windows caption glyphs, the same shapes the unstyled fallback drew.
#[cfg(target_os = "windows")]
const MINIMIZE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 11 11" fill="none" stroke="#000" stroke-width="1"><path d="M0.5 5.5h10"/></svg>"##;
#[cfg(target_os = "windows")]
const MAXIMIZE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 11 11" fill="none" stroke="#000" stroke-width="1"><path d="M1 1h9v9H1z"/></svg>"##;
#[cfg(target_os = "windows")]
const RESTORE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 11 11" fill="none" stroke="#000" stroke-width="1"><path d="M3 1h7v7M1 3h7v7H1z"/></svg>"##;
#[cfg(target_os = "windows")]
const CLOSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 11 11" fill="none" stroke="#000" stroke-width="1"><path d="M1 1l9 9M10 1l-9 9"/></svg>"##;

/// `maximized` comes from the window at render time, so the middle glyph can
/// show Restore while the window is maximised.
pub fn render(
    state: &Entity<AppState>,
    theme: &Theme,
    maximized: bool,
    cx: &Context<Shell>,
) -> AnyElement {
    let sound = state.read(cx).sound;

    #[cfg(not(target_os = "windows"))]
    let _ = maximized;

    div()
        .id("titlebar")
        .h(px(HEIGHT))
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .bg(theme.ink)
        .child(drag_strip(theme, cx))
        .child(sound_toggle(theme, state, sound, cx))
        .children(caption_buttons(theme, maximized))
        .into_any_element()
}

/// The flexible drag region: wordmark on the left, empty space to the buttons.
fn drag_strip(theme: &Theme, cx: &Context<Shell>) -> Stateful<Div> {
    #[cfg(target_os = "macos")]
    let strip = div()
        .id("titlebar-drag")
        .window_control_area(WindowControlArea::Drag)
        .on_click(cx.listener(|_this, event: &ClickEvent, window, _cx| {
            // The system preference decides: zoom, minimise, or nothing.
            if event.click_count() == 2 {
                window.titlebar_double_click();
            }
        }));
    #[cfg(not(target_os = "macos"))]
    let strip = div()
        .id("titlebar-drag")
        .window_control_area(WindowControlArea::Drag);
    #[cfg(not(target_os = "macos"))]
    let _ = cx;

    strip
        .flex_1()
        .h_full()
        .flex()
        .flex_row()
        .items_center()
        .pl(px(LEADING))
        .pr_3()
        .child(
            div()
                .font_family(tenkai_app::fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.))
                .text_color(theme.faint)
                .child("Tenkai"),
        )
}

fn sound_toggle(
    theme: &Theme,
    state: &Entity<AppState>,
    sound: bool,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let toggle = state.clone();
    let icon = if sound { SPEAKER_ON } else { SPEAKER_MUTED };
    let label = if sound {
        "Mute click sounds"
    } else {
        "Unmute click sounds"
    };
    let hover = theme.wash(0.06);

    div()
        .id("sound")
        .role(Role::Button)
        .aria_label(label)
        .h_full()
        .w(px(46.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(cfg!(target_os = "macos"), |button| {
            button.mr_2().rounded_md()
        })
        .text_color(theme.muted)
        .hover(move |style| style.bg(hover).text_color(theme.fg))
        .child(svg().data(icon).size(px(15.)).text_color(theme.muted))
        .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
            toggle.update(cx, |state, cx| {
                let on = !state.sound;
                state.set_sound(on);
                tenkai_app::sound::set_enabled(on);
                // Only the turn-on press makes a sound, like the React toggle.
                if on {
                    tenkai_app::sound::tick();
                }
                cx.notify();
            });
        }))
}

#[cfg(target_os = "windows")]
fn caption_buttons(theme: &Theme, maximized: bool) -> Vec<AnyElement> {
    vec![
        caption_button(
            "caption-min",
            WindowControlArea::Min,
            MINIMIZE,
            "Minimize",
            theme.muted,
            theme.fg,
            theme.wash(0.06),
            None,
        ),
        caption_button(
            "caption-max",
            WindowControlArea::Max,
            if maximized { RESTORE } else { MAXIMIZE },
            if maximized { "Restore" } else { "Maximize" },
            theme.muted,
            theme.fg,
            theme.wash(0.06),
            None,
        ),
        caption_button(
            "caption-close",
            WindowControlArea::Close,
            CLOSE,
            "Close",
            theme.muted,
            theme.ink,
            theme.danger,
            Some(theme.danger),
        ),
    ]
}

#[cfg(not(target_os = "windows"))]
fn caption_buttons(_theme: &Theme, _maximized: bool) -> Vec<AnyElement> {
    Vec::new()
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
fn caption_button(
    id: &'static str,
    area: WindowControlArea,
    glyph: &'static [u8],
    label: &'static str,
    idle: Rgba,
    hover_text: Rgba,
    hover_fill: Rgba,
    hover_fill_danger: Option<Rgba>,
) -> AnyElement {
    let glyph_size = px(10.);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .window_control_area(area)
        .h_full()
        .w(px(46.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .text_color(idle)
        .hover(move |style| {
            let style = style
                .bg(hover_fill_danger.unwrap_or(hover_fill))
                .text_color(hover_text);
            style
        })
        .child(svg().data(glyph).size(glyph_size).text_color(idle))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "windows")]
    use super::{CLOSE, MAXIMIZE, MINIMIZE, RESTORE};
    use super::{SPEAKER_MUTED, SPEAKER_ON};

    #[test]
    fn speaker_art_has_both_states() {
        assert!(SPEAKER_ON.starts_with(b"<svg"));
        assert!(SPEAKER_MUTED.starts_with(b"<svg"));
        assert_ne!(SPEAKER_ON, SPEAKER_MUTED);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_caption_glyphs_exist() {
        for glyph in [MINIMIZE, MAXIMIZE, RESTORE, CLOSE] {
            assert!(glyph.starts_with(b"<svg"));
        }
    }
}
