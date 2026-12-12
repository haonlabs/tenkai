//! About: the version, the release notes, the one-time permission fixes,
//! diagnostics, the LOKA credits line and the licences page (S11).
//!
//! The React sheet fetched GitHub releases and the update feed from the
//! WebView. Here both come from Rust on a background thread; the sheet only
//! reads the result from a small screen-local snapshot and never blocks the
//! main thread on the network.
//!
//! P1 draws the 448-wide sheet frame; this file only draws what goes inside it.

use std::{path::PathBuf, sync::OnceLock};

use gpui::prelude::*;
use gpui::*;
use tenkai_core::platform;

use super::Shell;
use super::devices;
use crate::state::{AppState, Sheet};
use crate::updater;
use tenkai_app::fonts::DISPLAY;
use tenkai_app::ui::Button;

const RELEASES_PAGE: &str = "https://github.com/haonlabs/tenkai/releases";
const RELEASES_API: &str = "https://api.github.com/repos/haonlabs/tenkai/releases?per_page=10";
const LOKA_URL: &str = "https://github.com/fanrsd/LOKA";
/// Outfit's SIL OFL 1.1 text. It ships in the bundle as `OFL.txt` (Cargo.toml resources) and is
/// shown here so the bundled display face's licence is reachable from About → Licences.
const OUTFIT_LICENCE: &str = include_str!("../../assets/fonts/OFL.txt");
/// A file shipped with the app: the repository copy in development, otherwise
/// the bundle. cargo-packager puts resources in `Contents/Resources` on macOS
/// and next to the executable on Windows.
fn bundle_file(name: &str) -> PathBuf {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(name);
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
    else {
        return source;
    };
    #[cfg(target_os = "macos")]
    {
        let resources = dir.join("../Resources").join(name);
        if resources.exists() {
            return resources;
        }
    }
    let beside = dir.join(name);
    if beside.exists() {
        return beside;
    }
    source
}

fn licences_path() -> PathBuf {
    bundle_file("THIRD-PARTY-LICENSES.html")
}

fn notice_path() -> PathBuf {
    bundle_file("NOTICE")
}

/// Open a licence file from the bundle, remembering the error if it is missing.
fn open_licence_file(path: PathBuf, entity: Entity<AppState>, cx: &mut App) {
    let result = std::fs::read(&path)
        .map(|_| ())
        .map_err(|e| format!("Couldn't read {}: {e}", path.display()));
    let opened = result.is_ok();
    UI.with(|ui| ui.borrow_mut().licence_error = result.err());
    if opened {
        cx.open_with_system(&path);
    }
    entity.update(cx, |_, cx| cx.notify());
}

#[derive(Clone, Debug)]
pub struct Release {
    tag: String,
    name: String,
    url: String,
    date: String,
    notes: String,
}

#[derive(Clone, Debug)]
struct Upd {
    version: String,
}

#[derive(Clone, Debug, Default)]
enum Fix {
    #[default]
    Idle,
    Busy,
    Message(String),
}

#[derive(Clone, Debug, Default)]
enum Diag {
    #[default]
    Idle,
    Busy,
    Copied,
}

#[derive(Clone, Debug, Default)]
struct Ui {
    started: bool,
    checking: bool,
    releases: Option<Vec<Release>>,
    releases_error: Option<String>,
    update: Option<Upd>,
    update_error: Option<String>,
    fix: Fix,
    diagnostics: Diag,
    /// Windows Firewall state from the system, not from this window's last click.
    firewall: Option<String>,
    /// Windows: `Some(on)` once the lock-screen service answered.
    lock_screen: Option<Result<bool, String>>,
    /// The licences sub-page, and why the full texts could not be opened.
    licences: bool,
    licence_error: Option<String>,
}

thread_local! {
    static UI: std::cell::RefCell<Ui> = std::cell::RefCell::new(Ui::default());
}

pub fn render(
    state: &Entity<AppState>,
    theme: &tenkai_app::theme::Theme,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let current = env!("CARGO_PKG_VERSION").to_string();

    let started = UI.with(|ui| ui.borrow().started);
    if !started {
        UI.with(|ui| ui.borrow_mut().started = true);
        start(state.clone(), cx);
    }

    let ui = UI.with(|ui| ui.borrow().clone());
    let at_licences = ui.licences;
    let seed = state.read(cx).device.info.fingerprint.clone();
    let controllable = state.read(cx).device.info.controllable;

    let header = header_row(theme, &seed, &current, at_licences, state);
    let body = if at_licences {
        licences(theme, &ui, state, cx)
    } else {
        about_body(theme, &ui, controllable, state)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .w_full()
        .p(px(28.))
        .text_color(theme.fg)
        .child(header)
        .child(body)
        .into_any_element()
}

fn header_row(
    theme: &tenkai_app::theme::Theme,
    seed: &str,
    current: &str,
    at_licences: bool,
    state: &Entity<AppState>,
) -> Div {
    let entity = state.clone();
    let close = text_button(
        "about-close",
        if at_licences { "Back" } else { "Close" },
        theme,
    )
    .on_click(move |_, _, cx| {
        let entity = entity.clone();
        if at_licences {
            UI.with(|ui| ui.borrow_mut().licences = false);
            entity.update(cx, |_, cx| cx.notify());
        } else {
            entity.update(cx, |state, cx| {
                state.close_sheet();
                cx.notify();
            });
        }
    });

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_4()
        .child(devices::self_mark(seed, 44., theme))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .font_family(DISPLAY)
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.fg)
                        .child(if at_licences { "Licences" } else { "Tenkai" }),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme.muted)
                        .child(if at_licences {
                            "Open source, and the projects it stands on.".to_string()
                        } else {
                            format!("Version {current}")
                        }),
                ),
        )
        .child(close)
}

fn about_body(
    theme: &tenkai_app::theme::Theme,
    ui: &Ui,
    controllable: bool,
    state: &Entity<AppState>,
) -> Div {
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .child(update_card(theme, ui, state))
        .when_some(fix_card(theme, ui, controllable, state), |el, card| {
            el.child(card)
        })
        .when_some(lock_screen_card(theme, ui, state), |el, card| {
            el.child(card)
        })
        .child(diagnostics_card(theme, ui, state))
        .when_some(notes_card(theme, ui), |el, card| el.child(card))
        .when_some(ui.releases_error.clone(), |el, error| {
            el.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .text_color(theme.danger)
                    .child(format!("Couldn't load the release notes. {error}")),
            )
        });
    body = body.child(links_card(theme, state));
    body
}

fn update_card(theme: &tenkai_app::theme::Theme, ui: &Ui, state: &Entity<AppState>) -> Div {
    let inner = if ui.checking {
        div()
            .flex_1()
            .text_size(px(14.))
            .text_color(theme.muted)
            .child("Checking for updates…")
    } else if let Some(update) = &ui.update {
        let entity = state.clone();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.))
                    .text_color(theme.fg)
                    .child(format!("Tenkai {} is available.", update.version)),
            )
            .child(
                Button::new("about-update", "Update…")
                    .quiet()
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |state, cx| {
                            state.open(Sheet::Update);
                            cx.notify();
                        });
                    })
                    .render(theme),
            )
    } else if ui.update_error.is_some() {
        let error = ui.update_error.clone().unwrap_or_default();
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.))
                    .text_color(theme.danger)
                    .child(format!("Couldn't check for updates. {error}")),
            )
            .child(
                Button::new("about-releases", "Open releases")
                    .quiet()
                    .on_click(move |_, _, cx| {
                        cx.open_url(RELEASES_PAGE);
                    })
                    .render(theme),
            )
    } else if let Some(latest) = ui.releases.as_ref().and_then(|r| r.first()) {
        if is_newer(&latest.tag, &current_version()) {
            let url = latest.url.clone();
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(14.))
                        .text_color(theme.accent_text)
                        .child(format!("{} is available.", latest.name)),
                )
                .child(
                    Button::new("about-download", "Download")
                        .quiet()
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .render(theme),
                )
        } else {
            up_to_date(theme, state)
        }
    } else {
        up_to_date(theme, state)
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .w_full()
        .p(px(16.))
        .rounded(theme.node_radius())
        .bg(theme.wash(0.04))
        .child(inner)
}

fn up_to_date(theme: &tenkai_app::theme::Theme, state: &Entity<AppState>) -> Div {
    let entity = state.clone();
    let recheck = text_button("about-recheck", "Check again", theme).on_click(move |_, _, cx| {
        let entity = entity.clone();
        cx.spawn(async move |cx| {
            cx.update(|cx| {
                UI.with(|ui| {
                    let mut ui = ui.borrow_mut();
                    ui.checking = true;
                    ui.update_error = None;
                });
                entity.update(cx, |_, cx| cx.notify());
            });
            let result = cx.background_spawn(async { updater::check() }).await;
            cx.update(|cx| {
                UI.with(|ui| {
                    let mut ui = ui.borrow_mut();
                    ui.checking = false;
                    match result {
                        Ok(update) => {
                            ui.update = update.map(|u| Upd { version: u.version });
                            ui.update_error = None;
                        }
                        Err(e) => {
                            ui.update = None;
                            ui.update_error = Some(e);
                        }
                    }
                });
                entity.update(cx, |_, cx| cx.notify());
            });
        })
        .detach();
    });

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .text_size(px(14.))
                .text_color(theme.muted)
                .child("You have the latest version."),
        )
        .child(recheck)
}

fn fix_card(
    theme: &tenkai_app::theme::Theme,
    ui: &Ui,
    controllable: bool,
    state: &Entity<AppState>,
) -> Option<Div> {
    let (title, text, button) = if cfg!(target_os = "windows") {
        (
            "Network",
            "Another computer can't find this one, or can't move over? Windows Firewall may be blocking Tenkai on this network.",
            "Allow through Windows Firewall",
        )
    } else if cfg!(target_os = "macos") {
        (
            "Mouse and keyboard",
            "Another device can only move the cursor and type here when Tenkai is allowed under Accessibility. macOS forgets that after every Tenkai update, so allow it again then.",
            "Allow Accessibility",
        )
    } else {
        return None;
    };

    let done = (cfg!(target_os = "macos") && controllable)
        || (cfg!(target_os = "windows") && ui.firewall.as_deref() == Some("allowed"));
    let busy = matches!(ui.fix, Fix::Busy);
    let allowed = done || matches!(&ui.fix, Fix::Message(text) if text == "Allowed");
    let status = match &ui.fix {
        Fix::Idle if done => "Allowed",
        Fix::Idle if cfg!(target_os = "windows") && ui.firewall.as_deref() == Some("blocked") => {
            "A Windows Firewall rule blocks Tenkai: allowing replaces it"
        }
        Fix::Idle => "",
        Fix::Busy => "",
        Fix::Message(text) => text.as_str(),
    };
    let status_color = if status == "Allowed" {
        theme.fg
    } else {
        theme.danger
    };

    let mut allow = secondary_button("about-fix", button, allowed || busy, theme);
    if !(allowed || busy) {
        let entity = state.clone();
        allow = allow.on_click(move |_, _, cx| {
            tenkai_app::sound::tick();
            UI.with(|ui| ui.borrow_mut().fix = Fix::Busy);
            entity.update(cx, |_, cx| cx.notify());
            let core = entity.read(cx).core.clone();
            let entity2 = entity.clone();
            cx.spawn(async move |cx| {
                let result = cx
                    .background_spawn(async move {
                        #[cfg(target_os = "windows")]
                        {
                            core.allow_firewall()
                                .await
                                .map(|_| Fix::Message("Allowed".into()))
                        }
                        #[cfg(target_os = "macos")]
                        {
                            let _ = core;
                            platform::allow_input().map(|_| {
                                Fix::Message(
                                    "Turn Tenkai on in the list, then come back here".into(),
                                )
                            })
                        }
                        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                        {
                            let _ = core;
                            Err("This system is not supported.".into())
                        }
                    })
                    .await;
                cx.update(|cx| {
                    UI.with(|ui| ui.borrow_mut().fix = result.unwrap_or_else(Fix::Message));
                    entity2.update(cx, |_, cx| cx.notify());
                });
            })
            .detach();
        });
    }

    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_heading(theme, title))
            .child(body_text(theme, text))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(allow)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(status_color)
                            .child(status.to_string()),
                    ),
            ),
    )
}

fn lock_screen_card(
    theme: &tenkai_app::theme::Theme,
    ui: &Ui,
    state: &Entity<AppState>,
) -> Option<Div> {
    let lock = ui.lock_screen.as_ref()?;
    let (on, error) = match lock {
        Ok(on) => (*on, None),
        Err(e) => (false, Some(e.clone())),
    };
    let entity = state.clone();
    let busy = lock.is_err();
    let button = if on { "Turn off" } else { "Turn on" };
    let mut toggle = Button::new("about-lock", button).quiet().disabled(busy);
    toggle = toggle.on_click(move |_, _, cx| {
        let entity = entity.clone();
        let core = entity.read(cx).core.clone();
        UI.with(|ui| ui.borrow_mut().lock_screen = None);
        entity.update(cx, |_, cx| cx.notify());
        cx.spawn(async move |cx| {
            let result = cx
                .background_spawn(async move { core.lock_screen(Some(!on)).await })
                .await;
            cx.update(|cx| {
                UI.with(|ui| ui.borrow_mut().lock_screen = Some(result));
                entity.update(cx, |_, cx| cx.notify());
            });
        })
        .detach();
    });

    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_heading(theme, "Lock screen"))
            .child(body_text(
                theme,
                "Let paired devices use this computer's lock screen too, so you can type its password from the other keyboard. This adds a small Windows service, and Windows asks for an administrator once. Administrator prompts still need this computer's own mouse.",
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(toggle.render(theme))
                    .child(div().text_size(px(12.)).text_color(if on { theme.fg } else { theme.danger }).child(match error {
                        Some(e) => e,
                        None if on => "On".into(),
                        None => "Off".into(),
                    })),
            ),
    )
}

fn diagnostics_card(theme: &tenkai_app::theme::Theme, ui: &Ui, state: &Entity<AppState>) -> Div {
    let busy = matches!(ui.diagnostics, Diag::Busy);
    let (status, color) = match &ui.diagnostics {
        Diag::Idle => (String::new(), theme.muted),
        Diag::Busy => (
            "Collecting from this and paired devices…".into(),
            theme.muted,
        ),
        Diag::Copied => ("Copied".into(), theme.fg),
    };

    let entity = state.clone();
    let mut copy = secondary_button("about-diagnostics", "Copy diagnostics", busy, theme);
    copy = copy.on_click(move |_, _, cx| {
        tenkai_app::sound::tick();
        let entity = entity.clone();
        let core = entity.read(cx).core.clone();
        UI.with(|ui| ui.borrow_mut().diagnostics = Diag::Busy);
        entity.update(cx, |_, cx| cx.notify());
        cx.spawn(async move |cx| {
            let report = cx
                .background_spawn(async move { core.diagnostics().await })
                .await;
            cx.update(|cx| {
                platform::set_clipboard_text(&report);
                UI.with(|ui| ui.borrow_mut().diagnostics = Diag::Copied);
                entity.update(cx, |_, cx| cx.notify());
            });
        })
        .detach();
    });

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(section_heading(theme, "Troubleshooting"))
        .child(body_text(
            theme,
            "Something not working? Copy a report from this device and the paired ones nearby (versions, network, screens, recent events; no keys) and paste it into your problem report.",
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_3()
                .child(copy)
                .child(div().text_size(px(12.)).text_color(color).child(status)),
        )
}

fn notes_card(theme: &tenkai_app::theme::Theme, ui: &Ui) -> Option<Div> {
    let releases = ui.releases.as_ref()?;
    if releases.is_empty() {
        return None;
    }
    let mut list = div().flex().flex_col().gap(px(20.));
    for release in releases {
        let mut note = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(px(14.))
            .line_height(px(22.))
            .text_color(theme.muted);
        for line in notes_lines(&release.notes) {
            note = note.child(if line.bullet {
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(div().flex_none().text_color(theme.faint).child("•"))
                    .child(div().flex_1().min_w_0().child(line.text))
            } else {
                div().child(line.text)
            });
        }
        list = list.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .font_family(DISPLAY)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .text_color(theme.fg)
                                .child(release.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.faint)
                                .child(release_date(&release.date)),
                        ),
                )
                .child(note),
        );
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(section_heading(theme, "What's new"))
            .child(list),
    )
}

fn links_card(theme: &tenkai_app::theme::Theme, state: &Entity<AppState>) -> Div {
    let licences_state = state.clone();
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(
                    text_button("about-github", "GitHub", theme)
                        .on_click(|_, _, cx| cx.open_url("https://github.com/haonlabs/tenkai")),
                )
                .child(
                    text_button("about-release-notes", "Releases", theme).on_click(
                        move |_, _, cx| {
                            cx.open_url(RELEASES_PAGE);
                        },
                    ),
                )
                .child(
                    text_button("about-licences", "Open source licences", theme).on_click(
                        move |_, _, cx| {
                            licences_state.update(cx, |_, cx| cx.notify());
                            UI.with(|ui| ui.borrow_mut().licences = true);
                            licences_state.update(cx, |_, cx| cx.notify());
                        },
                    ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1()
                .text_size(px(12.))
                .text_color(theme.faint)
                .child("Tenkai began as a fork of")
                .child(
                    text_button("about-loka", "LOKA", theme)
                        .on_click(|_, _, cx| cx.open_url(LOKA_URL)),
                )
                .child("by Aufa Nirsad (Apache-2.0), with fixes by albarmuzaqi. See NOTICE."),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.faint)
                .child("Third-party licence texts are generated with cargo-about from about.toml."),
        )
}

fn licences(
    theme: &tenkai_app::theme::Theme,
    ui: &Ui,
    state: &Entity<AppState>,
    cx: &Context<Shell>,
) -> Div {
    let entity = state.clone();
    let cache = state.read(cx).core.host.cache_dir();
    let mut list = div().flex().flex_col().gap_1();
    for (name, count) in third_party_overview() {
        list = list.child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap_3()
                .py(px(2.))
                .text_size(px(14.))
                .text_color(theme.fg)
                .child(name.clone())
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.faint)
                        .child(format!("{count}")),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_heading(theme, "Tenkai"))
                .child(body_text(
                    theme,
                    "Tenkai is Apache-2.0. It contains code from LOKA; the NOTICE file is reproduced here and ships with every build.",
                ))
                .child(
                    div()
                        .p(px(12.))
                        .rounded(theme.node_radius())
                        .bg(theme.wash(0.04))
                        .font_family(tenkai_app::fonts::BODY)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .child(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../NOTICE"))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_heading(theme, "Bundled fonts"))
                .child(body_text(
                    theme,
                    "Tenkai draws its headings in Outfit, bundled with the app under the SIL Open Font License 1.1. The licence text also ships as OFL.txt.",
                ))
                .child(
                    div()
                        .p(px(12.))
                        .rounded(theme.node_radius())
                        .bg(theme.wash(0.04))
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.muted)
                        .child(OUTFIT_LICENCE),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_heading(theme, "Third-party components"))
                .child(list)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            text_button("licences-open", "Open the full licence texts", theme)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        let source = licences_path();
                                        let path = if source.exists() {
                                            source
                                        } else {
                                            cache.join("THIRD-PARTY-LICENSES.html")
                                        };
                                        open_licence_file(path, entity.clone(), cx);
                                    }
                                }),
                        )
                        .child(
                            text_button("licences-notice", "Open the NOTICE file", theme)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        open_licence_file(notice_path(), entity.clone(), cx);
                                    }
                                }),
                        )
                        .when_some(ui.licence_error.clone(), |el, error| {
                            el.child(div().text_size(px(12.)).text_color(theme.danger).child(error))
                        }),
                ),
        )
}

/// A plain text button: no ring, `muted` until hovered. The design's Close, Check again and
/// Later read this way.
pub(super) fn text_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &tenkai_app::theme::Theme,
) -> Stateful<Div> {
    let hover = theme.fg;
    let wash = theme.wash(0.06);
    div()
        .id(id)
        .role(Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .h(px(34.))
        .px(px(12.))
        .rounded_full()
        .text_size(px(14.))
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |s| s.bg(wash).text_color(hover))
        .child(label.into())
}

/// A ringed secondary button: 1 px `line` ring and `fg` text. A disabled one keeps its ring and
/// drops the text to `muted`, as "Allow Accessibility" reads once allowed in the About sheet.
fn secondary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    theme: &tenkai_app::theme::Theme,
) -> Stateful<Div> {
    let wash = theme.wash(0.06);
    let mut button = div()
        .id(id)
        .role(Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .h(px(34.))
        .px(px(16.))
        .rounded_full()
        .border_1()
        .border_color(theme.line)
        .font_family(tenkai_app::fonts::BODY)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(14.))
        .text_color(if disabled { theme.muted } else { theme.fg })
        .child(label.into());
    if !disabled {
        button = button.cursor_pointer().hover(move |s| s.bg(wash));
    }
    button
}

fn section_heading(theme: &tenkai_app::theme::Theme, text: &str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.faint)
        .child(text.to_string())
}

fn body_text(theme: &tenkai_app::theme::Theme, text: &str) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(22.))
        .text_color(theme.muted)
        .child(text.to_string())
}

fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// `v0.10.0` is newer than `0.9.12`; an unreadable tag is not newer.
fn is_newer(tag: &str, current: &str) -> bool {
    let tag = tag.trim().strip_prefix('v').unwrap_or(tag.trim());
    match (semver::Version::parse(tag), semver::Version::parse(current)) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

/// `2026-12-10T09:12:00Z` → `10 Dec 2026`; anything else is shown as-is.
fn release_date(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let day = date.get(..10).unwrap_or(date);
    let parts: Vec<&str> = day.split('-').collect();
    if parts.len() == 3
        && let (Ok(month), Ok(day)) = (parts[1].parse::<usize>(), parts[2].parse::<u32>())
        && let Some(name) = MONTHS.get(month.saturating_sub(1))
    {
        return format!("{day} {name} {}", parts[0]);
    }
    date.to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct NoteLine {
    pub bullet: bool,
    pub text: String,
}

/// The small markdown subset the release notes use: paragraphs, `- ` lists,
/// `**bold**` and `` `code` ``. Install steps for one OS are skipped.
pub(super) fn notes_lines(text: &str) -> Vec<NoteLine> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("**Windows:**")
            || line.starts_with("**macOS:**")
            || line.starts_with("**Linux:**")
            || line == "---"
        {
            continue;
        }
        let line = line.trim_start_matches('#').trim();
        let (bullet, line) = match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let text = line.replace("**", "").replace('`', "");
        if !text.is_empty() {
            out.push(NoteLine { bullet, text });
        }
    }
    out
}

#[derive(serde::Deserialize)]
struct GhRelease {
    tag_name: String,
    name: Option<String>,
    html_url: String,
    published_at: String,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

fn fetch_releases() -> Result<Vec<Release>, String> {
    let response = ureq::get(RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "Tenkai")
        .call();
    let mut response = match response {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(403 | 429)) => {
            return Err(
                "GitHub is limiting checks from this network right now. Try again later.".into(),
            );
        }
        Err(ureq::Error::StatusCode(code)) => return Err(format!("GitHub answered {code}.")),
        Err(e) => return Err(format!("GitHub couldn't be reached: {e}")),
    };
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("Couldn't read the release list: {e}"))?;
    let list: Vec<GhRelease> =
        serde_json::from_str(&body).map_err(|e| format!("Couldn't read the release list: {e}"))?;
    Ok(list
        .into_iter()
        .filter(|release| !release.draft && !release.prerelease)
        .map(|release| Release {
            tag: release.tag_name.clone(),
            name: release.name.unwrap_or(release.tag_name),
            url: release.html_url,
            date: release.published_at,
            notes: release.body.unwrap_or_default(),
        })
        .collect())
}

/// The overview block of `THIRD-PARTY-LICENSES.html`, parsed once: name and
/// the number of crates using it. The full file stays on disk for the browser.
fn third_party_overview() -> &'static [(String, u32)] {
    static OVERVIEW: OnceLock<Vec<(String, u32)>> = OnceLock::new();
    OVERVIEW.get_or_init(|| {
        let Ok(html) = std::fs::read_to_string(licences_path()) else {
            return Vec::new();
        };
        let section = html
            .as_str()
            .split_once("<h2>Overview</h2>")
            .and_then(|(_, rest)| rest.split_once("<h2>Licences</h2>"))
            .map(|(section, _)| section)
            .unwrap_or_default();
        let mut out = Vec::new();
        let mut rest = section;
        while let Some((_, after)) = rest.split_once("<a href=") {
            rest = after;
            let Some((_, after)) = rest.split_once('>') else {
                break;
            };
            let Some((name, after)) = after.split_once("</a>") else {
                break;
            };
            let Some((_, after)) = after.split_once('(') else {
                break;
            };
            let Some((count, after)) = after.split_once(')') else {
                break;
            };
            if let Ok(count) = count.trim().parse::<u32>() {
                out.push((unescape_html(name.trim()), count));
            }
            rest = after;
        }
        out
    })
}

fn unescape_html(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn start(state: Entity<AppState>, cx: &App) {
    UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        ui.checking = true;
    });

    let entity = state.clone();
    cx.spawn(async move |cx| {
        let (releases, update) = cx
            .background_spawn(async { (fetch_releases(), updater::check()) })
            .await;
        cx.update(|cx| {
            UI.with(|ui| {
                let mut ui = ui.borrow_mut();
                ui.checking = false;
                match releases {
                    Ok(list) => {
                        ui.releases = Some(list);
                        ui.releases_error = None;
                    }
                    Err(e) => ui.releases_error = Some(e),
                }
                match update {
                    Ok(update) => {
                        ui.update = update.map(|u| Upd { version: u.version });
                        ui.update_error = None;
                    }
                    Err(e) => {
                        ui.update = None;
                        ui.update_error = Some(e);
                    }
                }
            });
            entity.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();

    #[cfg(target_os = "windows")]
    {
        let core = state.read(cx).core.clone();
        let entity = state.clone();
        cx.spawn(async move |cx| {
            let (firewall, lock) = cx
                .background_spawn(async move {
                    (
                        core.firewall_status().await.ok(),
                        core.lock_screen(None).await,
                    )
                })
                .await;
            cx.update(|cx| {
                UI.with(|ui| {
                    let mut ui = ui.borrow_mut();
                    ui.firewall = firewall;
                    ui.lock_screen = Some(lock);
                });
                entity.update(cx, |_, cx| cx.notify());
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        NoteLine, OUTFIT_LICENCE, is_newer, notes_lines, release_date, third_party_overview,
    };

    #[test]
    fn the_outfit_licence_is_reachable_and_complete() {
        assert!(OUTFIT_LICENCE.contains("SIL OPEN FONT LICENSE Version 1.1"));
        assert!(OUTFIT_LICENCE.contains("Copyright 2021 The Outfit Project Authors"));
    }

    #[test]
    fn a_release_tag_is_compared_as_a_version() {
        assert!(is_newer("v0.10.0", "0.9.12"));
        assert!(is_newer("0.9.13", "0.9.12"));
        assert!(!is_newer("v0.9.12", "0.9.12"));
        assert!(!is_newer("nightly", "0.9.12"));
    }

    #[test]
    fn release_dates_read_like_a_date() {
        assert_eq!(release_date("2026-12-10T09:12:00Z"), "10 Dec 2026");
        assert_eq!(release_date("soon"), "soon");
    }

    #[test]
    fn notes_keep_paragraphs_and_bullets_but_drop_install_steps() {
        let notes = "## What's new\n\n- **Faster** pairing\n- `clip` restore\n\n**Windows:** run the installer\n\nA plain line.";
        assert_eq!(
            notes_lines(notes),
            vec![
                NoteLine {
                    bullet: false,
                    text: "What's new".into()
                },
                NoteLine {
                    bullet: true,
                    text: "Faster pairing".into()
                },
                NoteLine {
                    bullet: true,
                    text: "clip restore".into()
                },
                NoteLine {
                    bullet: false,
                    text: "A plain line.".into()
                },
            ]
        );
    }

    #[test]
    fn the_licence_overview_comes_from_the_cargo_about_page() {
        let overview = third_party_overview();
        assert!(
            !overview.is_empty(),
            "THIRD-PARTY-LICENSES.html must contain an overview"
        );
        assert!(
            overview
                .iter()
                .any(|(name, _)| name.contains("Apache License 2.0"))
        );
        assert!(
            overview
                .iter()
                .all(|(name, count)| !name.is_empty() && *count > 0)
        );
    }
}
