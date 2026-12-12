//! `Section`: a labelled card. The heading is set in Outfit, and the card itself
//! carries the raised surface and shadow.

use gpui::prelude::*;
use gpui::{Div, FontWeight, IntoElement, SharedString, px};

use crate::fonts;
use crate::theme::Theme;

pub struct Section {
    title: SharedString,
    subtitle: Option<SharedString>,
    children: Vec<gpui::AnyElement>,
}

impl Section {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            children: Vec::new(),
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children
            .extend(children.into_iter().map(|child| child.into_any_element()));
        self
    }

    pub fn render(self, theme: &Theme) -> Div {
        gpui::div()
            .flex()
            .flex_col()
            .p(px(24.))
            .rounded(theme.card_radius())
            .bg(theme.raised)
            .border_1()
            .border_color(theme.line)
            .shadow(theme.card_shadow.clone())
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .mb(px(20.))
                    .child(
                        gpui::div()
                            .font_family(fonts::DISPLAY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(24.))
                            .text_color(theme.fg)
                            .child(self.title),
                    )
                    .when_some(self.subtitle, |el, subtitle| {
                        el.child(
                            gpui::div()
                                .font_family(fonts::BODY)
                                .text_size(px(14.))
                                .text_color(theme.muted)
                                .child(subtitle),
                        )
                    }),
            )
            .children(self.children)
    }
}
