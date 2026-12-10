//! `Badge`: the small state pill ("Paired", "Waiting", "Blocked", "Offline").

use gpui::prelude::*;
use gpui::{Div, FontWeight, SharedString, px};

use crate::fonts;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Plain surface: counts and neutral labels.
    #[default]
    Neutral,
    /// The accent glow: paired, waiting for a reply.
    Accent,
    /// Something failed or is blocked.
    Danger,
    /// Offline or disabled.
    Muted,
}

pub struct Badge {
    label: SharedString,
    tone: Tone,
    dot: bool,
}

impl Badge {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            tone: Tone::Neutral,
            dot: false,
        }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    pub fn render(self, theme: &Theme) -> Div {
        let (background, text) = match self.tone {
            Tone::Neutral => (theme.wash(0.08), theme.fg),
            Tone::Accent => (theme.accent.alpha(0.15), theme.accent_text),
            Tone::Danger => (theme.danger.alpha(0.15), theme.danger),
            Tone::Muted => (theme.wash(0.10), theme.muted),
        };
        let dot_color = match self.tone {
            Tone::Accent => theme.accent,
            Tone::Danger => theme.danger,
            Tone::Muted => theme.muted,
            Tone::Neutral => theme.fg,
        };

        let mut badge = gpui::div()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(1.5))
            .rounded_full()
            .bg(background)
            .text_color(text)
            .font_family(fonts::BODY)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(10.5))
            .whitespace_nowrap();

        if self.dot {
            badge = badge.child(
                gpui::div()
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .bg(dot_color),
            );
        }
        badge.child(self.label)
    }
}
