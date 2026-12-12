//! `Toggle`: a labelled switch (`role=switch` in the React app). The caller
//! owns the value; the widget only reports the opposite of what it was given.

use gpui::prelude::*;
use gpui::{ClickEvent, ElementId, IntoElement, Role, SharedString, Toggled, Window, px};

use crate::fonts;
use crate::sound;
use crate::theme::Theme;

type Change = Box<dyn Fn(bool, &mut Window, &mut gpui::App) + 'static>;

pub struct Toggle {
    id: ElementId,
    on: bool,
    label: SharedString,
    hint: Option<SharedString>,
    disabled: bool,
    on_change: Option<Change>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            label: label.into(),
            hint: None,
            disabled: false,
            on_change: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }

    pub fn render(self, theme: &Theme) -> impl IntoElement {
        let label = self.label.clone();
        let hint = self.hint.clone();

        let track = gpui::div()
            .flex_none()
            .relative()
            .w(px(40.))
            .h(px(24.))
            .mt(px(1.))
            .rounded_full()
            .bg(if self.on {
                theme.accent
            } else {
                theme.wash(0.15)
            })
            .child(
                gpui::div()
                    .absolute()
                    .top(px(2.))
                    .left(px(if self.on { 18. } else { 2. }))
                    .size(px(20.))
                    .rounded_full()
                    .bg(theme.knob)
                    .shadow(theme.knob_shadow.clone()),
            );

        let mut row = gpui::div()
            .id(self.id)
            .role(Role::Switch)
            .aria_label(label.clone())
            .aria_toggled(if self.on {
                Toggled::True
            } else {
                Toggled::False
            })
            .flex()
            .items_start()
            .gap(px(12.))
            .child(track)
            .child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        gpui::div()
                            .text_size(px(14.))
                            .text_color(theme.fg)
                            .font_family(fonts::BODY)
                            .child(label),
                    )
                    .when_some(hint, |el, hint| {
                        el.child(
                            gpui::div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(theme.faint)
                                .font_family(fonts::BODY)
                                .child(hint),
                        )
                    }),
            );

        if let Some(hint) = self.hint {
            row = row.aria_description(hint);
        }

        if self.disabled {
            return row.opacity(0.5);
        }

        let next = !self.on;
        if let Some(on_change) = self.on_change {
            row = row.on_click(move |event: &ClickEvent, window, cx| {
                sound::tick();
                on_change(next, window, cx);
                let _ = event;
            });
        }
        row.cursor_pointer()
    }
}
