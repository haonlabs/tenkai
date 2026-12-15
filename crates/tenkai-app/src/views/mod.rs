//! One file per screen (plan §4). The shell draws the title bar, the tab header and body, the
//! floating transfer card and pill, and the sheet over them; each view renders from [`AppState`].
//!
//! Every view renders from [`AppState`] (`read(cx)`) and changes it through the entity, so the
//! window re-renders from Core events alone. No view holds its own copy of Core data.
//!
use gpui::prelude::*;
use gpui::*;

use crate::state::{AppState, Sheet};

pub mod about;
pub mod add_host;
pub mod cable_prompt;
pub mod calibrate;
pub mod checks;
pub mod clip_history;
pub mod devices;
pub mod home;
pub mod mark;
pub mod outbox;
pub mod pairing;
pub mod permissions;
pub mod pointer;
pub mod portal;
pub mod remote;
pub mod sharing;
pub mod terminal;
pub mod title_bar;
pub mod transfers;
pub mod update_prompt;

/// `#rrggbb` → `0xrrggbb`.
pub fn hex_color(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0xffb23e)
}

/// `#rrggbb` → the `Rgba` the theme and widgets take.
pub fn rgba_from_hex(hex: &str) -> Rgba {
    let n = hex_color(hex);
    Rgba {
        r: ((n >> 16) & 0xff) as f32 / 255.0,
        g: ((n >> 8) & 0xff) as f32 / 255.0,
        b: (n & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

/// The main window: title bar, the tab header and body, and the sheets over them.
pub struct Shell {
    state: Entity<AppState>,
    terminal: Entity<terminal::TerminalView>,
    observed_bounds: bool,
    /// Focus target inside a sheet, so Escape reaches `CloseSheet` (and not the terminal).
    sheet_focus: FocusHandle,
    open_sheet: Option<Sheet>,
}

impl Shell {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let terminal = cx.new(|cx| terminal::TerminalView::new(state.clone(), cx));
        let sheet_focus = cx.focus_handle();
        Self {
            state,
            terminal,
            observed_bounds: false,
            sheet_focus,
            open_sheet: None,
        }
    }

    /// The frame over the tabs: a 70% scrim and one centred card. The content draws its own title.
    fn sheet_frame(
        &self,
        sheet: Sheet,
        theme: &tenkai_app::theme::Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = match sheet {
            Sheet::About => 448.,
            Sheet::Update | Sheet::Outbox => 384.,
            #[cfg(debug_assertions)]
            Sheet::Marks => 760.,
            Sheet::Terminal => 384.,
        };
        let content = match sheet {
            Sheet::About => about::render(&self.state, theme, cx),
            Sheet::Update => update_prompt::render(&self.state, theme, cx),
            Sheet::Outbox => outbox::render(&self.state, theme, cx),
            #[cfg(debug_assertions)]
            Sheet::Marks => mark::render(&self.state, theme, cx),
            Sheet::Terminal => unreachable!("the terminal fills the window"),
        };

        let mut scrim = div()
            .id("sheet-scrim")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.ink.alpha(0.7))
            .occlude();
        // Update is the one sheet a scrim click must not dismiss.
        if sheet != Sheet::Update {
            let entity = self.state.clone();
            scrim = scrim.on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                entity.update(cx, |state, cx| {
                    state.close_sheet();
                    cx.notify();
                });
            }));
        }
        scrim
            .child(
                div()
                    .id("sheet-card")
                    .key_context("TENKAI_SHEET")
                    .track_focus(&self.sheet_focus)
                    .w(px(width))
                    .max_h(px(650.))
                    .flex()
                    .flex_col()
                    .rounded(theme.card_radius())
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.line)
                    .shadow(theme.pop_shadow.clone())
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                        cx.stop_propagation();
                    }))
                    .child(content),
            )
            .into_any_element()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tenkai_app::theme::current(window, cx);
        // The Windows caption glyphs follow the maximised state; repaint on resize.
        if !self.observed_bounds {
            self.observed_bounds = true;
            cx.observe_window_bounds(window, |_, _, cx| cx.notify())
                .detach();
        }
        let sheet = self.state.read(cx).sheet;
        // A sheet gets the focus so its Escape binding works; the terminal keeps its own focus.
        if self.open_sheet != sheet {
            self.open_sheet = sheet;
            if sheet.is_some() {
                window.focus(&self.sheet_focus, cx);
            }
        }

        let mut content = div()
            .id("content")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0();
        if sheet == Some(Sheet::Terminal) {
            content = content.child(self.terminal.clone().into_any_element());
        } else {
            content = content.child(
                div()
                    .id("page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .bg(theme.ink)
                    .child(
                        div()
                            .w(px(704.))
                            .mx_auto()
                            .pt(px(24.))
                            .pb(px(32.))
                            .child(home::render(&self.state, window, cx)),
                    ),
            );

            let snap = devices::Snapshot::read(&self.state, cx);
            let transfers_open = !self.state.read(cx).transfers.is_empty();
            if let Some(pill) = home::kvm_strip(&snap, &theme) {
                // The transfer card docks in the bottom-right corner; keep the pill clear of it
                // instead of letting a long notice run underneath.
                let mut strip = div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(20.))
                    .flex()
                    .justify_center();
                strip = if transfers_open {
                    strip.pl(px(20.)).pr(px(360.)).justify_start()
                } else {
                    strip.px(px(20.))
                };
                content = content.child(strip.child(pill));
            }
            if transfers_open {
                content = content.child(
                    div()
                        .absolute()
                        .right(px(20.))
                        .bottom(px(20.))
                        .child(transfers::render(&self.state, cx)),
                );
            }
            if let Some(sheet) = sheet {
                content = content.child(self.sheet_frame(sheet, &theme, cx));
            }
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.ink)
            .text_color(theme.fg)
            .font_family(".SystemUIFont")
            .on_action(
                cx.listener(|_this, _: &crate::HideMain, window, _cx| window.remove_window()),
            )
            .on_action(cx.listener(|this, _: &crate::CloseSheet, _window, cx| {
                let entity = this.state.clone();
                entity.update(cx, |state, cx| {
                    if !matches!(
                        state.sheet,
                        None | Some(Sheet::Update) | Some(Sheet::Terminal)
                    ) {
                        state.close_sheet();
                        cx.notify();
                    }
                });
            }))
            .child(title_bar::render(
                &self.state,
                &theme,
                window.is_maximized(),
                cx,
            ))
            .child(content)
            // The microphone's missing-cable dialog sits under a pairing request, which wins.
            .when_some(
                cable_prompt::modal(&self.state, &theme, cx),
                |shell, modal| shell.child(modal),
            )
            // A pairing request covers the whole window, tabs and sheets included.
            .when_some(
                pairing::prompt_modal(&self.state, &theme, cx),
                |shell, prompt| shell.child(prompt),
            )
    }
}
