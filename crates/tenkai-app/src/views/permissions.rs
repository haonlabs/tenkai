//! The permission checklist shared by Home, About and Sharing. Home lists what needs attention on
//! every tab; About lists every permission and its status; Sharing uses the same rows before a
//! feature switch is turned on.

use gpui::prelude::*;
use gpui::*;
use tenkai_app::fonts;
use tenkai_app::theme::Theme;
use tenkai_app::ui::Button;
use tenkai_core::platform::{self, Feature, Permission, PermissionId, PermissionStatus};

use crate::state::AppState;

fn feature_enabled(state: &AppState, feature: Feature) -> bool {
    let sharing = &state.device.sharing;
    match feature {
        Feature::Sound => sharing.sound,
        Feature::Microphone => sharing.mic,
        Feature::Notifications => sharing.notifications,
    }
}

/// Permissions that need attention right now: missing required ones, and enabled features whose
/// permission is missing or has to be checked at use.
pub fn attention(state: &AppState) -> Vec<&Permission> {
    platform::attention(&state.permissions, |f| feature_enabled(state, f))
}

fn action_label(p: &Permission) -> &'static str {
    match p.id {
        PermissionId::Firewall => "Allow through Windows Firewall",
        PermissionId::Accessibility => "Open System Settings",
        _ => "Open Settings",
    }
}

/// Run a permission's fix: firewall UAC on Windows, otherwise the exact settings deep link.
fn act(id: PermissionId, entity: Entity<AppState>, cx: &mut App) {
    if id == PermissionId::Firewall {
        let core = entity.read(cx).core.clone();
        let c = core.clone();
        entity.update(cx, |state, cx| {
            state.permission_notice = None;
            cx.notify();
        });
        let (tx, rx) = tokio::sync::oneshot::channel();
        core.handle().spawn(async move {
            let _ = tx.send(c.allow_firewall().await);
        });
        cx.spawn(async move |cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err("Tenkai closed before that finished".into()));
            entity.update(cx, |state, cx| {
                state.permission_notice = result.err();
                cx.notify();
            });
        })
        .detach();
        return;
    }
    let error = platform::open_permission_settings(id).err();
    if let Some(e) = &error {
        log::warn!("opening permission settings failed: {e}");
    }
    entity.update(cx, |state, cx| {
        state.permission_notice = error;
        cx.notify();
    });
}

fn fix_button(
    key: impl Into<ElementId>,
    p: &Permission,
    state: &Entity<AppState>,
    theme: &Theme,
    small: bool,
) -> AnyElement {
    let entity = state.clone();
    let id = p.id;
    let mut button = Button::new(key, action_label(p));
    button = if small {
        button.quiet().small()
    } else {
        button.secondary().small()
    };
    button
        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
            act(id, entity.clone(), cx);
        })
        .render(theme)
        .into_any_element()
}

fn dot(status: PermissionStatus, theme: &Theme) -> Div {
    let color = match status {
        PermissionStatus::Missing => theme.accent,
        PermissionStatus::Granted => theme.muted,
        PermissionStatus::Unknown => theme.faint,
    };
    div().size(px(8.)).rounded_full().bg(color).flex_none()
}

fn status_text(p: &Permission, theme: &Theme) -> Div {
    let color = if p.is_missing() {
        theme.danger
    } else {
        theme.muted
    };
    div()
        .flex_none()
        .text_size(px(12.))
        .text_color(color)
        .child(p.status.label())
}

fn row(
    index: usize,
    p: &Permission,
    state: &Entity<AppState>,
    theme: &Theme,
    show_status: bool,
) -> Div {
    let mut r = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(dot(p.status, theme))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .font_family(fonts::DISPLAY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .text_color(theme.fg)
                        .child(p.title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .child(p.why),
                ),
        );
    if show_status || p.status == PermissionStatus::Unknown {
        r = r.child(status_text(p, theme));
    }
    if p.status != PermissionStatus::Granted
        && (p.settings.is_some() || p.id == PermissionId::Firewall)
    {
        r = r.child(fix_button(
            ("permission-fix", index),
            p,
            state,
            theme,
            !show_status,
        ));
    }
    r
}

fn notice(theme: &Theme, state: &AppState) -> Option<Div> {
    state.permission_notice.as_ref().map(|message| {
        div()
            .text_size(px(12.))
            .text_color(theme.danger)
            .child(message.clone())
    })
}

/// The persistent Home card, shown on every tab while something needs attention. It goes away by
/// itself once the last missing permission is granted.
pub fn home_panel(state: &Entity<AppState>, app: &AppState, theme: &Theme) -> Option<AnyElement> {
    let rows = attention(app);
    if rows.is_empty() {
        return None;
    }
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(16.))
        .rounded(theme.card_radius())
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .shadow(theme.card_shadow.clone())
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .text_color(theme.fg)
                .child("Permissions"),
        );
    for (i, p) in rows.iter().enumerate() {
        card = card.child(row(i, p, state, theme, false));
    }
    if let Some(message) = notice(theme, app) {
        card = card.child(message);
    }
    Some(card.into_any_element())
}

/// About's full checklist: every permission for this OS, including granted and check-at-use ones.
pub fn about_checklist(state: &Entity<AppState>, app: &AppState, theme: &Theme) -> Option<Div> {
    if app.permissions.is_empty() {
        return None;
    }
    let mut list = div().flex().flex_col().gap(px(14.));
    for (i, p) in app.permissions.iter().enumerate() {
        list = list.child(row(i, p, state, theme, true));
    }
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.faint)
                .child("Permissions"),
        )
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(theme.muted)
                .child(
                    "Tenkai checks these at launch and while it runs. Anything missing also shows \
                     on Home.",
                ),
        )
        .child(list);
    if let Some(message) = notice(theme, app) {
        card = card.child(message);
    }
    Some(card)
}

fn inline_card(
    index: usize,
    p: &Permission,
    state: &Entity<AppState>,
    theme: &Theme,
    blocked: bool,
) -> AnyElement {
    let title = if blocked {
        format!("{} is off", p.title)
    } else {
        format!("{} needs attention", p.title)
    };
    let card = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(theme.node_radius())
        .bg(theme.wash(0.05))
        .border_1()
        .border_color(if blocked { theme.danger } else { theme.line })
        .child(
            div()
                .font_family(fonts::DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.))
                .text_color(theme.fg)
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(theme.muted)
                .child(p.why),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(fix_button(
                    ("permission-inline-fix", index),
                    p,
                    state,
                    theme,
                    false,
                ))
                .when(blocked, |row| {
                    let entity = state.clone();
                    row.child(
                        Button::new(("permission-dismiss", index), "Not now")
                            .quiet()
                            .small()
                            .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                                entity.update(cx, |state, cx| {
                                    state.permission_block = None;
                                    cx.notify();
                                });
                            })
                            .render(theme),
                    )
                }),
        );
    card.into_any_element()
}

/// Sharing's inline cards: a blocked switch (missing permission) or check-at-use guidance for an
/// enabled feature whose permission the OS cannot preflight.
pub fn sharing_hints(
    state: &Entity<AppState>,
    app: &AppState,
    theme: &Theme,
) -> Option<AnyElement> {
    let mut cards: Vec<AnyElement> = Vec::new();
    if let Some(id) = app.permission_block
        && let Some(p) = platform::find(&app.permissions, id)
    {
        cards.push(inline_card(0, p, state, theme, true));
    }
    for feature in [Feature::Microphone, Feature::Sound, Feature::Notifications] {
        if !feature_enabled(app, feature) {
            continue;
        }
        let Some(id) = platform::feature_permission(feature) else {
            continue;
        };
        if app.permission_block == Some(id) {
            continue;
        }
        let Some(p) = platform::find(&app.permissions, id) else {
            continue;
        };
        if p.status == PermissionStatus::Granted {
            continue;
        }
        cards.push(inline_card(cards.len(), p, state, theme, false));
    }
    if cards.is_empty() {
        None
    } else {
        Some(
            div()
                .mt_4()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(cards)
                .into_any_element(),
        )
    }
}
