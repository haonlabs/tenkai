//! Clip history (S9): the last few things copied here, or that arrived from
//! the other device, newest first. Click one to put it back on the clipboard.
//!
//! The list comes from `tenkai_core::clip`; Core's `Event::ClipHistory` bumps
//! `AppState::clip_revision`, which repaints this page. Picture entries carry a
//! small base64 PNG thumbnail, decoded once per entry and cached.

use std::{collections::HashMap, sync::Arc};

use gpui::prelude::*;
use gpui::*;

use super::Shell;
use crate::state::AppState;

#[derive(Clone, Debug, Default)]
struct Ui {
    copied: Option<u64>,
    error: Option<String>,
}

thread_local! {
    static UI: std::cell::RefCell<Ui> = std::cell::RefCell::new(Ui::default());
    static THUMBS: std::cell::RefCell<HashMap<u64, Arc<RenderImage>>> = std::cell::RefCell::new(HashMap::new());
}

pub fn render(
    state: &Entity<AppState>,
    theme: &tenkai_app::theme::Theme,
    _cx: &mut Context<Shell>,
) -> AnyElement {
    // The watcher starts with the app (main.rs) and feeds Core's in-memory history,
    // raising Event::ClipHistory, which repaints this page through clip_revision.
    let entries = tenkai_core::clip::history();
    let ui = UI.with(|ui| ui.borrow().clone());
    let _ = state;

    let mut list = div().flex().flex_col().gap_1p5();
    if entries.is_empty() {
        list = list.child(
            div()
                .text_size(px(12.))
                .text_color(theme.faint)
                .child("Copy something and it shows up here."),
        );
    }
    for entry in entries.into_iter().take(6) {
        let id = entry.id();
        let copied = ui.copied == Some(id);
        let inner = if entry.kind() == "image" {
            match thumbnail(id, entry.preview()) {
                Some(image) => div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        img(image)
                            .h(px(48.))
                            .w(px(64.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.muted)
                            .child("Picture"),
                    )
                    .into_any_element(),
                None => div()
                    .text_size(px(13.))
                    .text_color(theme.muted)
                    .child("Picture")
                    .into_any_element(),
            }
        } else {
            div()
                .max_h(px(44.))
                .overflow_hidden()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.fg)
                .child(entry.preview().to_string())
                .into_any_element()
        };

        let entity = state.clone();
        list = list.child(
            div()
                .id(ElementId::Name(format!("clip-{id}").into()))
                .role(Role::Button)
                .aria_label("Copy this again")
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .px(px(10.))
                .py(px(8.))
                .rounded(theme.node_radius())
                .border_1()
                .border_color(theme.line)
                .cursor_pointer()
                .hover(|style| style.bg(theme.wash(0.05)))
                .child(div().flex_1().min_w_0().child(inner))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(theme.accent_text)
                        .child(if copied { "Copied" } else { "" }),
                )
                .on_click(move |_, _, cx| {
                    let core = entity.read(cx).core.clone();
                    let result = tenkai_core::clip::restore(&core, id);
                    match result {
                        Ok(()) => {
                            UI.with(|ui| {
                                let mut ui = ui.borrow_mut();
                                ui.copied = Some(id);
                                ui.error = None;
                            });
                            entity.update(cx, |_, cx| cx.notify());
                            let entity = entity.clone();
                            cx.spawn(async move |cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(1200))
                                    .await;
                                cx.update(|cx| {
                                    UI.with(|ui| {
                                        let mut ui = ui.borrow_mut();
                                        if ui.copied == Some(id) {
                                            ui.copied = None;
                                        }
                                    });
                                    entity.update(cx, |_, cx| cx.notify());
                                });
                            })
                            .detach();
                        }
                        Err(error) => {
                            UI.with(|ui| ui.borrow_mut().error = Some(error));
                            entity.update(cx, |_, cx| cx.notify());
                        }
                    }
                }),
        );
    }

    let mut card = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .font_family(tenkai_app::fonts::DISPLAY)
                .text_size(px(19.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.fg)
                .child("Recent clipboard"),
        )
        .child(list);
    if let Some(error) = &ui.error {
        card = card.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.danger)
                .child(error.clone()),
        );
    }

    card.w(px(288.))
        .p(px(20.))
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.card_shadow.clone())
        .into_any_element()
}

fn thumbnail(id: u64, preview: &str) -> Option<Arc<RenderImage>> {
    if let Some(image) = THUMBS.with(|cache| cache.borrow().get(&id).cloned()) {
        return Some(image);
    }
    use base64::Engine as _;
    let data = preview.strip_prefix("data:image/png;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let mut rgba = image::load_from_memory(&bytes).ok()?.into_rgba8();
    // GPUI stores image frames as BGRA.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new([image::Frame::new(rgba)]));
    THUMBS.with(|cache| cache.borrow_mut().insert(id, image.clone()));
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::thumbnail;

    #[test]
    fn a_missing_thumbnail_is_not_fatal() {
        assert!(thumbnail(1, "data:image/png;base64,not png").is_none());
        assert!(thumbnail(2, "plain text").is_none());
    }
}
