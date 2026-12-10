//! Home: the live device list the A2 bridge feeds, plus links to every panel it hosts (S2 fills it in).

use gpui::prelude::*;
use gpui::*;
use tenkai_core::network::discovery::Peer;

use super::{accent, card, link, page_heading, Shell, FAINT, MUTED, OK, RAISED, TEXT, WARN};
use crate::state::{AppState, Route};

pub fn render(state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    let accent_color = accent(cx);
    let peers = s.live_peers();
    let live = peers.len();
    let paired = s.device.paired.len();
    let screens = s.screens.len();

    let mut list = div().flex().flex_col().gap_2();
    if peers.is_empty() {
        list = list.child(div().text_sm().text_color(rgb(MUTED)).child(
            "No device heard yet. Tenkai announces itself on UDP 53318 every few seconds; a device on another network needs its address added by hand.",
        ));
    }
    for peer in peers {
        list = list.child(peer_row(peer, s.is_paired(&peer.info.fingerprint), accent_color));
    }

    let mut links = div().flex().flex_row().flex_wrap().gap_2();
    for route in [
        Route::AddHost,
        Route::Devices,
        Route::Checks,
        Route::Calibrate,
        Route::Mark,
        Route::Portal,
        Route::Transfers,
        Route::Sharing,
        Route::Pointer,
        Route::Outbox,
        Route::ClipHistory,
        Route::Remote,
        Route::Terminal,
        Route::Pairing,
        Route::About,
        Route::UpdatePrompt,
    ] {
        links = links.child(link(state, route, route.title(), cx));
    }

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(page_heading(
            Route::Home,
            "Nearby devices, the connection check, add-by-IP, and every panel this window hosts.",
        ))
        .child(
            card()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(div().size_2().rounded_full().bg(accent_color))
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Nearby · {live} live"))),
                        )
                        .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{paired} paired · {screens} screen(s)"))),
                )
                .child(list),
        )
        .child(card().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Panels")).child(links))
        .child(
            div()
                .text_xs()
                .text_color(rgb(FAINT))
                .child("Live rows come from Core's Event channel through Entity<AppState>; the buttons are the S2–S11 stubs."),
        )
        .into_any_element()
}

fn peer_row(peer: &Peer, paired: bool, accent: gpui::Rgba) -> Div {
    let status = if paired { OK } else { WARN };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .p_3()
        .rounded_lg()
        .bg(rgb(RAISED))
        .child(div().size_2().rounded_full().bg(if paired { accent } else { rgb(OK) }))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(rgb(TEXT)).child(peer.info.alias.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(format!("{} · {} · proto {} · port {}", peer.info.os, peer.addr, peer.info.proto, peer.info.kvm_port)),
                ),
        )
        .child(
            div()
                .px_2()
                .py_0p5()
                .rounded_full()
                .bg(rgb(status).alpha(0.14))
                .text_xs()
                .text_color(rgb(status))
                .child(if paired { "paired" } else { "not paired" }),
        )
}
