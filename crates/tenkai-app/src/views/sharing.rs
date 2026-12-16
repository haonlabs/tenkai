//! Sharing (S8): what paired devices may open on this computer, and where received files go.
//!
//! Every switch writes straight to `settings.sharing` through `Core::set_sharing`, so it
//! survives a restart and applies to the next link. The folder picker is GPUI's own
//! `prompt_for_paths`; nothing here holds a copy of the prefs beyond the render.

use std::path::Path;

use gpui::prelude::*;
use gpui::*;
use tenkai_app::ui::{Button, Section, Slider, Toggle};
use tenkai_app::{fonts, theme};
use tenkai_core::{
    api::transfers::received_dir,
    settings::{DEFAULT_VOLUME, Sharing as SharingPrefs},
};

use super::Shell;
use super::permissions;
use crate::state::AppState;
use tenkai_core::platform::{Feature, PermissionId, PermissionStatus};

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
        .items_start()
        .justify_between()
        .gap_3()
        .child(div().flex_1().min_w_0().child(folder_toggle));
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
            tenkai_core::platform::feature_permission(Feature::Sound),
            &theme,
        ))
        .child(share_toggle(
            state,
            "sharing-mic",
            "Its microphone",
            "Paired devices can use it as their mic",
            sharing.mic,
            |next, on| next.mic = on,
            tenkai_core::platform::feature_permission(Feature::Microphone),
            &theme,
        ))
        .child(share_toggle(
            state,
            "sharing-notifications",
            "Its notifications",
            "Shown on paired devices that ask for them",
            sharing.notifications,
            |next, on| next.notifications = on,
            tenkai_core::platform::feature_permission(Feature::Notifications),
            &theme,
        ))
        .child(share_toggle(
            state,
            "sharing-terminal",
            "A terminal",
            "Paired devices can run commands here as you. Turn on only for your own computers.",
            sharing.terminal,
            |next, on| next.terminal = on,
            None,
            &theme,
        ));
    if let Some(hints) = permissions::sharing_hints(state, s, &theme) {
        section = section.child(hints);
    }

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
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .text_sm()
                    .text_color(theme.muted)
                    .child("Received files go to")
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.fg)
                            .child(folder_name_text),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child("pastes the files that arrived last into the app in front."),
            ),
    );

    let volume_section = volume_section(state, s, &theme);

    div()
        .w(px(400.))
        .flex_none()
        .flex()
        .flex_col()
        .gap_4()
        .child(section.render(&theme))
        .child(volume_section.render(&theme))
        .into_any_element()
}

fn volume_section(state: &Entity<AppState>, s: &AppState, theme: &theme::Theme) -> Section {
    let mut devices: Vec<(String, String, u8)> = s
        .device
        .paired
        .iter()
        .map(|device| {
            let name = s
                .peers
                .get(&device.fingerprint)
                .map(|peer| peer.info.alias.clone())
                .unwrap_or_else(|| device.alias.clone());
            let volume = s
                .device
                .volumes
                .get(&device.fingerprint)
                .copied()
                .unwrap_or(DEFAULT_VOLUME)
                .min(100);
            (device.fingerprint.clone(), name, volume)
        })
        .collect();
    devices.sort_by_key(|a| a.1.to_lowercase());

    let mut section = Section::new("Sound volume")
        .subtitle("How loud each paired device's shared sound plays here.");

    if devices.is_empty() {
        return section.child(
            div()
                .font_family(fonts::BODY)
                .text_size(px(13.))
                .text_color(theme.faint)
                .child("Pair a device to adjust its shared sound volume."),
        );
    }

    let mut list = div().flex().flex_col().gap_3();
    for (fp, name, volume) in devices {
        let entity = state.clone();
        let id = ElementId::Name(format!("device-volume-{fp}").into());
        let value_text = if volume == 0 {
            "Muted".to_string()
        } else {
            format!("{volume}%")
        };
        let slider = Slider::new(id, name, volume as f32 / 100.0)
            .value_text(value_text)
            .on_change(move |value, _window, cx| {
                let next = (value.clamp(0.0, 1.0) * 100.0).round() as u8;
                entity.update(cx, |state, cx| {
                    let current = state
                        .device
                        .volumes
                        .get(&fp)
                        .copied()
                        .unwrap_or(DEFAULT_VOLUME)
                        .min(100);
                    if next == current {
                        return;
                    }
                    state.core.set_device_volume(&fp, next);
                    if next == DEFAULT_VOLUME {
                        state.device.volumes.remove(&fp);
                    } else {
                        state.device.volumes.insert(fp.clone(), next);
                    }
                    cx.notify();
                });
            })
            .render(theme);
        list = list.child(slider);
    }
    section = section.child(list);
    section
}

#[allow(clippy::too_many_arguments)]
fn share_toggle(
    state: &Entity<AppState>,
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    on: bool,
    set: fn(&mut SharingPrefs, bool),
    permission: Option<PermissionId>,
    theme: &theme::Theme,
) -> AnyElement {
    let entity = state.clone();
    Toggle::new(id, label, on)
        .hint(hint)
        .on_change(move |value, _window, cx| {
            entity.update(cx, |state, cx| {
                // Preflight: a feature whose OS permission is reliably missing is not turned on;
                // an inline card explains why and offers the exact settings pane instead.
                if value
                    && let Some(permission) = permission
                    && let Some(current) = state.permissions.iter().find(|p| p.id == permission)
                {
                    if current.status == PermissionStatus::Missing {
                        state.permission_block = Some(permission);
                        cx.notify();
                        return;
                    }
                    if current.status == PermissionStatus::Unknown {
                        // macOS Microphone: show the OS prompt now instead of waiting for a
                        // remote device to ask. Other permissions have no preflight prompt.
                        tenkai_core::platform::request_permission(permission);
                    }
                }
                state.permission_block = None;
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
