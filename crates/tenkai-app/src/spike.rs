//! The A0 windows: the main shell and the click-through edge overlay.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::*;

use crate::native::{NativeWindow, ScreenInfo};
use crate::with_context_menu;

pub const ACCENT: u32 = 0xffb23e;
pub const INK: u32 = 0x0f1420;

#[derive(Default)]
pub struct SpikeState {
    pub screens: Vec<ScreenInfo>,
    pub main_scale: f32,
    pub main_bounds: String,
    pub picked: String,
    pub last_event: String,
    pub hotkey_presses: u32,
    pub overlay_click_through: Option<bool>,
    pub main_click_through: Option<bool>,
    pub overlay_handles: String,
    pub tray_rect: String,
    pub drag_file: String,
    pub app_hidden_once: bool,
}

pub struct MainView {
    state: Entity<SpikeState>,
    native: NativeWindow,
    drag_file: std::path::PathBuf,
    focus_handle: FocusHandle,
    mascot: Arc<RenderImage>,
}

/// GPUI's `svg()` element is a monochrome alpha mask, so a coloured mascot is
/// rasterized from the same source SVG and drawn as an image. The PNG next to
/// this crate is generated from `docs/mascot/ready.svg` (see the A0 note).
pub fn mascot_image() -> Arc<RenderImage> {
    let mut rgba = image::load_from_memory(include_bytes!("../assets/bintik-ready.png"))
        .expect("Bintik PNG is checked in")
        .into_rgba8();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // GPUI expects BGRA
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
}

impl MainView {
    pub fn new(
        state: Entity<SpikeState>,
        native: NativeWindow,
        bounds: Bounds<Pixels>,
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let drag_file = crate::native::drag_demo_file();
        state.update(cx, |s, _| {
            s.main_scale = scale;
            s.main_bounds = format!(
                "{:.0},{:.0} {}×{} logical @ {:.0}x → {}×{} physical",
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
                scale,
                f32::from(bounds.size.width) * scale,
                f32::from(bounds.size.height) * scale,
            );
            s.drag_file = drag_file.display().to_string();
            s.main_click_through = native.ignores_mouse_events();
        });
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            state,
            native,
            drag_file,
            focus_handle,
            mascot: mascot_image(),
        }
    }

    fn note(&self, cx: &mut Context<Self>, text: impl Into<String>) {
        let text = text.into();
        self.state.update(cx, |s, cx| {
            s.last_event = text;
            cx.notify();
        });
    }

    fn pick_files(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("A0 file picker: prove cx.prompt_for_paths".into()),
        });
        let state = self.state.clone();
        cx.spawn(async move |_this, cx| {
            let text = match rx.await {
                Ok(Ok(Some(paths))) => {
                    let names: Vec<String> =
                        paths.iter().map(|p| p.display().to_string()).collect();
                    format!("picked {} path(s): {}", names.len(), names.join(", "))
                }
                Ok(Ok(None)) => "file picker cancelled".into(),
                Ok(Err(e)) => format!("file picker failed: {e}"),
                Err(e) => format!("file picker channel closed: {e}"),
            };
            state.update(cx, |s, cx| {
                s.picked = text;
                cx.notify();
            });
        })
        .detach();
        self.note(cx, "file picker opened");
    }

    fn start_drag(&mut self, cx: &mut Context<Self>) {
        match self.native.start_drag(&self.drag_file) {
            Ok(()) => self.note(
                cx,
                format!("native drag started for {}", self.drag_file.display()),
            ),
            Err(e) => self.note(cx, format!("native drag failed: {e}")),
        }
    }

    fn right_click(&mut self, cx: &mut Context<Self>) {
        let shown = with_context_menu(|menu| self.native.show_context_menu(menu));
        self.note(cx, format!("muda context menu shown: {shown}"));
    }

    fn context_at_cursor(&mut self, cx: &mut Context<Self>) {
        let shown = with_context_menu(|menu| self.native.show_context_menu_at(menu, 360.0, 260.0));
        self.note(cx, format!("muda context menu shown at 360,260: {shown}"));
    }
}

impl Render for MainView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let screens = s.screens.clone();
        let scale = s.main_scale;
        let bounds = s.main_bounds.clone();
        let picked = s.picked.clone();
        let last = s.last_event.clone();
        let presses = s.hotkey_presses;
        let click_through = s.overlay_click_through;
        let main_click_through = s.main_click_through;
        let overlay_handles = s.overlay_handles.clone();
        let tray_rect = s.tray_rect.clone();
        let hidden = s.app_hidden_once;

        let status = |ok: bool, text: String| {
            div()
                .flex()
                .flex_row()
                .gap_2()
                .items_center()
                .child(div().flex_none().size_2().rounded_full().bg(if ok {
                    rgb(0x6ee7a8)
                } else {
                    rgb(0xf2b24f)
                }))
                .child(
                    div()
                        .text_sm()
                        .whitespace_normal()
                        .text_color(rgb(0xd7dce8))
                        .child(text),
                )
        };

        let row = |title: &'static str, detail: String| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .border_b_1()
                .border_color(rgba(0xffffff14))
                .py_2()
                .child(div().text_xs().text_color(rgb(0x8b93a7)).child(title))
                .child(
                    div()
                        .text_sm()
                        .whitespace_normal()
                        .text_color(rgb(0xe7ebf4))
                        .child(detail),
                )
        };

        div()
            .id("main-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgba(0x0f1420f0))
            .text_color(rgb(0xe7ebf4))
            .font_family(".SystemUIFont")
            .on_action(cx.listener(|_, _: &crate::HideMain, window, _cx| {
                window.remove_window();
            }))
            .on_action(cx.listener(|_, _: &crate::OpenTray, _window, _cx| {
                crate::open_tray_menu();
            }))
            .on_action(cx.listener(|this, _: &crate::ShowContext, _window, cx| {
                this.context_at_cursor(cx);
            }))
            .child(
                // Custom title area: the native traffic lights sit at 14,16;
                // this strip is the drag region, and the close button removes
                // the window while the app (and overlay) keep running.
                div()
                    .id("titlebar")
                    .window_control_area(WindowControlArea::Drag)
                    .h(px(52.))
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .pl(px(84.))
                    .pr(px(14.))
                    .border_b_1()
                    .border_color(rgba(0xffffff14))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(div().size_2().rounded_full().bg(rgb(ACCENT)))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Tenkai"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x8b93a7))
                                    .child("GPUI A0 spike · pure Rust, no WebView"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x8b93a7))
                                    .child("Cmd+Q / close hides · tray Quit exits"),
                            )
                            .child(
                                div()
                                    .id("hide")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgba(0xffffff10))
                                    .hover(|s| s.bg(rgba(0xffffff1f)))
                                    .cursor_pointer()
                                    .text_xs()
                                    .child("Hide")
                                    .on_click(cx.listener(|_, _: &ClickEvent, window, _cx| {
                                        window.remove_window();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_4()
                            .items_center()
                            .child(
                                div()
                                    .p_3()
                                    .rounded_2xl()
                                    .bg(rgb(ACCENT).alpha(0.12))
                                    .border_1()
                                    .border_color(rgb(ACCENT).alpha(0.35))
                                    .child(
                                        img(ImageSource::Render(self.mascot.clone())).size(px(96.)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_2xl().font_weight(FontWeight::BOLD).child("Bintik says go"))
                                    .child(
                                        div()
                                            .text_sm()
                                            .whitespace_normal()
                                            .text_color(rgb(0x9aa3b8))
                                            .child("A0: one GPUI window, one edge PopUp, tray, hotkey, picker, drag-out and pixel math. Rendered by Bintik from docs/mascot/ready.svg."),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .whitespace_normal()
                                            .text_color(rgb(ACCENT))
                                            .child(if hidden {
                                                "last hint: window was closed once; tray Open recreated it".to_string()
                                            } else {
                                                "close this window (red light, Cmd+W or Cmd+Q): it goes away, the menu bar icon stays".to_string()
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_3()
                            .child(
                                div()
                                    .id("pick")
                                    .px_4()
                                    .py_2()
                                    .rounded_lg()
                                    .bg(rgb(ACCENT))
                                    .text_color(rgb(INK))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_sm()
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .child("Pick files…")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_files(window, cx))),
                            )
                            .child(
                                div()
                                    .id("drag")
                                    .px_4()
                                    .py_2()
                                    .rounded_lg()
                                    .bg(rgb(0x6ee7a8).alpha(0.16))
                                    .border_1()
                                    .border_color(rgb(0x6ee7a8).alpha(0.45))
                                    .text_sm()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0x6ee7a8).alpha(0.24)))
                                    .child("Drag this file out (native promise)")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _window, cx| this.start_drag(cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("ctx")
                                    .px_4()
                                    .py_2()
                                    .rounded_lg()
                                    .bg(rgba(0xffffff10))
                                    .border_1()
                                    .border_color(rgba(0xffffff1f))
                                    .text_sm()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xffffff1f)))
                                    .child("Right-click for a muda menu (Cmd+Shift+M)")
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(|this, _: &MouseDownEvent, _window, cx| this.right_click(cx)),
                                    ),
                            ),
                    )
                    .child(
                        card("1 · 2  Window + overlay")
                            .child(status(
                                main_click_through == Some(false),
                                format!(
                                    "main window: transparent background, custom title area, native traffic lights; ignoresMouseEvents = {:?}",
                                    main_click_through
                                ),
                            ))
                            .child(status(
                                click_through == Some(true),
                                format!(
                                    "edge PopUp click-through = {:?} (read back from NSWindow; handles {})",
                                    click_through, overlay_handles
                                ),
                            ))
                            .child(row(
                                "overlay",
                                "WindowKind::PopUp, focus:false, show:true, transparent, right edge; prepared through tenkai-core platform::OverlayWindow".into(),
                            )),
                    )
                    .child(
                        card("3 · 4  Tray + hotkey")
                            .child(row("tray-icon + muda", format!("tray rect: {}", if tray_rect.is_empty() { "not laid out yet".to_string() } else { tray_rect })))
                            .child(row("global-hotkey", format!("Ctrl+Alt+V pressed {presses} time(s); each press reopens this window")))
                            .child(row("last event", last)),
                    )
                    .child(
                        card("5 · 6  Picker + drag-out")
                            .child(row("picker result", if picked.is_empty() { "nothing picked yet".to_string() } else { picked }))
                            .child(row("drag source", format!("{} (tenkai_core::platform::drag_start → NSFilePromiseProvider)", self.drag_file.display()))),
                    )
                    .child(
                        card("7 · physical vs logical pixels on this Mac").child(row(
                            "window mapping",
                            format!("{bounds}; GPUI window scale = {scale}x"),
                        ))
                        .children(screens.iter().map(|screen| {
                            let (px, py, pw, ph) = screen.physical(0.0, 0.0);
                            row(
                                "display",
                                format!(
                                    "#{} {} · AppKit logical {}×{} at ({:.0},{:.0}) @ {:.0}x → KVM physical {}×{} at ({:.0},{:.0}){}",
                                    screen.index,
                                    screen.name,
                                    screen.width,
                                    screen.height,
                                    screen.origin_x,
                                    screen.origin_y,
                                    screen.scale,
                                    pw,
                                    ph,
                                    px,
                                    py,
                                    if screen.main { " · main" } else { "" },
                                ),
                            )
                        }))
                        .child(row(
                            "KVM space",
                            "physical px, top-left of the primary display is (0,0); AppKit frames are bottom-left, already flipped here".into(),
                        )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .whitespace_normal()
                            .text_color(rgb(0x697189))
                            .child("A0 fixture · close-to-tray, Cmd+Q hides, tray Quit is the only exit; logout/restart/shutdown are never intercepted"),
                    ),
            )
    }
}

fn card(_id: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded_xl()
        .bg(rgba(0xffffff08))
        .border_1()
        .border_color(rgba(0xffffff14))
}

pub struct OverlayView {
    mascot: Arc<RenderImage>,
}

impl OverlayView {
    pub fn new() -> Self {
        Self {
            mascot: mascot_image(),
        }
    }
}

impl Render for OverlayView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(rgb(ACCENT).alpha(0.18))
            .border_l(px(5.))
            .border_color(rgb(ACCENT))
            .child(img(ImageSource::Render(self.mascot.clone())).size(px(64.)))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(rgb(0x0f1420).alpha(0.82))
                    .text_color(rgb(0xe7ebf4))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Tenkai overlay"),
            )
            .child(
                div()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .bg(rgb(0x0f1420).alpha(0.72))
                    .text_color(rgb(0x9aa3b8))
                    .text_xs()
                    .child("PopUp · focus:false · click-through"),
            )
    }
}
