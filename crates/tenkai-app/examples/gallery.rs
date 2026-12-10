//! A1 gallery: every widget in the kit, in the light and dark palettes.
//!
//! ```sh
//! cargo run -p tenkai-app --example gallery
//! GALLERY_MODE=light cargo run -p tenkai-app --example gallery
//! GALLERY_MODE=dark  cargo run -p tenkai-app --example gallery
//! ```
//!
//! The window follows the system appearance by default; the Light/Dark/System
//! buttons and the accent swatches exercise the same globals the real views use.

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;

use tenkai_app::fonts;
use tenkai_app::sound;
use tenkai_app::theme::{self, Mode, SWATCHES};
use tenkai_app::ui::{
    self, Badge, Button, Disclosure, Modal, Progress, Section, Slider, TextInput, Toggle, Tone,
};

actions!(gallery, [Quit]);

struct Gallery {
    field: Entity<TextInput>,
    speed: f32,
    sound_on: bool,
    smooth_scroll: bool,
    auto_hide: bool,
    disclosure_open: bool,
    sheet_open: bool,
    progress: f32,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::follow_system_appearance(window);
        let field = cx.new(|cx| TextInput::new("10.0.0.2", cx));
        cx.observe(&field, |_, _, cx| cx.notify()).detach();
        if std::env::var("GALLERY_FOCUS").is_ok() {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        Self {
            field,
            speed: 0.5,
            sound_on: sound::enabled(),
            smooth_scroll: true,
            auto_hide: false,
            disclosure_open: true,
            sheet_open: std::env::var("GALLERY_SHEET").is_ok(),
            progress: 0.62,
        }
    }

    fn speed_label(&self) -> String {
        let speed = 0.25 * 16.0f32.powf(self.speed);
        format!("{speed:.2}×")
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::current(window, cx);
        let weak = cx.entity().downgrade();

        let header = gpui::div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(24.))
            .pt(px(18.))
            .pb(px(14.))
            .border_b_1()
            .border_color(theme.line)
            .child(
                gpui::div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                gpui::div()
                                    .font_family(fonts::BODY)
                                    .text_size(px(11.))
                                    .text_color(theme.muted)
                                    .child("A1 · Tenkai GPUI"),
                            )
                            .child(
                                gpui::div()
                                    .font_family(fonts::DISPLAY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(26.))
                                    .text_color(theme.fg)
                                    .child("Widget kit"),
                            )
                            .child(
                                gpui::div()
                                    .font_family(fonts::BODY)
                                    .text_size(px(12.))
                                    .text_color(theme.muted)
                                    .child("Theme, fonts, click sound and the eight controls every screen uses."),
                            ),
                    )
                    .child({
                        let current = theme::mode(cx);
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .children([Mode::System, Mode::Light, Mode::Dark].into_iter().map(
                                |mode| {
                                    let button = if mode == current {
                                        Button::new(format!("mode-{}", mode.label()), mode.label())
                                            .accent()
                                            .small()
                                    } else {
                                        Button::new(format!("mode-{}", mode.label()), mode.label())
                                            .quiet()
                                            .small()
                                    };
                                    button
                                        .on_click(move |_, _, cx: &mut App| {
                                            theme::set_mode(cx, mode);
                                        })
                                        .render(&theme)
                                },
                            ))
                            .child(
                                gpui::div()
                                    .ml(px(6.))
                                    .font_family(fonts::BODY)
                                    .text_size(px(11.))
                                    .text_color(theme.faint)
                                    .child("GALLERY_MODE=light|dark for captures"),
                            )
                    }),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        gpui::div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(
                                gpui::div()
                                    .font_family(fonts::BODY)
                                    .text_size(px(11.))
                                    .text_color(theme.muted)
                                    .child("Accent"),
                            )
                            .children(SWATCHES.into_iter().enumerate().map(|(index, (name, color))| {
                                let selected = theme.accent == color;
                                gpui::div()
                                    .id(("swatch", index))
                                    .role(Role::Button)
                                    .aria_label(format!("Accent {name}"))
                                    .size(px(22.))
                                    .rounded_full()
                                    .bg(color)
                                    .border_2()
                                    .border_color(if selected { theme.fg } else { theme.line })
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx: &mut App| {
                                        sound::tick();
                                        theme::set_accent(cx, color);
                                    })
                            }))
                            .child(
                                gpui::div()
                                    .ml(px(6.))
                                    .font_family(fonts::BODY)
                                    .text_size(px(11.))
                                    .text_color(theme.faint)
                                    .child("repaints every window, like settings.look"),
                            ),
                    )
                    .child({
                        let weak = weak.clone();
                        Toggle::new("sound-toggle", "Click sound", self.sound_on)
                            .hint("One blip per press")
                            .on_change(move |on, _window, cx| {
                                sound::set_enabled(on);
                                weak.update(cx, |this, cx| {
                                    this.sound_on = on;
                                    cx.notify();
                                })
                                .ok();
                            })
                            .render(&theme)
                    }),
            );

        let buttons = Section::new("Buttons")
            .subtitle("Primary, accent, quiet and danger; every press ticks in sound.rs")
            .child(
                gpui::div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(Button::new("btn-primary", "Send files").render(&theme))
                    .child(
                        Button::new("btn-accent", "Pair device")
                            .accent()
                            .render(&theme),
                    )
                    .child(Button::new("btn-quiet", "Change…").quiet().render(&theme))
                    .child(Button::new("btn-danger", "Forget").danger().render(&theme))
                    .child(
                        Button::new("btn-disabled", "Offline")
                            .disabled(true)
                            .render(&theme),
                    ),
            );

        let toggles = Section::new("Toggles")
            .subtitle("Switch anatomy: 40 × 24 track, 20 px knob")
            .child({
                let weak = weak.clone();
                Toggle::new("toggle-smooth", "Smooth scrolling", self.smooth_scroll)
                    .hint("Send whole wheel notches as small steps")
                    .on_change(move |on, _window, cx| {
                        weak.update(cx, |this, cx| {
                            this.smooth_scroll = on;
                            cx.notify();
                        })
                        .ok();
                    })
                    .render(&theme)
            })
            .child({
                let weak = weak.clone();
                Toggle::new(
                    "toggle-autohide",
                    "Hide the glow until needed",
                    self.auto_hide,
                )
                .hint("Invisible until the cursor nears the portal")
                .on_change(move |on, _window, cx| {
                    weak.update(cx, |this, cx| {
                        this.auto_hide = on;
                        cx.notify();
                    })
                    .ok();
                })
                .render(&theme)
            })
            .child(
                Toggle::new("toggle-disabled", "Its microphone", false)
                    .hint("Off and unavailable until paired")
                    .disabled(true)
                    .render(&theme),
            );

        let slider = Section::new("Slider")
            .subtitle("Controlled 0..1; the scroll-speed panel maps this to 0.25–4×")
            .child({
                let weak = weak.clone();
                Slider::new(
                    "speed-slider",
                    "Scroll speed on the other device",
                    self.speed,
                )
                .value_text(self.speed_label())
                .on_change(move |value, _window, cx| {
                    weak.update(cx, |this, cx| {
                        this.speed = value;
                        cx.notify();
                    })
                    .ok();
                })
                .render(&theme)
            })
            .child(
                gpui::div()
                    .font_family(fonts::BODY)
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child("Drag or click anywhere on the track; the knob follows the value."),
            );

        let text_input = Section::new("Text input")
            .subtitle("Caret, selection, IME and the platform clipboard")
            .child(self.field.clone())
            .child(
                gpui::div()
                    .font_family(fonts::BODY)
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child({
                        let value = self.field.read(cx).value();
                        if value.is_empty() {
                            "Typed value: (empty; the grey text is the placeholder)".to_string()
                        } else {
                            format!("Typed value: “{value}”")
                        }
                    }),
            );

        let disclosure = Section::new("Disclosure")
            .subtitle("Controlled summary; the caller owns the open flag")
            .child({
                let weak = weak.clone();
                Disclosure::new("advanced", "Advanced network", self.disclosure_open)
                    .on_toggle(move |open, _window, cx| {
                        weak.update(cx, |this, cx| {
                            this.disclosure_open = open;
                            cx.notify();
                        })
                        .ok();
                    })
                    .child(
                        gpui::div()
                            .font_family(fonts::BODY)
                            .text_size(px(12.5))
                            .line_height(px(19.))
                            .text_color(theme.muted)
                            .child("Discovery uses UDP 53318 and falls back to hosts you add by hand when a network drops multicast."),
                    )
                    .child(
                        gpui::div()
                            .flex()
                            .gap(px(8.))
                            .child(Button::new("disclosure-add", "Add a host…").quiet().small().render(&theme))
                            .child(Button::new("disclosure-copy", "Copy diagnostics").quiet().small().render(&theme)),
                    )
                    .render(&theme)
            });

        let progress = Section::new("Progress and badges")
            .subtitle("Transfer rows and the state pills on device tiles")
            .child({
                let weak = weak.clone();
                Progress::new("transfer-1", "Tenkai_0.10.0_aarch64.dmg", self.progress)
                    .detail("24.6 MB/s · 6 s left")
                    .on_cancel(move |_, _, cx| {
                        weak.update(cx, |this, cx| {
                            this.progress = 0.0;
                            cx.notify();
                        })
                        .ok();
                    })
                    .render(&theme)
            })
            .child(
                gpui::div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(Badge::new("Paired").tone(Tone::Accent).render(&theme))
                    .child(
                        Badge::new("Waiting")
                            .tone(Tone::Accent)
                            .dot(true)
                            .render(&theme),
                    )
                    .child(Badge::new("Blocked").tone(Tone::Danger).render(&theme))
                    .child(Badge::new("Offline").tone(Tone::Muted).render(&theme))
                    .child(Badge::new("3 devices").render(&theme)),
            )
            .child(
                Progress::new("transfer-2", "photo-library.zip", 0.18)
                    .detail("4.1 MB/s · 2 min left")
                    .render(&theme),
            );

        let sheet = Section::new("Sheet")
            .subtitle("Modal over a dimmed, click-blocking backdrop")
            .child(
                gpui::div().flex().child(
                    Button::new("open-sheet", "Forget a device…")
                        .danger()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sheet_open = true;
                            cx.notify();
                        }))
                        .render(&theme),
                ),
            )
            .child(
                gpui::div()
                    .font_family(fonts::BODY)
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child(
                        "The sheet is the last child of the window root, as in every real screen.",
                    ),
            );

        let left = gpui::div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .flex_1()
            .child(buttons.render(&theme))
            .child(toggles.render(&theme))
            .child(slider.render(&theme));

        let right = gpui::div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .flex_1()
            .child(text_input.render(&theme))
            .child(disclosure.render(&theme))
            .child(progress.render(&theme))
            .child(sheet.render(&theme));

        let mut root = gpui::div()
            .id("gallery-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.ink)
            .text_color(theme.fg)
            .font_family(fonts::BODY)
            .child(header)
            .child(
                gpui::div()
                    .id("gallery-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(20.))
                    .child(
                        gpui::div()
                            .flex()
                            .items_start()
                            .gap(px(14.))
                            .child(left)
                            .child(right),
                    ),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(24.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(theme.line)
                    .font_family(fonts::BODY)
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child("A1 gallery · every widget, two appearances · Cmd/Ctrl+Q quits")
                    .child(gpui::div().child("Outfit by the Outfit Project Authors (OFL-1.1)")),
            );

        if self.sheet_open {
            root = root.child(
                Modal::new("forget-sheet", "Forget this device?")
                    .text("Its pairing and portal are removed from this computer. You can pair again from Home.")
                    .footer(
                        Button::new("sheet-cancel", "Cancel")
                            .quiet()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sheet_open = false;
                                cx.notify();
                            }))
                            .render(&theme),
                    )
                    .footer(
                        Button::new("sheet-forget", "Forget")
                            .danger()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sheet_open = false;
                                cx.notify();
                            }))
                            .render(&theme),
                    )
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.sheet_open = false;
                        cx.notify();
                    }))
                    .render(&theme),
            );
        }

        root
    }
}

fn main() {
    env_logger::init();
    application().run(|cx: &mut App| {
        if let Err(e) = fonts::install(cx) {
            log::error!("{e}");
        }
        ui::bind_keys(cx);
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("ctrl-q", Quit, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());

        if let Ok(mode) = std::env::var("GALLERY_MODE") {
            let mode = match mode.to_ascii_lowercase().as_str() {
                "light" => Mode::Light,
                "dark" => Mode::Dark,
                _ => Mode::System,
            };
            theme::set_mode(cx, mode);
        }
        if let Ok(name) = std::env::var("GALLERY_ACCENT")
            && let Some((_, color)) = SWATCHES
                .iter()
                .find(|(candidate, _)| candidate.eq_ignore_ascii_case(&name))
        {
            theme::set_accent(cx, *color);
        }

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(60.), px(50.)),
                size(px(1180.), px(1080.)),
            ))),
            window_min_size: Some(size(px(980.), px(760.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Tenkai widget gallery".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            ..Default::default()
        };
        let opening = cx.open_window(options, |window, cx| cx.new(|cx| Gallery::new(window, cx)));
        cx.spawn(async move |cx| {
            if let Ok(handle) = opening.await {
                cx.update(|cx| {
                    handle
                        .update(cx, |_, window, _| window.activate_window())
                        .ok();
                    cx.activate(true);
                });
            }
        })
        .detach();
    });
}
