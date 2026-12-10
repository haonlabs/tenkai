//! Outbox (S9): files handed over by Explorer's Send to or Finder's Open With.
//!
//! `instance.rs` puts the launch's files in `Core`'s outbox and Core raises
//! `Event::Outbox`; A2 mirrors that list into `AppState::outbox` and switches
//! this page in. Picking a paired device sends the whole batch and dismisses
//! the sheet; Cancel drops it.

use std::path::Path;

use gpui::prelude::*;
use gpui::*;
use tenkai_app::ui::Button;

use super::Shell;
use crate::state::{AppState, Route};

#[derive(Clone, Debug, Default)]
struct Ui {
    sending: bool,
    error: Option<String>,
}

thread_local! {
    static UI: std::cell::RefCell<Ui> = std::cell::RefCell::new(Ui::default());
}

pub fn render(state: &Entity<AppState>, window: &mut Window, cx: &Context<Shell>) -> AnyElement {
    let theme = tenkai_app::theme::current(window, cx);
    let s = state.read(cx);
    let ui = UI.with(|ui| ui.borrow().clone());
    let files = s.outbox.clone();
    let targets: Vec<(String, String, String)> = s
        .live_peers()
        .into_iter()
        .filter(|peer| s.is_paired(&peer.info.fingerprint))
        .map(|peer| {
            (
                peer.info.fingerprint.clone(),
                peer.info.alias.clone(),
                peer.info.os.clone(),
            )
        })
        .collect();

    let title = match files.as_slice() {
        [] => "Nothing to send".to_string(),
        [one] => format!("Send {} to…", file_name(one)),
        many => format!("Send {} items to…", many.len()),
    };

    let mut file_list = div().flex().flex_col().gap_1();
    for path in &files {
        file_list = file_list.child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.fg)
                        .child(file_name(path)),
                )
                .child(
                    div().text_size(px(11.)).text_color(theme.faint).child(
                        path.parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                    ),
                ),
        );
    }

    let mut devices = div().flex().flex_col().gap_1();
    if targets.is_empty() {
        devices = devices.child(
            div()
                .text_size(px(13.))
                .text_color(theme.muted)
                .child("No paired device is on the network right now."),
        );
    }
    for (fingerprint, alias, os) in targets {
        let entity = state.clone();
        let paths = files.clone();
        let fp = fingerprint.clone();
        let sending = ui.sending;
        devices = devices.child(
            div()
                .id(ElementId::Name(format!("outbox-{fingerprint}").into()))
                .role(Role::Button)
                .aria_label(format!("Send to {alias}"))
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .px(px(10.))
                .py(px(8.))
                .rounded(theme.node_radius())
                .when(!sending, |el| {
                    el.cursor_pointer()
                        .hover(|style| style.bg(theme.wash(0.06)))
                })
                .when(sending, |el| el.opacity(0.5))
                .child(div().size(px(8.)).rounded_full().bg(theme.accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.fg)
                                .child(alias),
                        )
                        .child(div().text_size(px(11.)).text_color(theme.muted).child(os)),
                )
                .on_click(move |_, _, cx| {
                    if sending {
                        return;
                    }
                    let fp = fp.clone();
                    let paths = paths.clone();
                    UI.with(|ui| {
                        let mut ui = ui.borrow_mut();
                        ui.sending = true;
                        ui.error = None;
                    });
                    entity.update(cx, |_, cx| cx.notify());
                    let core = entity.read(cx).core.clone();
                    let entity2 = entity.clone();
                    cx.spawn(async move |cx| {
                        let result = core.send_paths(fp, paths).await;
                        let ok = result.is_ok();
                        cx.update(|cx| {
                            UI.with(|ui| {
                                let mut ui = ui.borrow_mut();
                                ui.sending = false;
                                ui.error = result.err();
                            });
                            if ok {
                                // the batch is consumed, like closing the React sheet
                                entity2.update(cx, |state, cx| {
                                    state.core.take_outbox();
                                    state.outbox.clear();
                                    state.go(Route::Home);
                                    cx.notify();
                                });
                            } else {
                                entity2.update(cx, |_, cx| cx.notify());
                            }
                        });
                    })
                    .detach();
                }),
        );
    }

    let cancel = {
        let entity = state.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            entity.update(cx, |state, cx| {
                state.core.take_outbox();
                state.outbox.clear();
                state.go(Route::Home);
                cx.notify();
            });
        }
    };

    let card = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(420.))
        .p(px(28.))
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.pop_shadow.clone())
        .child(
            div()
                .font_family(tenkai_app::fonts::DISPLAY)
                .text_size(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.fg)
                .child(title),
        )
        .when(!files.is_empty(), |el| el.child(file_list))
        .child(devices)
        .when_some(ui.error.clone(), |el, error| {
            el.child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.danger)
                    .child(error),
            )
        })
        .child(
            Button::new("outbox-cancel", "Cancel")
                .quiet()
                .on_click(cancel)
                .render(&theme),
        );

    div()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(520.))
        .w_full()
        .h_full()
        .bg(theme.ink)
        .child(card)
        .into_any_element()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::file_name;
    use std::path::Path;

    #[test]
    fn a_file_is_named_by_its_last_part() {
        assert_eq!(file_name(Path::new("/Users/me/My file.txt")), "My file.txt");
        assert_eq!(file_name(Path::new("/")), "/");
    }
}
