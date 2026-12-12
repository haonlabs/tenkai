//! Bundled display face: Outfit (SIL Open Font License 1.1).
//!
//! `src/index.css` used the `@fontsource-variable/outfit` package and let the
//! browser pick weights out of the variable font. GPUI's macOS text system
//! matches static faces by weight, so three static instances are embedded and
//! registered once at launch. Everything else stays in the system UI face.

use std::borrow::Cow;

use gpui::{App, Font, FontWeight, font};

/// The display family, for headings and the wordmark.
pub const DISPLAY: &str = "Outfit";
/// Body copy: SF Pro on macOS, Segoe UI on Windows (GPUI maps the name).
pub const BODY: &str = ".SystemUIFont";
/// Addresses and the terminal.
pub const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "Consolas"
};

const REGULAR: &[u8] = include_bytes!("../assets/fonts/Outfit-Regular.ttf");
const MEDIUM: &[u8] = include_bytes!("../assets/fonts/Outfit-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Outfit-SemiBold.ttf");

/// Register the three faces. Safe to call once per app; call again only if the
/// text system lost its in-memory fonts.
pub fn install(cx: &mut App) -> Result<(), String> {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(REGULAR),
            Cow::Borrowed(MEDIUM),
            Cow::Borrowed(SEMIBOLD),
        ])
        .map_err(|e| format!("could not register Outfit: {e}"))
}

pub fn display(weight: FontWeight) -> Font {
    Font {
        weight,
        ..font(DISPLAY)
    }
}

pub fn body(weight: FontWeight) -> Font {
    Font {
        weight,
        ..font(BODY)
    }
}
