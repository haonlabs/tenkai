//! Outbox (S9): files handed over by Explorer's Send to or Finder's Open With.
//!
//! `instance.rs` puts the launch's files in `Core`'s outbox and Core raises
//! `Event::Outbox`; A2 mirrors that list into `AppState::outbox` and opens this
//! sheet. Picking a paired device sends the whole batch and closes the sheet;
//! Cancel drops it.

use gpui::prelude::*;
use gpui::*;
use tenkai_app::ui::Button;

use super::Shell;
use crate::state::AppState;
use crate::views::devices::{self, Mood};

#[derive(Clone, Debug, Default)]
struct Ui {
    sending: bool,
    error: Option<String>,
}

thread_local! {
    static UI: std::cell::RefCell<Ui> = std::cell::RefCell::new(Ui::default());
}

pub fn render(
    state: &Entity<AppState>,
    theme: &tenkai_app::theme::Theme,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let s = state.read(cx);
    let ui = UI.with(|ui| ui.borrow().clone());
    let files = s.outbox.clone();
    let targets: Vec<(String, String)> = s
        .live_peers()
        .into_iter()
        .filter(|peer| s.is_paired(&peer.info.fingerprint))
        .map(|peer| (peer.info.fingerprint.clone(), peer.info.alias.clone()))
        .collect();

    let title = title(files.len());

    let mut devices = div().flex().flex_col();
    if targets.is_empty() {
        devices = devices.child(
            div()
                .text_size(px(14.))
                .text_color(theme.muted)
                .child("No paired device is online. Open Tenkai on the other computer."),
        );
    }
    for (fingerprint, alias) in targets {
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
                .p(px(12.))
                .rounded(theme.node_radius())
                .when(!sending, |el| {
                    el.cursor_pointer()
                        .hover(|style| style.bg(theme.wash(0.06)))
                })
                .when(sending, |el| el.opacity(0.5))
                .child(devices::mark(&fingerprint, Mood::Happy, false, 32., theme))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.fg)
                        .child(alias),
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
                        let call = core.clone();
                        let target = fp.clone();
                        let result = match super::pairing::on_core(&core, async move {
                            call.send_paths(target, paths).await
                        })
                        .await
                        {
                            Ok(result) => result,
                            Err(e) => Err(e),
                        };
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
                                    state.close_sheet();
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
                state.close_sheet();
                cx.notify();
            });
        }
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .p(px(28.))
        .child(
            div()
                .font_family(tenkai_app::fonts::DISPLAY)
                .text_size(px(26.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.fg)
                .child(title),
        )
        .child(div().flex().flex_col().mt(px(24.)).child(devices))
        .when_some(ui.error.clone(), |el, error| {
            el.child(
                div()
                    .mt(px(12.))
                    .text_size(px(12.))
                    .text_color(theme.danger)
                    .child(error),
            )
        })
        .child(
            div().flex().justify_center().mt(px(16.)).child(
                Button::new("outbox-cancel", "Cancel")
                    .quiet()
                    .on_click(cancel)
                    .render(theme),
            ),
        )
        .into_any_element()
}

fn title(count: usize) -> String {
    match count {
        0 => "Nothing to send".to_string(),
        1 => "Send 1 item to…".to_string(),
        many => format!("Send {many} items to…"),
    }
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn the_title_counts_items() {
        assert_eq!(title(0), "Nothing to send");
        assert_eq!(title(1), "Send 1 item to…");
        assert_eq!(title(2), "Send 2 items to…");
    }
}
