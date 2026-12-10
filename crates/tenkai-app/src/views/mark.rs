//! The two Tenkai marks and the mascot slot (S3).
//!
//! This computer wears the **Lingkar** rings from the app icon: a dot for the
//! computer, a solid ring for its reach, a broken ring for the boundary, and the
//! cursor dot past it. Any other device wears **Cakrawala**: a quiet screen with
//! a warm light rising over one edge, half inside and half past the bezel.
//!
//! `Face` keeps the API the React component had in `src/Face.tsx` (seed, size,
//! mood, look, label, this-computer) but the moods are now one status dot plus
//! one word: ready, waiting, paired, offline, searching. Both marks are drawn
//! with GPUI paths so they take the theme's colours at any size; Bintik is the
//! one bitmap, rasterized from `docs/mascot/<state>.svg` (see
//! `assets/mascot/README.md`) and falls back to the Lingkar mark when the art is
//! missing.

use std::{cell::RefCell, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::*;

use super::Shell;
use crate::state::AppState;
use tenkai_app::theme::Theme;

/// Every coordinate below is in the SVG's 100×100 space, scaled to the box.
const VIEW: f32 = 100.0;

/// The five states a mark can show. The names replace the old mascot moods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    /// Nothing in flight: edge light soft, boundary open, cursor dim.
    Idle,
    /// A pairing request is out: the halo pulses on the dot.
    Waiting,
    /// Linked: the boundary closes and the dot is solid.
    Happy,
    /// Declined or gone: everything fades to the faint colour.
    Sad,
    /// Listening on the network: rings radiate.
    Searching,
}

impl Mood {
    pub const ALL: [Mood; 5] = [
        Mood::Idle,
        Mood::Waiting,
        Mood::Happy,
        Mood::Sad,
        Mood::Searching,
    ];

    /// The one word the mark carries; the old face's expression became this.
    pub fn status(self) -> &'static str {
        match self {
            Mood::Idle => "ready",
            Mood::Waiting => "waiting",
            Mood::Happy => "paired",
            Mood::Sad => "offline",
            Mood::Searching => "searching",
        }
    }

    /// The Bintik state that goes with this mood.
    pub fn mascot(self) -> MascotState {
        match self {
            Mood::Idle => MascotState::Ready,
            Mood::Waiting => MascotState::Waiting,
            Mood::Happy => MascotState::Paired,
            Mood::Sad => MascotState::Offline,
            Mood::Searching => MascotState::Searching,
        }
    }

    /// How strongly this computer's cursor dot burns.
    fn dot(self) -> f32 {
        match self {
            Mood::Idle => 0.55,
            Mood::Waiting => 0.8,
            Mood::Happy => 1.0,
            Mood::Sad => 0.5,
            Mood::Searching => 0.8,
        }
    }

    /// How strongly the other device's edge light burns.
    fn light(self) -> f32 {
        match self {
            Mood::Idle => 0.55,
            Mood::Waiting => 0.6,
            Mood::Happy => 1.0,
            Mood::Sad => 0.14,
            Mood::Searching => 0.8,
        }
    }

    fn offline(self) -> bool {
        self == Mood::Sad
    }

    /// Paired closes the boundary: the complete ring the tray shows while crossing.
    fn closed(self) -> bool {
        self == Mood::Happy
    }

    fn animates(self) -> bool {
        matches!(self, Mood::Waiting | Mood::Searching)
    }
}

/// One Bintik image file. Same order as [`Mood::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MascotState {
    Ready,
    Waiting,
    Paired,
    Offline,
    Searching,
}

impl MascotState {
    pub const ALL: [MascotState; 5] = [
        MascotState::Ready,
        MascotState::Waiting,
        MascotState::Paired,
        MascotState::Offline,
        MascotState::Searching,
    ];

    pub fn status(self) -> &'static str {
        match self {
            MascotState::Ready => "ready",
            MascotState::Waiting => "waiting",
            MascotState::Paired => "paired",
            MascotState::Offline => "offline",
            MascotState::Searching => "searching",
        }
    }

    fn mood(self) -> Mood {
        match self {
            MascotState::Ready => Mood::Idle,
            MascotState::Waiting => Mood::Waiting,
            MascotState::Paired => Mood::Happy,
            MascotState::Offline => Mood::Sad,
            MascotState::Searching => Mood::Searching,
        }
    }

    /// The checked-in raster of `docs/mascot/<state>.svg`.
    fn png(self) -> Option<&'static [u8]> {
        match self {
            MascotState::Ready => Some(include_bytes!("../../assets/mascot/ready.png")),
            MascotState::Waiting => Some(include_bytes!("../../assets/mascot/waiting.png")),
            MascotState::Paired => Some(include_bytes!("../../assets/mascot/paired.png")),
            MascotState::Offline => Some(include_bytes!("../../assets/mascot/offline.png")),
            MascotState::Searching => Some(include_bytes!("../../assets/mascot/searching.png")),
        }
    }
}

/// The Lingkar / Cakrawala mark. Build it small, then [`Face::render`] draws it.
#[derive(Clone, Debug)]
pub struct Face {
    seed: String,
    size: f32,
    mood: Mood,
    look_right: bool,
    label: Option<String>,
    this_computer: bool,
}

impl Face {
    pub fn new(seed: impl Into<String>) -> Self {
        Self {
            seed: seed.into(),
            size: 64.0,
            mood: Mood::Idle,
            look_right: false,
            label: None,
            this_computer: false,
        }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn mood(mut self, mood: Mood) -> Self {
        self.mood = mood;
        self
    }

    /// This computer: the Lingkar rings instead of the Cakrawala screen.
    pub fn this_computer(mut self) -> Self {
        self.this_computer = true;
        self
    }

    /// Mirror the mark so two of them can face each other.
    pub fn look_right(mut self) -> Self {
        self.look_right = true;
        self
    }

    /// Accessible name; omit when a visible name sits next to the mark.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Paint the mark at `size`, in the colours of `theme`.
    pub fn render(&self, theme: &Theme) -> Stateful<Div> {
        let size = self.size.max(8.0);
        let mood = self.mood;
        let this_computer = self.this_computer;
        let look_right = self.look_right;
        let accent = if mood.offline() {
            theme.faint
        } else {
            theme.accent
        };
        let fg = theme.fg;
        let phase = phase_of(&self.seed);
        let label = self
            .label
            .clone()
            .unwrap_or_else(|| mood.status().to_string());

        div()
            .id(ElementId::Name(
                format!("face-{}-{}-{}", self.seed, mood.status(), theme.dark).into(),
            ))
            .role(Role::Image)
            .aria_label(label)
            .size(px(size))
            .flex_none()
            .child(
                canvas(
                    move |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let scale = bounds.size.width.as_f32() / VIEW;
                        let origin = bounds.origin;
                        if this_computer {
                            paint_lingkar(
                                window, origin, scale, accent, fg, mood, look_right, phase,
                            );
                        } else {
                            paint_cakrawala(
                                window, origin, scale, accent, fg, mood, look_right, phase,
                            );
                        }
                        if mood.animates() && !cx.reduce_motion() {
                            window.request_animation_frame();
                        }
                    },
                )
                .size_full(),
            )
    }
}

/// The mascot slot: Bintik from the bundled raster, or the Lingkar mark when no
/// art is present. `without_art` is the fallback the app ships until art is added.
#[derive(Clone, Debug)]
pub struct Mascot {
    state: MascotState,
    size: f32,
    art: bool,
}

impl Mascot {
    pub fn new(state: MascotState) -> Self {
        Self {
            state,
            size: 64.0,
            art: true,
        }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Skip the bitmap, as when the asset is missing or the user wants the mark.
    pub fn without_art(mut self) -> Self {
        self.art = false;
        self
    }

    pub fn render(&self, theme: &Theme) -> Stateful<Div> {
        let image = self.art.then(|| render_image(self.state)).flatten();
        let Some(image) = image else {
            return Face::new(self.state.status())
                .size(self.size)
                .mood(self.state.mood())
                .this_computer()
                .label(format!("Bintik: {}", self.state.status()))
                .render(theme);
        };

        div()
            .id(ElementId::Name(
                format!("mascot-{}-{}", self.state.status(), theme.dark).into(),
            ))
            .role(Role::Image)
            .aria_label(format!("Bintik: {}", self.state.status()))
            .size(px(self.size))
            .flex_none()
            .child(img(ImageSource::Render(image)).size_full())
    }
}

/// The whole screen: every state of all three marks, in the dark and light palettes.
pub fn render(_state: &Entity<AppState>, theme: &Theme, cx: &Context<Shell>) -> AnyElement {
    let accent = tenkai_app::theme::accent(cx);
    let dark = Theme::new(true, accent);
    let light = Theme::new(false, accent);

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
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
                        .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).text_color(theme.fg).child("Marks"))
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(theme.wash(0.08))
                                .text_xs()
                                .text_color(theme.muted)
                                .child("S3"),
                        ),
                )
                .child(div().text_sm().text_color(theme.muted).child(
                    "Lingkar rings for this computer, the Cakrawala screen for every other device, and Bintik one image per state. Every state below is drawn twice: dark palette and light palette.",
                )),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_3()
                .child(panel(&dark, "Dark appearance"))
                .child(panel(&light, "Light appearance")),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    Face::new("this-computer")
                        .size(36.)
                        .mood(Mood::Happy)
                        .this_computer()
                        .render(theme),
                )
                .child(
                    Face::new("the-peer")
                        .size(36.)
                        .mood(Mood::Happy)
                        .this_computer()
                        .look_right()
                        .render(theme),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.faint)
                        .child("look: the two marks can face each other"),
                ),
        )
        .child(
            div().text_xs().text_color(theme.faint).child(format!(
                "Bintik is rasterized from docs/mascot/<state>.svg ({} states); when an image is absent the slot keeps the Lingkar mark (shown under the mascot row). The ring phase comes from each device's seed.",
                MascotState::ALL.len()
            )),
        )
        .into_any_element()
}

fn panel(theme: &Theme, title: &'static str) -> Div {
    let fallback = Mascot::new(MascotState::Searching)
        .without_art()
        .size(28.)
        .render(theme)
        .into_any_element();

    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded_xl()
        .bg(theme.raised)
        .border_1()
        .border_color(theme.line)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.faint)
                        .child(if theme.dark { "dark" } else { "light" }),
                ),
        )
        .child(strip(
            theme,
            "Lingkar · this computer",
            Mood::ALL.iter().map(|mood| {
                face_cell(
                    theme,
                    Face::new("this-computer")
                        .size(42.)
                        .mood(*mood)
                        .this_computer()
                        .label(format!("This computer: {}", mood.status())),
                    mood.status(),
                )
            }),
        ))
        .child(strip(
            theme,
            "Cakrawala · other devices",
            Mood::ALL.iter().map(|mood| {
                face_cell(
                    theme,
                    Face::new(format!("peer-{}", mood.status()))
                        .size(42.)
                        .mood(*mood)
                        .label(format!("Other device: {}", mood.status())),
                    mood.status(),
                )
            }),
        ))
        .child(strip(
            theme,
            "Bintik · mascot slot",
            Mood::ALL.iter().map(|mood| {
                let state = mood.mascot();
                div()
                    .w(px(58.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(Mascot::new(state).size(42.).render(theme))
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(theme.muted)
                            .child(state.status()),
                    )
                    .into_any_element()
            }),
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(theme.faint)
                        .child("no art →"),
                )
                .child(fallback)
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(theme.faint)
                        .child("Lingkar fallback"),
                ),
        )
}

fn strip(theme: &Theme, label: &'static str, cells: impl Iterator<Item = AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .text_size(px(10.))
                .text_color(theme.muted)
                .child(label),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_1p5()
                .children(cells.collect::<Vec<_>>()),
        )
}

fn face_cell(theme: &Theme, face: Face, word: &str) -> AnyElement {
    div()
        .w(px(58.))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(face.render(theme))
        .child(
            div()
                .text_size(px(10.))
                .text_color(theme.muted)
                .child(word.to_string()),
        )
        .into_any_element()
}

/// A stable 0–4.4 s offset from the seed, so two devices never pulse in step.
fn phase_of(seed: &str) -> f32 {
    let mut hash: u32 = 0;
    for byte in seed.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(byte));
    }
    (hash % 4400) as f32 / 1000.0
}

thread_local! {
    static CLOCK: Instant = Instant::now();
    static BITMAPS: RefCell<[Option<Arc<RenderImage>>; 5]> =
        const { RefCell::new([None, None, None, None, None]) };
}

fn seconds() -> f32 {
    CLOCK.with(|clock| clock.elapsed().as_secs_f32())
}

fn render_image(state: MascotState) -> Option<Arc<RenderImage>> {
    BITMAPS.with(|slot| {
        let mut slot = slot.borrow_mut();
        let index = state as usize;
        if slot[index].is_none() {
            slot[index] = state.png().and_then(decode);
        }
        slot[index].clone()
    })
}

fn decode(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let mut rgba = image::load_from_memory(bytes).ok()?.into_rgba8();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // GPUI's RenderImage is BGRA
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

// ---------------------------------------------------------------------------
// Painting. Everything takes the mark's box origin and its scale (pixels per
// SVG unit), so the same drawing works at 26 px in a row or 96 px on a page.

#[allow(clippy::too_many_arguments)]
fn paint_lingkar(
    window: &mut Window,
    origin: Point<Pixels>,
    scale: f32,
    accent: Rgba,
    fg: Rgba,
    mood: Mood,
    look_right: bool,
    phase: f32,
) {
    let at = |x: f32, y: f32| at(origin, scale, x, y, look_right);
    let now = seconds() + phase;

    if mood == Mood::Searching {
        for ring in 0..2 {
            let t = ((now + ring as f32 * 1.4) % 2.8) / 2.8;
            let radius = 29.0 * (1.0 + 1.4 * t);
            let alpha = 0.65 * (1.0 - t);
            ring_path(
                window,
                at(40.0, 60.0),
                px(radius * scale),
                1.8 * scale,
                accent.alpha(alpha),
                None,
            );
        }
    }

    // this computer
    disc(window, at(40.0, 60.0), px(7.2 * scale), accent);
    // its reach
    ring_path(
        window,
        at(40.0, 60.0),
        px(17.0 * scale),
        6.0 * scale,
        accent,
        None,
    );
    // the boundary: broken where the cursor leaves, whole once paired
    let dash = (!mood.closed()).then_some((156.0 * scale, 39.0 * scale));
    ring_path(
        window,
        at(40.0, 60.0),
        px(31.0 * scale),
        4.6 * scale,
        accent.alpha(0.72),
        dash,
    );

    // the cursor, out past the boundary — the old moods live in this dot
    disc(
        window,
        at(70.0, 31.0),
        px(5.6 * scale),
        accent.alpha(mood.dot()),
    );
    if mood == Mood::Waiting {
        let t = (now % 2.8) / 2.8;
        let radius = 5.6 * (1.0 + 1.4 * t);
        let alpha = 0.65 * (1.0 - t);
        ring_path(
            window,
            at(70.0, 31.0),
            px(radius * scale),
            2.0 * scale,
            accent.alpha(alpha),
            None,
        );
    }

    // A hint of the device in the boundary centre, so the mark reads on light too.
    let _ = fg;
}

#[allow(clippy::too_many_arguments)]
fn paint_cakrawala(
    window: &mut Window,
    origin: Point<Pixels>,
    scale: f32,
    accent: Rgba,
    fg: Rgba,
    mood: Mood,
    look_right: bool,
    phase: f32,
) {
    let at = |x: f32, y: f32| at(origin, scale, x, y, look_right);
    let now = seconds() + phase;

    if mood == Mood::Searching {
        for ring in 0..2 {
            let t = ((now + ring as f32 * 1.6) % 3.2) / 3.2;
            let radius = 23.0 * (0.9 + 1.9 * t);
            let alpha = 0.45 * (1.0 - t);
            ring_path(
                window,
                at(70.0, 46.0),
                px(radius * scale),
                1.5 * scale,
                accent.alpha(alpha),
                None,
            );
        }
    }

    // light spilling past the bezel: two soft discs instead of an SVG gradient
    disc(
        window,
        at(70.0, 46.0),
        px(34.0 * scale),
        accent.alpha(0.05 + mood.light() * 0.09),
    );
    disc(
        window,
        at(70.0, 46.0),
        px(22.0 * scale),
        accent.alpha(0.07 + mood.light() * 0.12),
    );

    // the screen itself, and its stand
    screen_quad(
        window,
        at(10.0, 26.0),
        60.0 * scale,
        40.0 * scale,
        9.0 * scale,
        fg.alpha(0.04),
        fg.alpha(0.28),
        2.4 * scale,
    );
    quad_at(
        window,
        at(31.0, 80.0),
        18.0 * scale,
        2.4 * scale,
        fg.alpha(0.28),
    );

    // the light: half in, half out
    let light = if mood.offline() {
        0.45
    } else {
        0.65 + mood.light() * 0.35
    };
    disc(
        window,
        at(70.0, 46.0),
        px(13.0 * scale),
        accent.alpha(light.clamp(0.0, 1.0)),
    );
    quad_at(
        window,
        at(69.0, 34.5),
        2.6 * scale,
        23.0 * scale,
        rgba(0xfff8e8).alpha(if mood.offline() { 0.5 } else { 0.9 }),
    );

    // the old moods, as a dot: pulsing = waiting, solid = paired, grey = offline
    let dot = if mood.offline() {
        0.65
    } else if mood == Mood::Idle {
        0.5
    } else {
        1.0
    };
    disc(window, at(84.0, 19.0), px(6.0 * scale), accent.alpha(dot));
    if mood == Mood::Waiting {
        let t = (now % 2.8) / 2.8;
        let radius = 6.0 * (1.0 + 1.4 * t);
        let alpha = 0.65 * (1.0 - t);
        ring_path(
            window,
            at(84.0, 19.0),
            px(radius * scale),
            2.0 * scale,
            accent.alpha(alpha),
            None,
        );
    }
}

fn at(origin: Point<Pixels>, scale: f32, x: f32, y: f32, mirror: bool) -> Point<Pixels> {
    let x = if mirror { VIEW - x } else { x };
    point(origin.x + px(x * scale), origin.y + px(y * scale))
}

/// A filled circle.
fn disc(window: &mut Window, centre: Point<Pixels>, radius: Pixels, color: Rgba) {
    let mut builder = PathBuilder::fill();
    circle(&mut builder, centre, radius);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// A stroked circle, optionally dashed.
fn ring_path(
    window: &mut Window,
    centre: Point<Pixels>,
    radius: Pixels,
    width: f32,
    color: Rgba,
    dash: Option<(f32, f32)>,
) {
    let mut builder = PathBuilder::stroke(px(width));
    if let Some((on, off)) = dash {
        builder = builder.dash_array(&[px(on), px(off)]);
    }
    circle(&mut builder, centre, radius);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn circle(builder: &mut PathBuilder, centre: Point<Pixels>, radius: Pixels) {
    let left = point(centre.x - radius, centre.y);
    let right = point(centre.x + radius, centre.y);
    builder.move_to(left);
    builder.arc_to(point(radius, radius), px(0.), false, true, right);
    builder.arc_to(point(radius, radius), px(0.), false, true, left);
}

/// A plain rectangle; `origin` is its top-left corner.
fn quad_at(window: &mut Window, origin: Point<Pixels>, width: f32, height: f32, color: Rgba) {
    window.paint_quad(quad(
        Bounds::new(origin, size(px(width), px(height))),
        px(0.),
        color,
        px(0.),
        transparent_black(),
        BorderStyle::default(),
    ));
}

/// A rounded rectangle with a border, drawn as a quad.
#[allow(clippy::too_many_arguments)]
fn screen_quad(
    window: &mut Window,
    origin: Point<Pixels>,
    width: f32,
    height: f32,
    radius: f32,
    fill: Rgba,
    border: Rgba,
    border_width: f32,
) {
    window.paint_quad(quad(
        Bounds::new(origin, size(px(width), px(height))),
        px(radius),
        fill,
        px(border_width),
        border,
        BorderStyle::default(),
    ));
}

#[cfg(test)]
mod tests {
    use super::{MascotState, Mood, phase_of};

    #[test]
    fn every_mood_has_one_word_and_one_mascot() {
        for mood in Mood::ALL {
            assert!(!mood.status().is_empty());
            assert!(mood.mascot().mood() == mood);
            assert!(mood.mascot().status() == mood.status());
        }
    }

    #[test]
    fn every_mascot_state_ships_art() {
        for state in MascotState::ALL {
            let bytes = state.png().expect("each state has a raster");
            assert!(bytes.starts_with(b"\x89PNG"), "{} is a PNG", state.status());
        }
        assert_eq!(MascotState::ALL.len(), 5);
    }

    #[test]
    fn seed_phase_stays_inside_the_ripple_window() {
        for seed in [
            "",
            "this-computer",
            "peer-ready",
            "a much longer device fingerprint",
        ] {
            let phase = phase_of(seed);
            assert!((0.0..4.4).contains(&phase), "{phase} for {seed}");
        }
        assert_eq!(phase_of("this-computer"), phase_of("this-computer"));
    }
}
