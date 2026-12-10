//! Sharing (S8): what paired devices may open on this computer, and where received files go.
//!
//! Every switch writes straight to `settings.sharing` through `Core::set_sharing`, so it
//! survives a restart and applies to the next link. The folder picker is GPUI's own
//! `prompt_for_paths`; nothing here holds a copy of the prefs beyond the render.

use std::path::Path;

use gpui::prelude::*;
use gpui::*;
use tenkai_app::ui::{Button, Section, Toggle};
use tenkai_app::{fonts, theme};
use tenkai_core::{api::transfers::received_dir, settings::Sharing as SharingPrefs};

use super::Shell;
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let theme = theme::current_for_app(cx);
    let s = state.read(cx);
    let sharing = s.device.sharing.clone();
    let received = received_dir(&s.core);
    let mac = cfg!(target_os = "macos");

    let folder_hint = match &sharing.folder {
        Some(folder) => format!(
            "{} opens as a drive on the other computer",
            folder_name(folder)
        ),
        None => "Opens as a drive on the other computer".to_string(),
    };

    // The folder switch asks for a directory before it turns on; the others just flip a flag.
    let folder_toggle = {
        let entity = state.clone();
        let on = sharing.folder.is_some();
        Toggle::new("sharing-folder", "A folder", on)
            .hint(folder_hint)
            .on_change(move |value, window, cx| {
                if value {
                    pick_folder(entity.clone(), Picked::SharedFolder, window, cx);
                } else {
                    entity.update(cx, |state, cx| {
                        let mut next = state.device.sharing.clone();
                        next.folder = None;
                        state.core.set_sharing(next.clone());
                        state.device.sharing = next;
                        cx.notify();
                    });
                }
            })
            .render(&theme)
    };

    let mut folder_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_start()
        .justify_between()
        .gap_3()
        .child(folder_toggle);
    if sharing.folder.is_some() {
        let entity = state.clone();
        folder_row = folder_row.child(
            Button::new("sharing-folder-change", "Change…")
                .quiet()
                .small()
                .on_click(cx.listener(move |_this, _: &ClickEvent, window, cx| {
                    pick_folder(entity.clone(), Picked::SharedFolder, window, cx);
                }))
                .render(&theme),
        );
    }

    let mut section = Section::new("This computer shares")
        .subtitle("Only with paired devices, over their encrypted link.")
        .child(folder_row)
        .child(share_toggle(
            state,
            "sharing-sound",
            "Its sound",
            "Paired devices can play what this computer plays",
            sharing.sound,
            |next, on| next.sound = on,
            &theme,
        ))
        .child(share_toggle(
            state,
            "sharing-mic",
            "Its microphone",
            "Paired devices can use it as their mic",
            sharing.mic,
            |next, on| next.mic = on,
            &theme,
        ))
        .child(share_toggle(
            state,
            "sharing-notifications",
            "Its notifications",
            "Shown on paired devices that ask for them",
            sharing.notifications,
            |next, on| next.notifications = on,
            &theme,
        ))
        .child(share_toggle(
            state,
            "sharing-terminal",
            "A terminal",
            "Paired devices can run commands here as you. Turn on only for your own computers.",
            sharing.terminal,
            |next, on| next.terminal = on,
            &theme,
        ));

    let folder_name_text = folder_name(&received);
    let change_received = {
        let entity = state.clone();
        Button::new("received-change", "Change…")
            .quiet()
            .small()
            .on_click(cx.listener(move |_this, _: &ClickEvent, window, cx| {
                pick_folder(entity.clone(), Picked::Received, window, cx);
            }))
            .render(&theme)
    };
    let reset_received = {
        let entity = state.clone();
        Button::new("received-reset", "Downloads")
            .quiet()
            .small()
            .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                entity.update(cx, |state, cx| {
                    state.core.set_received(None);
                    state.sync();
                    cx.notify();
                });
            }))
            .render(&theme)
    };

    section = section.child(
        div()
            .mt_2()
            .pt_4()
            .border_t_1()
            .border_color(theme.line)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .text_sm()
                    .text_color(theme.muted)
                    .child("Received files go to")
                    .child(div().text_color(theme.fg).child(folder_name_text)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(change_received)
                    .child(reset_received),
            ),
    );

    let shortcut = if mac { "⌃ ⌥ V" } else { "Ctrl Alt V" };
    section = section.child(
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1()
            .text_xs()
            .text_color(theme.faint)
            .child(kbd(shortcut, &theme))
            .child("pastes the files that arrived last into the app in front."),
    );

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(heading(
            &theme,
            Route::Sharing.title(),
            "What paired devices may open here, and where received files land.",
        ))
        .child(section.render(&theme))
        .into_any_element()
}

fn share_toggle(
    state: &Entity<AppState>,
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    on: bool,
    set: fn(&mut SharingPrefs, bool),
    theme: &theme::Theme,
) -> AnyElement {
    let entity = state.clone();
    Toggle::new(id, label, on)
        .hint(hint)
        .on_change(move |value, _window, cx| {
            entity.update(cx, |state, cx| {
                let mut next = state.device.sharing.clone();
                set(&mut next, value);
                state.core.set_sharing(next.clone());
                state.device.sharing = next;
                cx.notify();
            });
        })
        .render(theme)
        .into_any_element()
}

#[derive(Clone, Copy)]
enum Picked {
    SharedFolder,
    Received,
}

/// The native folder panel. Nothing changes on Cancel, and the switch stays where it was.
fn pick_folder(entity: Entity<AppState>, what: Picked, _window: &mut Window, cx: &mut App) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Choose a folder".into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(mut paths))) = picked.await else {
            return;
        };
        let Some(path) = paths.pop() else {
            return;
        };
        entity.update(cx, |state, cx| {
            match what {
                Picked::SharedFolder => {
                    let mut next = state.device.sharing.clone();
                    next.folder = Some(path);
                    state.core.set_sharing(next.clone());
                    state.device.sharing = next;
                }
                Picked::Received => {
                    state.core.set_received(Some(path));
                    state.sync();
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn kbd(label: &str, theme: &theme::Theme) -> Div {
    div()
        .px(px(6.))
        .py(px(2.))
        .rounded_md()
        .bg(theme.wash(0.10))
        .font_family(fonts::BODY)
        .text_xs()
        .text_color(theme.fg)
        .child(label.to_string())
}

fn heading(theme: &theme::Theme, title: &str, note: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_xl()
                .text_color(theme.fg)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted)
                .child(note.to_string()),
        )
}
