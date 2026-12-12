//! `Button`: the one control that makes a sound, so every press ticks.

use gpui::prelude::*;
use gpui::{ClickEvent, ElementId, FontWeight, IntoElement, Role, SharedString, Window, px};

use crate::fonts;
use crate::sound;
use crate::theme::Theme;

type ClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Filled with the foreground colour: the one main action on a screen.
    #[default]
    Primary,
    /// Accent-filled (the amber glow): pairing, crossing, starting something.
    Accent,
    /// 1 px ring, foreground text: the second action in a row.
    Secondary,
    /// Text only, muted: a link-like action.
    Quiet,
    /// Destructive actions, e.g. forgetting a device.
    Danger,
}

pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    disabled: bool,
    silent: bool,
    small: bool,
    on_click: Option<ClickFn>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::Primary,
            disabled: false,
            silent: false,
            small: false,
            on_click: None,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn secondary(self) -> Self {
        self.variant(ButtonVariant::Secondary)
    }

    pub fn quiet(self) -> Self {
        self.variant(ButtonVariant::Quiet)
    }

    pub fn accent(self) -> Self {
        self.variant(ButtonVariant::Accent)
    }

    pub fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }

    /// Suppress the click tick (e.g. a button that is a pointer target only).
    pub fn silent(mut self) -> Self {
        self.silent = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A shorter button for tight rows (progress rows, badges).
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn render(self, theme: &Theme) -> impl IntoElement {
        let label = self.label.clone();
        let (text, background, border, hover): (
            gpui::Rgba,
            gpui::Rgba,
            Option<gpui::Rgba>,
            Option<gpui::Rgba>,
        ) = match self.variant {
            ButtonVariant::Primary => (theme.ink, theme.fg, None, None),
            ButtonVariant::Accent => (theme.ink, theme.accent, None, None),
            ButtonVariant::Secondary => (
                theme.fg,
                gpui::rgba(0x00000000),
                Some(theme.line),
                Some(theme.wash(0.06)),
            ),
            ButtonVariant::Quiet => (
                theme.muted,
                gpui::rgba(0x00000000),
                None,
                Some(theme.wash(0.06)),
            ),
            ButtonVariant::Danger => (
                theme.danger,
                gpui::rgba(0x00000000),
                Some(theme.danger.alpha(0.4)),
                Some(theme.danger.alpha(0.08)),
            ),
        };

        let mut button = gpui::div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(label.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(if self.small { 26. } else { 34. }))
            .px(px(if self.small { 11. } else { 16. }))
            .rounded_full()
            .border_1()
            .border_color(border.unwrap_or(gpui::rgba(0x00000000)))
            .bg(background)
            .text_color(text)
            .font_family(fonts::BODY)
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(if self.small { 12. } else { 13. }))
            .whitespace_nowrap()
            .child(label);

        if self.disabled {
            button = button.opacity(0.4);
        } else {
            button = button.cursor_pointer().hover(move |style| {
                let style = style.opacity(0.92);
                match hover {
                    Some(color) => style.bg(color),
                    None => style,
                }
            });
        }

        if let Some(on_click) = self.on_click.filter(|_| !self.disabled) {
            let silent = self.silent;
            button = button.on_click(move |event, window, cx| {
                if !silent {
                    sound::tick();
                }
                on_click(event, window, cx);
            });
        }

        button
    }
}
