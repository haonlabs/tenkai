//! One file per screen (plan §4). A2 leaves a working stub in each, plus the shell that switches
//! between them; the S*/T1 pieces replace their own file and nothing else.
//!
//! Every view renders from [`AppState`] (`read(cx)`) and changes it through the entity, so the
//! window re-renders from Core events alone. No view holds its own copy of Core data.

use gpui::prelude::*;
use gpui::*;

use crate::state::{AppState, Route};

pub mod about;
pub mod add_host;
pub mod calibrate;
pub mod checks;
pub mod clip_history;
pub mod devices;
pub mod home;
pub mod mark;
pub mod outbox;
pub mod pairing;
pub mod pointer;
pub mod portal;
pub mod remote;
pub mod sharing;
pub mod terminal;
pub mod title_bar;
pub mod transfers;
pub mod update_prompt;

// The palette A1 replaces with `theme.rs` (CSS `--tk-*` tokens). Kept here so the stubs look like
// the app they stand in for and so no view invents a colour of its own.
pub const SURFACE: u32 = 0x161c2b;
#[allow(dead_code)] // the rows still being ported use these
pub const RAISED: u32 = 0x1d2436;
pub const TEXT: u32 = 0xe7ebf4;
pub const MUTED: u32 = 0x8b93a7;
#[allow(dead_code)] // kept for a stub that a later piece may still fill in
pub const FAINT: u32 = 0x697189;
#[allow(dead_code)]
pub const OK: u32 = 0x6ee7a8;
#[allow(dead_code)]
pub const WARN: u32 = 0xf2b24f;
pub const BORDER: u32 = 0xffffff14;

/// The accent comes from the theme global, which the app seeds from `settings.look`.
pub fn accent(cx: &App) -> Rgba {
    tenkai_app::theme::accent(cx)
}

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

/// The main window: title bar, sidebar, and whichever page `state.route` names.
pub struct Shell {
    state: Entity<AppState>,
    terminal: Entity<terminal::TerminalView>,
    observed_bounds: bool,
}

impl Shell {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let terminal = cx.new(|cx| terminal::TerminalView::new(state.clone(), cx));
        Self { state, terminal, observed_bounds: false }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let accent = accent(cx);
        let theme = tenkai_app::theme::current(window, cx);
        // The Windows caption glyphs follow the maximised state; repaint on resize.
        if !self.observed_bounds {
            self.observed_bounds = true;
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()).detach();
        }
        let route = state.route;
        let peers = state.live_peers().len();
        let paired = state.device.paired.len();
        let screens = state.screens.len();
        let status = match &state.kvm {
            Some(kvm) => format!("driving {} @ {:.0}%", kvm.device, kvm.y * 100.0),
            None if state.locked => "cursor lock on".to_string(),
            None => "home".to_string(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.ink)
            .text_color(theme.fg)
            .font_family(".SystemUIFont")
            .on_action(cx.listener(|_this, _: &crate::HideMain, window, _cx| window.remove_window()))
            .child(title_bar::render(&self.state, &theme, window.is_maximized(), cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar(&self.state, route, accent, &theme, peers, paired, cx))
                    .child(
                        div()
                            .id("page")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .bg(theme.ink)
                            .text_color(theme.fg)
                            .p_6()
                            .child(page(route, &self.state, &self.terminal, &theme, window, cx)),
                    ),
            )
            .child(
                div()
                    .h(px(24.))
                    .flex_none()
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_t_1()
                    .border_color(theme.line)
                    .text_xs()
                    .text_color(theme.faint)
                    .child(format!("{peers} live · {paired} paired · {screens} screen(s)"))
                    .child(status),
            )
            // A pairing request covers the whole window, sidebar included, wherever the user is.
            .when_some(pairing::prompt_modal(&self.state, &theme, cx), |shell, prompt| shell.child(prompt))
    }
}

fn sidebar(
    state: &Entity<AppState>,
    route: Route,
    accent: Rgba,
    theme: &tenkai_app::theme::Theme,
    peers: usize,
    paired: usize,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    div()
        .id("sidebar")
        .w(px(208.))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .gap_0p5()
        .p_3()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(theme.line)
        .bg(theme.raised)
        .child(section_label(theme, "Nearby"))
        .child(nav_item(state, Route::Home, route, format!("Home · {peers} live"), accent, theme, cx))
        .child(nav_item(state, Route::Devices, route, "Devices".into(), accent, theme, cx))
        .child(nav_item(state, Route::Pairing, route, "Pairing".into(), accent, theme, cx))
        .child(section_label(theme, "This computer"))
        .child(nav_item(state, Route::Checks, route, "Checks".into(), accent, theme, cx))
        .child(nav_item(state, Route::Calibrate, route, "Calibrate".into(), accent, theme, cx))
        .child(nav_item(state, Route::Mark, route, "Marks".into(), accent, theme, cx))
        .child(nav_item(state, Route::Portal, route, "Portal".into(), accent, theme, cx))
        .child(section_label(theme, "Across the link"))
        .child(nav_item(state, Route::Transfers, route, "Transfers".into(), accent, theme, cx))
        .child(nav_item(state, Route::Remote, route, "Remote".into(), accent, theme, cx))
        .child(nav_item(state, Route::Terminal, route, "Terminal".into(), accent, theme, cx))
        .child(nav_item(state, Route::ClipHistory, route, "Clip history".into(), accent, theme, cx))
        .child(nav_item(state, Route::Outbox, route, "Outbox".into(), accent, theme, cx))
        .child(section_label(theme, "This app"))
        .child(nav_item(state, Route::Sharing, route, "Sharing".into(), accent, theme, cx))
        .child(nav_item(state, Route::Pointer, route, "Pointer".into(), accent, theme, cx))
        .child(nav_item(state, Route::About, route, "About".into(), accent, theme, cx))
        .child(nav_item(state, Route::UpdatePrompt, route, "Update".into(), accent, theme, cx))
        .child(div().flex_1())
        .child(div().text_xs().text_color(theme.faint).child(format!("{paired} paired · GPUI shell A2")))
}

fn section_label(theme: &tenkai_app::theme::Theme, text: &'static str) -> Div {
    div().px_2().pt_3().pb_1().text_xs().text_color(theme.faint).child(text)
}

fn nav_item(
    state: &Entity<AppState>,
    target: Route,
    current: Route,
    label: String,
    accent: Rgba,
    theme: &tenkai_app::theme::Theme,
    cx: &Context<Shell>,
) -> Stateful<Div> {
    let active = target == current;
    let entity = state.clone();
    let wash = theme.wash(0.06);
    let muted = theme.muted;
    let text = theme.fg;
    let accent_text = theme.accent_text;
    div()
        .id(("nav", target as usize))
        .px_2()
        .py_1()
        .rounded_md()
        .text_sm()
        .cursor_pointer()
        .when(active, |d| d.bg(accent.alpha(0.16)).text_color(accent_text))
        .when(!active, |d| d.text_color(muted).hover(move |s| s.bg(wash).text_color(text)))
        .child(label)
        .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
            entity.update(cx, |state, cx| {
                state.go(target);
                cx.notify();
            });
        }))
}

/// Dispatch one page; adding a `Route` without a view is a compile error here.
///
/// `&mut` so a screen can create a widget entity during its first paint (Home's add-by-IP field),
/// and `theme`/`window` for the screen's colours (dark or light).
fn page(
    route: Route,
    state: &Entity<AppState>,
    terminal: &Entity<terminal::TerminalView>,
    theme: &tenkai_app::theme::Theme,
    window: &Window,
    cx: &mut Context<Shell>,
) -> AnyElement {
    match route {
        Route::Home => home::render(state, cx),
        Route::Devices => devices::render(state, cx),
        Route::AddHost => add_host::render(state, cx),
        Route::Mark => mark::render(state, theme, cx),
        Route::Pairing => pairing::render(state, theme, cx),
        Route::Checks => checks::render(state, theme, cx),
        Route::Calibrate => calibrate::render(state, window, cx),
        Route::Portal => portal::render(state, theme, cx),
        Route::Transfers => transfers::render(state, cx),
        Route::Sharing => sharing::render(state, cx),
        Route::Pointer => pointer::render(state, cx),
        Route::Outbox => outbox::render(state, theme, cx),
        Route::ClipHistory => clip_history::render(state, theme, cx),
        Route::Remote => remote::render(state, cx),
        Route::Terminal => terminal.clone().into_any_element(),
        Route::About => about::render(state, theme, cx),
        Route::UpdatePrompt => update_prompt::render(state, theme, cx),
    }
}

/// Heading shared by every page: screen name, the piece that fills it in, and the plan note.
#[allow(dead_code)]
pub fn stub_page(route: Route, note: &str, state: &Entity<AppState>, cx: &Context<Shell>) -> AnyElement {
    let s = state.read(cx);
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(page_heading(route, note))
        .child(
            card()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT))
                        .child(format!("Empty page, filled by {}.", route.piece())),
                )
                .child(div().text_sm().text_color(rgb(MUTED)).child(
                    "A2 lays down the shell, the state bridge and this file; the screen's own behaviour comes with its piece. Nothing here is wired to Core yet.",
                ))
                .child(link(state, Route::Home, "← Home", cx)),
        )
        .child(piece_notes(route, s))
        .into_any_element()
}

/// Every page starts with this: what the screen is for and who owns it.
pub fn page_heading(route: Route, note: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(route.title()))
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(rgba(0xffffff10))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(route.piece()),
                ),
        )
        .child(div().text_sm().text_color(rgb(MUTED)).child(note.to_string()))
}

/// The plan's own one-liner for each screen, so a stub says what belongs there.
#[allow(dead_code)]
fn piece_notes(route: Route, state: &AppState) -> Div {
    let note = match route {
        Route::Home => "Nearby devices with status labels, the connection check, add-by-IP, and links to the panels.",
        Route::Devices => "Device rows and the native context menu (copy name, place, control, forget).",
        Route::AddHost => "Type an address for networks that drop discovery multicast.",
        Route::Mark => "The Lingkar rings, the Cakrawala device mark and the Bintik mascot slot.",
        Route::Pairing => "The 6-digit code sheet, badges, notes and the connection check.",
        Route::Checks => "Troubleshoot steps: permissions, firewall, lock screen, last crossing.",
        Route::Calibrate => "The desk map: drag each device to an edge, snapping and free spans.",
        Route::Portal => "The edge overlay: glow, transfer pulse and the blocked-reason pill.",
        Route::Transfers => "Progress, speed, time left, cancel and reveal.",
        Route::Sharing => "What paired devices may open here, and where received files go.",
        Route::Pointer => "Pointer speed, scroll speed and cursor preferences.",
        Route::Outbox => "Files from Send To / Open With, waiting for a device.",
        Route::ClipHistory => "Recent clipboard items; click to copy again.",
        Route::Remote => "Open share, terminal, listen, mic, mirroring, with stopped events.",
        Route::Terminal => "The full-window remote shell (alacritty_terminal + a GPUI grid).",
        Route::About => "Version, release notes, permission fixes, diagnostics, licences.",
        Route::UpdatePrompt => "A newer Tenkai: notes, install with progress, or the download page.",
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_sm()
        .text_color(rgb(MUTED))
        .child(div().text_xs().text_color(rgb(FAINT)).child("What goes here (plan §4)"))
        .child(note)
        .child(div().text_xs().text_color(rgb(FAINT)).child("Settings.look, mirrored by the state bridge"))
        .child(div().text_xs().child(state.look_line()))
}

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_xl()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgba(BORDER))
}

/// A button that goes to `route`. Shared by Home and the panels.
pub fn link(state: &Entity<AppState>, route: Route, label: impl Into<String>, cx: &Context<Shell>) -> Stateful<Div> {
    let entity = state.clone();
    let label = label.into();
    div()
        .id(ElementId::Name(format!("link-{}-{label}", route as usize).into()))
        .px_3()
        .py_1p5()
        .rounded_md()
        .bg(rgba(0xffffff10))
        .text_sm()
        .text_color(rgb(TEXT))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff1f)))
        .child(label)
        .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
            entity.update(cx, |state, cx| {
                state.go(route);
                cx.notify();
            });
        }))
}
