//! Tenkai's visual tokens.
//!
//! `src/index.css` in the React app kept the palette in `--tk-*` variables so
//! the system appearance could flip them. This file carries those values over
//! as a small `Theme` value, built for one window at a time from the window's
//! appearance. The accent (the edge glow, also the UI accent) lives in a GPUI
//! global instead, so picking a new colour repaints every open window.

use gpui::{App, BorrowAppContext, BoxShadow, Global, Pixels, Rgba, Window, WindowAppearance, px};

/// Shape language from the React app: 20 px cards, 16 px device tiles.
pub const NODE_RADIUS: f32 = 16.0;
pub const CARD_RADIUS: f32 = 20.0;

/// `Look.color` in `src/look.ts` starts on Amber.
pub const DEFAULT_ACCENT: Rgba = hex(0xffb23e);

/// The six accent choices from `src/look.ts`; every one is readable as text.
pub const SWATCHES: [(&str, Rgba); 6] = [
    ("Cyan", hex(0x4cc9ff)),
    ("Mint", hex(0x5ef0b0)),
    ("Lime", hex(0xc3f24a)),
    ("Amber", hex(0xffb23e)),
    ("Pink", hex(0xff6fae)),
    ("Violet", hex(0xa98bff)),
];

const fn hex(rgb: u32) -> Rgba {
    hex_alpha(rgb, 1.0)
}

const fn hex_alpha(rgb: u32, a: f32) -> Rgba {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a,
    }
}

/// Which appearance the gallery (and later, Settings) asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Follow each window's `WindowAppearance`.
    #[default]
    System,
    Light,
    Dark,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::System => "System",
            Mode::Light => "Light",
            Mode::Dark => "Dark",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ThemeSettings {
    accent: Rgba,
    mode: Mode,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            accent: DEFAULT_ACCENT,
            mode: Mode::System,
        }
    }
}

impl Global for ThemeSettings {}

/// One appearance's worth of colours, ready to hand to widgets.
#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub ink: Rgba,
    pub raised: Rgba,
    pub fg: Rgba,
    pub muted: Rgba,
    pub faint: Rgba,
    pub line: Rgba,
    /// The glow fill (`--tk-accent`): edge light, slider fill, switch track.
    pub accent: Rgba,
    /// The readable accent for text and icons (`--tk-accent-ink`).
    pub accent_text: Rgba,
    pub danger: Rgba,
    pub knob: Rgba,
    pub card_shadow: Vec<BoxShadow>,
    pub pop_shadow: Vec<BoxShadow>,
    pub knob_shadow: Vec<BoxShadow>,
}

impl Theme {
    pub fn new(dark: bool, accent: Rgba) -> Self {
        // The stylesheet derives a readable text colour from the glow with
        // color-mix(in oklab, …); a plain sRGB mix is close enough at these
        // saturations and keeps the maths dependency-free.
        let accent_text = if dark {
            mix(accent, hex(0xffffff), 0.30)
        } else {
            mix(accent, hex(0x101522), 0.45)
        };

        let (ink, raised, fg, muted, faint, line, danger, card_shadow, pop_shadow, knob_shadow) =
            if dark {
                (
                    hex(0x070a12),
                    hex(0x0f1420),
                    hex(0xe8edf7),
                    hex(0x8b96ab),
                    hex(0x6b7488),
                    hex_alpha(0xe8edf7, 0.08),
                    hex(0xff8c7a),
                    vec![
                        BoxShadow::new(px(0.), px(1.), hex_alpha(0x000000, 0.25).into())
                            .blur_radius(px(2.)),
                        BoxShadow::new(px(0.), px(14.), hex_alpha(0x000000, 0.32).into())
                            .blur_radius(px(36.)),
                    ],
                    vec![
                        BoxShadow::new(px(0.), px(18.), hex_alpha(0x000000, 0.50).into())
                            .blur_radius(px(60.)),
                    ],
                    vec![
                        BoxShadow::new(px(0.), px(1.), hex_alpha(0x000000, 0.50).into())
                            .blur_radius(px(4.)),
                    ],
                )
            } else {
                (
                    hex(0xf4f6fa),
                    hex(0xffffff),
                    hex(0x101522),
                    hex(0x5a6378),
                    hex(0x7b8396),
                    hex_alpha(0x101522, 0.10),
                    hex(0xb3261e),
                    vec![
                        BoxShadow::new(px(0.), px(1.), hex_alpha(0x101522, 0.06).into())
                            .blur_radius(px(2.)),
                        BoxShadow::new(px(0.), px(14.), hex_alpha(0x101522, 0.10).into())
                            .blur_radius(px(36.)),
                    ],
                    vec![
                        BoxShadow::new(px(0.), px(18.), hex_alpha(0x101522, 0.16).into())
                            .blur_radius(px(60.)),
                    ],
                    vec![
                        BoxShadow::new(px(0.), px(0.), hex_alpha(0x101522, 0.18).into()),
                        BoxShadow::new(px(0.), px(1.), hex_alpha(0x101522, 0.20).into())
                            .blur_radius(px(4.)),
                    ],
                )
            };

        Self {
            dark,
            ink,
            raised,
            fg,
            muted,
            faint,
            line,
            accent,
            accent_text,
            danger,
            knob: hex(0xffffff),
            card_shadow,
            pop_shadow,
            knob_shadow,
        }
    }

    /// A faint fill for pressed rows, matches `bg-fg/10` in the React app.
    pub fn wash(&self, alpha: f32) -> Rgba {
        self.fg.alpha(alpha)
    }

    pub fn node_radius(&self) -> Pixels {
        px(NODE_RADIUS)
    }

    pub fn card_radius(&self) -> Pixels {
        px(CARD_RADIUS)
    }
}

/// Build the theme for a window: its own appearance unless a mode is forced.
pub fn current(window: &Window, cx: &App) -> Theme {
    let settings = cx
        .try_global::<ThemeSettings>()
        .copied()
        .unwrap_or_default();
    Theme::new(is_dark(window.appearance(), settings.mode), settings.accent)
}

/// The same theme from the app's window appearance, for views the shell renders without handing
/// them a `&Window` (the per-screen functions in `views/`).
pub fn current_for_app(cx: &App) -> Theme {
    let settings = cx
        .try_global::<ThemeSettings>()
        .copied()
        .unwrap_or_default();
    Theme::new(
        is_dark(cx.window_appearance(), settings.mode),
        settings.accent,
    )
}

fn is_dark(appearance: WindowAppearance, mode: Mode) -> bool {
    match mode {
        Mode::Light => false,
        Mode::Dark => true,
        Mode::System => matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

pub fn mode(cx: &App) -> Mode {
    cx.try_global::<ThemeSettings>()
        .map_or(Mode::System, |s| s.mode)
}

pub fn accent(cx: &App) -> Rgba {
    cx.try_global::<ThemeSettings>()
        .map_or(DEFAULT_ACCENT, |s| s.accent)
}

/// `applyAccent` + the `look` event in one: store the colour and repaint every
/// window, including overlays that were opened before the colour changed.
pub fn set_accent(cx: &mut App, accent: Rgba) {
    cx.update_default_global::<ThemeSettings, _>(|settings, cx| {
        settings.accent = accent;
        cx.refresh_windows();
    });
}

pub fn set_mode(cx: &mut App, mode: Mode) {
    cx.update_default_global::<ThemeSettings, _>(|settings, cx| {
        settings.mode = mode;
        cx.refresh_windows();
    });
}

/// Repaint when the OS switches between Aqua and Dark Aqua while running.
pub fn follow_system_appearance(window: &mut Window) {
    window
        .observe_window_appearance(|_, cx| cx.refresh_windows())
        .detach();
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r * (1.0 - t) + b.r * t,
        g: a.g * (1.0 - t) + b.g * t,
        b: a.b * (1.0 - t) + b.b * t,
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_tokens_are_ported() {
        let dark = Theme::new(true, DEFAULT_ACCENT);
        assert_eq!(dark.ink, hex(0x070a12));
        assert_eq!(dark.raised, hex(0x0f1420));
        assert_eq!(dark.fg, hex(0xe8edf7));
        assert_eq!(dark.muted, hex(0x8b96ab));
        assert_eq!(dark.danger, hex(0xff8c7a));

        let light = Theme::new(false, DEFAULT_ACCENT);
        assert_eq!(light.ink, hex(0xf4f6fa));
        assert_eq!(light.raised, hex(0xffffff));
        assert_eq!(light.fg, hex(0x101522));
        assert_eq!(light.muted, hex(0x5a6378));
        assert_eq!(light.danger, hex(0xb3261e));
    }

    #[test]
    fn accent_text_stays_readable_on_both_appearances() {
        for (_, color) in SWATCHES {
            let dark = Theme::new(true, color);
            let light = Theme::new(false, color);
            assert!(luminance(dark.accent_text) > luminance(dark.raised));
            assert!(luminance(light.accent_text) < luminance(light.raised));
        }
    }

    fn luminance(c: Rgba) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }
}
