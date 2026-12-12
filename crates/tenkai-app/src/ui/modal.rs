//! `Modal` (and `Sheet`): a backdrop and one raised card, meant to be the last
//! child of a full-size view.

use gpui::prelude::*;
use gpui::{ClickEvent, ElementId, FontWeight, Hsla, IntoElement, Role, SharedString, Window, px};

use crate::fonts;
use crate::sound;
use crate::theme::Theme;

type Close = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

pub struct Modal {
    id: ElementId,
    title: SharedString,
    body: Vec<gpui::AnyElement>,
    footer: Vec<gpui::AnyElement>,
    width: f32,
    on_close: Option<Close>,
}

impl Modal {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: Vec::new(),
            footer: Vec::new(),
            width: 400.0,
            on_close: None,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body.push(body.into_any_element());
        self
    }

    pub fn text(self, text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        self.body(
            gpui::div()
                .font_family(fonts::BODY)
                .text_size(px(13.))
                .line_height(px(20.))
                .child(text),
        )
    }

    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer.push(footer.into_any_element());
        self
    }

    pub fn on_close(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.on_close = Some(Box::new(handler));
        self
    }

    pub fn render(self, theme: &Theme) -> impl IntoElement {
        let title = self.title.clone();
        let close_id = match &self.id {
            ElementId::Name(name) => ElementId::Name(format!("{name}-close").into()),
            other => ElementId::Name(format!("{other:?}-close").into()),
        };

        let mut body = gpui::div().flex().flex_col().gap(px(10.));
        for child in self.body {
            body = body.child(child);
        }
        // Body copy uses the muted colour unless the caller styled its own text.
        body = body.text_color(theme.muted);

        let title_row = gpui::div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .child(
                gpui::div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(fonts::DISPLAY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .text_color(theme.fg)
                    .child(title),
            )
            .child({
                let mut close = gpui::div()
                    .id(close_id)
                    .role(Role::Button)
                    .aria_label("Close")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded_full()
                    .text_color(theme.muted)
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.wash(0.08)))
                    .child("✕");
                if let Some(on_close) = self.on_close {
                    close = close.on_click(move |event, window, cx| {
                        sound::tick();
                        on_close(event, window, cx);
                    });
                }
                close
            });

        let card = gpui::div()
            .id(ElementId::NamedInteger("modal-card".into(), 0))
            .flex()
            .flex_col()
            .gap(px(14.))
            .w(px(self.width))
            .p(px(22.))
            .rounded(theme.card_radius())
            .bg(theme.raised)
            .border_1()
            .border_color(theme.line)
            .shadow(theme.pop_shadow.clone())
            .occlude()
            .child(title_row)
            .child(body)
            .when(!self.footer.is_empty(), |el| {
                el.child(
                    gpui::div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .pt(px(2.))
                        .children(self.footer),
                )
            });

        gpui::div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(self.title)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(Hsla::from(gpui::rgba(0x070a1266)))
            .occlude()
            .child(card)
    }
}
