//! `Disclosure`: a controlled summary row that reveals its children.

use gpui::prelude::*;
use gpui::{ClickEvent, Div, ElementId, IntoElement, Role, SharedString, Window, px};

use crate::fonts;
use crate::sound;
use crate::theme::Theme;

type Toggle = Box<dyn Fn(bool, &mut Window, &mut gpui::App) + 'static>;

pub struct Disclosure {
    id: ElementId,
    title: SharedString,
    open: bool,
    children: Vec<gpui::AnyElement>,
    on_toggle: Option<Toggle>,
}

impl Disclosure {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, open: bool) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            open,
            children: Vec::new(),
            on_toggle: None,
        }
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

    pub fn on_toggle(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.on_toggle = Some(Box::new(handler));
        self
    }

    pub fn render(self, theme: &Theme) -> Div {
        let title = self.title.clone();
        let open = self.open;
        let chevron = if open { "▾" } else { "▸" };

        let mut summary = gpui::div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(7.))
            .w_full()
            .cursor_pointer()
            .child(
                gpui::div()
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(theme.muted)
                    .child(chevron),
            )
            .child(
                gpui::div()
                    .min_w_0()
                    .truncate()
                    .font_family(fonts::BODY)
                    .text_size(px(12.5))
                    .text_color(theme.muted)
                    .child(title),
            )
            .hover(|style| style.text_color(theme.fg));

        if let Some(on_toggle) = self.on_toggle {
            summary = summary.on_click(move |_: &ClickEvent, window, cx| {
                sound::tick();
                on_toggle(!open, window, cx);
            });
        }

        let mut root = gpui::div().flex().flex_col().gap(px(8.)).child(summary);
        if open {
            root = root.child(
                gpui::div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .pl(px(18.))
                    .children(self.children),
            );
        }
        root
    }
}
