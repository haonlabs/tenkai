//! `Progress`: a thin accent-filled bar with a label left and speed/time
//! right, plus an optional cancel button (the Transfers screen's row).

use gpui::prelude::*;
use gpui::{ClickEvent, ElementId, FontWeight, Role, SharedString, Window, px};

use crate::fonts;
use crate::theme::Theme;

use super::button::Button;

type Cancel = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

pub struct Progress {
    id: ElementId,
    value: f32,
    label: SharedString,
    detail: Option<SharedString>,
    on_cancel: Option<Cancel>,
}

impl Progress {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: f32) -> Self {
        Self {
            id: id.into(),
            value: value.clamp(0.0, 1.0),
            label: label.into(),
            detail: None,
            on_cancel: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn on_cancel(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.on_cancel = Some(Box::new(handler));
        self
    }

    pub fn render(self, theme: &Theme) -> impl IntoElement {
        let label = self.label.clone();
        let cancel_id = match &self.id {
            ElementId::Name(name) => ElementId::Name(format!("{name}-cancel").into()),
            ElementId::NamedInteger(name, n) => {
                ElementId::NamedInteger(format!("{name}-cancel").into(), *n)
            }
            other => ElementId::Name(format!("{other:?}-cancel").into()),
        };

        let mut row = gpui::div()
            .id(self.id.clone())
            .role(Role::ProgressIndicator)
            .aria_label(label.clone())
            .aria_numeric_value((self.value * 100.0).round() as f64)
            .flex()
            .flex_col()
            .gap(px(6.))
            .w_full()
            .child(
                gpui::div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(fonts::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(12.5))
                            .text_color(theme.fg)
                            .child(label),
                    )
                    .when_some(self.detail.clone(), |el, detail| {
                        el.child(
                            gpui::div()
                                .flex_none()
                                .font_family(fonts::BODY)
                                .text_size(px(11.))
                                .text_color(theme.muted)
                                .child(detail),
                        )
                    }),
            )
            .child(
                gpui::div()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(theme.wash(0.10))
                    .child(
                        gpui::div()
                            .h_full()
                            .rounded_full()
                            .bg(theme.accent)
                            .w(gpui::relative(self.value)),
                    ),
            );

        if let Some(on_cancel) = self.on_cancel {
            row = row.child(
                gpui::div().flex().justify_end().child(
                    Button::new(cancel_id, "Cancel")
                        .quiet()
                        .small()
                        .on_click(on_cancel)
                        .render(theme),
                ),
            );
        }
        row
    }
}
