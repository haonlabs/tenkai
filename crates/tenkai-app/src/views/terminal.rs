//! Terminal: a full screen shell on a paired device (plan §3, T1).
//!
//! The bytes come from `tenkai_core::shell`: the paired device runs the PTY and
//! streams its output over the pinned TLS link. `terminal/model.rs` owns the
//! `alacritty_terminal` grid; this file only draws it, turns keys into xterm
//! sequences, and owns the connection's lifetime.
//!
//! Esc goes to the shell, so only the Close button ends the session. The grid
//! is painted with one shaped line per row plus quads for cell backgrounds,
//! selection and the cursor.

use std::{cell::Cell as StdCell, rc::Rc};

#[cfg(debug_assertions)]
use std::io::{Read, Write};

use alacritty_terminal::{
    selection::SelectionType,
    term::{TermMode, cell::Flags, color::Colors},
    vte::ansi::{Color as TermColor, CursorShape, NamedColor, Rgb},
};
use gpui::prelude::*;
use gpui::*;
use tenkai_app::{
    fonts,
    terminal::model::{SCROLLBACK, Snapshot, Terminal, cell_text, cell_width},
    theme,
    ui::{Button, ButtonVariant},
};
use tenkai_core::{settings::PairedDevice, shell};

use crate::state::{AppState, Tab};

const FONT_SIZE: f32 = 13.0;
const MIN_COLS: usize = 20;
const MIN_ROWS: usize = 4;

fn mono_font(weight: FontWeight, style: FontStyle) -> Font {
    let family = if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "Consolas"
    };
    Font {
        family: family.into(),
        weight,
        style,
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
struct Metrics {
    cell_w: Pixels,
    cell_h: Pixels,
}

impl Metrics {
    fn measure(cx: &WindowTextSystem) -> Self {
        let font = mono_font(FontWeight::NORMAL, FontStyle::Normal);
        let run = TextRun {
            len: 10,
            font,
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = cx.shape_line("MMMMMMMMMM".into(), px(FONT_SIZE), &[run], None);
        let cell_w = px((f32::from(line.width()) / 10.0).max(4.0));
        let cell_h = (line.ascent + line.descent + px(3.0)).max(px(FONT_SIZE + 2.0));
        Self { cell_w, cell_h }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Picker,
    Connecting,
    Open,
    Ended,
    Failed,
}

impl Status {
    fn note(self) -> &'static str {
        match self {
            Status::Picker => "Pick a paired device to open its shell.",
            Status::Connecting => "Connecting…",
            Status::Open => "Terminal",
            Status::Ended => "Session ended",
            Status::Failed => "Could not open the session",
        }
    }
}

/// Where input goes. Remote sessions are addressed by Core's session id; the
/// debug harness writes straight into a local PTY on this Mac.
enum Link {
    Remote(u64),
    #[cfg(debug_assertions)]
    Local {
        writer: Box<dyn Write + Send>,
        master: Box<dyn portable_pty::MasterPty + Send>,
        killer: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    },
}

impl Link {
    fn close(self) {
        match self {
            Link::Remote(id) => shell::close(id),
            #[cfg(debug_assertions)]
            Link::Local { mut killer, .. } => {
                let _ = killer.kill();
            }
        }
    }
}

struct CellBg {
    col: usize,
    len: usize,
    color: Rgba,
}

struct RowPaint {
    text: String,
    runs: Vec<TextRun>,
    backgrounds: Vec<CellBg>,
}

struct TerminalPaint {
    rows: Vec<RowPaint>,
    /// Cursor shapes drawn over the text (block is already a background).
    cursor: Option<(usize, usize, usize, CursorShape)>,
    metrics: Metrics,
    bg: Rgba,
    accent: Rgba,
}

type CanvasBounds = Rc<StdCell<Option<(Point<Pixels>, Size<Pixels>)>>>;

pub struct TerminalView {
    state: Entity<AppState>,
    focus: FocusHandle,
    metrics: Metrics,
    model: Option<Terminal>,
    link: Option<Link>,
    status: Status,
    error: Option<String>,
    target: Option<PairedDevice>,
    /// Last canvas bounds reported by prepaint; the next frame resizes from it.
    bounds: CanvasBounds,
    scroll_accum: f32,
    selecting: bool,
}

impl TerminalView {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let metrics = Metrics {
            cell_w: px(8.),
            cell_h: px(16.),
        };
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut view = Self {
            state,
            focus: cx.focus_handle(),
            metrics,
            model: None,
            link: None,
            status: Status::Picker,
            error: None,
            target: None,
            bounds: Rc::new(StdCell::new(None)),
            scroll_accum: 0.0,
            selecting: false,
        };
        #[cfg(debug_assertions)]
        if std::env::var_os("TENKAI_TERMINAL_DEMO").is_some() {
            view.begin_local(cx);
        }
        view
    }

    fn begin_remote(&mut self, device: PairedDevice, window: &mut Window, cx: &mut Context<Self>) {
        self.close_link();
        let model = Terminal::new(80, 24);
        let (cols, rows) = model.size();
        self.model = Some(model);
        self.status = Status::Connecting;
        self.error = None;
        self.target = Some(device.clone());
        self.focus.focus(window, cx);

        let core = self.state.read(cx).core.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let fingerprint = device.fingerprint.clone();
        core.handle().spawn(async move {
            let result = shell::open(&core, fingerprint, cols as u16, rows as u16).await;
            let _ = tx.send(result);
        });

        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok((id, mut output))) => {
                let _ = this.update(cx, |this, cx| {
                    this.link = Some(Link::Remote(id));
                    this.status = Status::Open;
                    this.target = Some(device);
                    cx.notify();
                });
                while let Some(chunk) = output.recv().await {
                    let ended = chunk.is_empty();
                    let _ = this.update(cx, |this, cx| {
                        if ended {
                            this.link = None;
                            this.status = Status::Ended;
                        } else if let Some(model) = this.model.as_mut() {
                            model.advance(&chunk);
                        }
                        cx.notify();
                    });
                    if ended {
                        break;
                    }
                }
            }
            Ok(Err(error)) => {
                let _ = this.update(cx, |this, cx| {
                    this.link = None;
                    this.status = Status::Failed;
                    this.error = Some(error);
                    cx.notify();
                });
            }
            Err(_) => {
                let _ = this.update(cx, |this, cx| {
                    this.status = Status::Failed;
                    this.error = Some("the connection task was cancelled".into());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    #[cfg(debug_assertions)]
    fn begin_local(&mut self, cx: &mut Context<Self>) {
        use portable_pty::{PtySize, native_pty_system};

        self.close_link();
        let kind = std::env::var("TENKAI_TERMINAL_DEMO").unwrap_or_else(|_| "sh".into());
        let model = Terminal::new(80, 24);
        let (cols, rows) = model.size();
        let size = PtySize {
            rows: rows as u16,
            cols: cols as u16,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = match native_pty_system().openpty(size) {
            Ok(pair) => pair,
            Err(e) => {
                self.model = Some(model);
                self.status = Status::Failed;
                self.error = Some(format!("local PTY: {e}"));
                return;
            }
        };
        let command = demo_command(&kind);
        let mut child = match pair.slave.spawn_command(command) {
            Ok(child) => child,
            Err(e) => {
                self.model = Some(model);
                self.status = Status::Failed;
                self.error = Some(format!("local shell: {e}"));
                return;
            }
        };
        drop(pair.slave);
        let mut reader = match pair.master.try_clone_reader() {
            Ok(reader) => reader,
            Err(e) => {
                self.model = Some(model);
                self.status = Status::Failed;
                self.error = Some(format!("local PTY reader: {e}"));
                return;
            }
        };
        let writer = match pair.master.take_writer() {
            Ok(writer) => writer,
            Err(e) => {
                self.model = Some(model);
                self.status = Status::Failed;
                self.error = Some(format!("local PTY writer: {e}"));
                return;
            }
        };
        let killer = child.clone_killer();
        std::thread::spawn(move || {
            let _ = child.wait();
        });

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 16384];
            loop {
                match reader.read(&mut buf) {
                    Ok(n) if n > 0 => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            let _ = tx.send(Vec::new());
        });

        self.model = Some(model);
        self.link = Some(Link::Local {
            writer,
            master: pair.master,
            killer,
        });
        self.status = Status::Open;
        self.error = None;
        self.target = Some(PairedDevice {
            fingerprint: "local".into(),
            alias: "This Mac (dev harness)".into(),
        });

        cx.spawn(async move |this, cx| {
            let mut output = rx;
            while let Some(chunk) = output.recv().await {
                let ended = chunk.is_empty();
                let _ = this.update(cx, |this, cx| {
                    if ended {
                        this.link = None;
                        this.status = Status::Ended;
                    } else if let Some(model) = this.model.as_mut() {
                        model.advance(&chunk);
                    }
                    cx.notify();
                });
                if ended {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn close_link(&mut self) {
        if let Some(link) = self.link.take() {
            link.close();
        }
    }

    fn send(&mut self, data: &str) {
        if data.is_empty() {
            return;
        }
        match self.link.as_mut() {
            Some(Link::Remote(id)) => shell::write(*id, data.to_string()),
            #[cfg(debug_assertions)]
            Some(Link::Local { writer, .. }) => {
                let _ = writer.write_all(data.as_bytes());
                let _ = writer.flush();
            }
            None => {}
        }
    }

    fn send_resize(&mut self, cols: usize, rows: usize) {
        match self.link.as_mut() {
            Some(Link::Remote(id)) => shell::resize(*id, cols as u16, rows as u16),
            #[cfg(debug_assertions)]
            Some(Link::Local { master, .. }) => {
                let _ = master.resize(portable_pty::PtySize {
                    rows: rows as u16,
                    cols: cols as u16,
                    pixel_width: 0,
                    pixel_height: 0,
                });
            }
            None => {}
        }
    }

    /// Fit the grid to the last painted canvas. Returns whether it changed.
    fn sync_size(&mut self) -> bool {
        let Some((_, size)) = self.bounds.get() else {
            return false;
        };
        let Some(model) = self.model.as_mut() else {
            return false;
        };
        let cols = ((f32::from(size.width) / f32::from(self.metrics.cell_w)).floor() as usize)
            .clamp(MIN_COLS, 500);
        let rows = ((f32::from(size.height) / f32::from(self.metrics.cell_h)).floor() as usize)
            .clamp(MIN_ROWS, 300);
        if model.size() == (cols, rows) {
            return false;
        }
        model.resize(cols, rows);
        self.send_resize(cols, rows);
        true
    }

    fn grid_cell(&self, position: Point<Pixels>) -> Option<(usize, usize)> {
        let (origin, size) = self.bounds.get()?;
        let model = self.model.as_ref()?;
        let (cols, rows) = model.size();
        let x = f32::from(position.x - origin.x);
        let y = f32::from(position.y - origin.y);
        if x < 0.0 || y < 0.0 || x >= f32::from(size.width) || y >= f32::from(size.height) {
            return None;
        }
        let col = ((x / f32::from(self.metrics.cell_w)) as usize).min(cols.saturating_sub(1));
        let row = ((y / f32::from(self.metrics.cell_h)) as usize).min(rows.saturating_sub(1));
        Some((row, col))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let Some((row, col)) = self.grid_cell(event.position) else {
            return;
        };
        let Some(model) = self.model.as_mut() else {
            return;
        };
        let ty = match event.click_count {
            0 | 1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        model.begin_selection(row, col, ty);
        self.selecting = true;
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.selecting || !event.dragging() {
            return;
        }
        let Some((row, col)) = self.grid_cell(event.position) else {
            return;
        };
        if let Some(model) = self.model.as_mut() {
            model.update_selection(row, col);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, _event: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        self.selecting = false;
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_mut() else {
            return;
        };
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / f32::from(self.metrics.cell_h),
        };
        // GPUI reports a downward gesture as positive; a terminal reads that as
        // moving toward newer lines, so negate into `display_offset` space.
        self.scroll_accum -= lines;
        let whole = self.scroll_accum.trunc();
        self.scroll_accum -= whole;
        if whole != 0.0 {
            model.scroll(whole as i32);
            cx.notify();
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.model.as_ref().and_then(|model| model.selection_text()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let bracketed = self
            .model
            .as_ref()
            .is_some_and(|model| model.mode().contains(TermMode::BRACKETED_PASTE));
        self.send(&paste_bytes(&text, bracketed));
    }

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.link.is_none() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;

        #[cfg(target_os = "macos")]
        let (copy, paste) = (
            modifiers.platform && key == "c",
            modifiers.platform && key == "v",
        );
        #[cfg(not(target_os = "macos"))]
        let (copy, paste) = (
            modifiers.control && modifiers.shift && key == "c",
            modifiers.control && modifiers.shift && key == "v",
        );
        if copy {
            self.copy(cx);
            return;
        }
        if paste {
            self.paste(cx);
            return;
        }
        // Leave Cmd/Win shortcuts alone; they are app actions, not shell input.
        if modifiers.platform {
            return;
        }

        if let Some(bytes) = self.key_bytes(event) {
            self.send(&bytes);
        }
    }

    fn key_bytes(&self, event: &KeyDownEvent) -> Option<String> {
        let mode = self
            .model
            .as_ref()
            .map(|model| model.mode())
            .unwrap_or_default();
        encode_key(&event.keystroke, mode)
    }

    fn paint_data(&self, snapshot: &Snapshot, colors: TermColors) -> TerminalPaint {
        let mut rows = Vec::with_capacity(snapshot.cells.len());
        for (row_index, cells) in snapshot.cells.iter().enumerate() {
            let mut text = String::with_capacity(snapshot.cols);
            let mut runs: Vec<TextRun> = Vec::new();
            let mut backgrounds: Vec<CellBg> = Vec::new();

            for (col, item) in cells.iter().enumerate() {
                let cell = &item.cell;
                let width = cell_width(cell).min(snapshot.cols.saturating_sub(col).max(1));
                let mut fg = colors.foreground(cell.fg);
                let mut bg = colors.background(cell.bg);
                let selected = snapshot.is_selected(item.point);

                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags.contains(Flags::HIDDEN) {
                    fg = bg;
                }
                if selected {
                    bg = mix(bg, colors.accent, 0.32);
                }
                if cell.flags.contains(Flags::DIM) {
                    fg = mix(fg, bg, 0.35);
                }
                if let Some((row, cursor_col, CursorShape::Block)) = snapshot.cursor
                    && row == row_index
                    && cursor_col == col
                {
                    bg = colors.accent;
                    fg = colors.default_bg;
                }

                if bg != colors.default_bg {
                    push_bg(&mut backgrounds, col, width, bg);
                }

                let chunk = cell_text(cell);
                if chunk.is_empty() {
                    continue;
                }
                let run = make_run(&chunk, fg, cell.flags);
                match runs.last_mut() {
                    Some(last) if same_run(last, &run) => last.len += run.len,
                    _ => runs.push(run),
                }
                text.push_str(&chunk);
            }

            rows.push(RowPaint {
                text,
                runs,
                backgrounds,
            });
        }

        let cursor = snapshot.cursor.and_then(|(row, col, shape)| {
            let cells = snapshot.cells.get(row)?;
            let cell = cells.get(col)?;
            Some((row, col, cell_width(&cell.cell), shape))
        });

        TerminalPaint {
            rows,
            cursor,
            metrics: self.metrics,
            bg: colors.default_bg,
            accent: colors.accent,
        }
    }

    fn header(&self, theme: &theme::Theme, cx: &mut Context<Self>) -> Div {
        let title = self
            .target
            .as_ref()
            .map(|device| device.alias.clone())
            .unwrap_or_else(|| "Terminal".into());
        let status = match &self.error {
            Some(error) if self.status == Status::Failed => error.clone(),
            _ => self.status.note().to_string(),
        };
        let status_color = if self.status == Status::Failed {
            theme.danger
        } else {
            theme.muted
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_4()
            .px(px(24.))
            .pt(px(16.))
            .pb(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(24.))
                            .font(fonts::display(FontWeight::BOLD))
                            .text_color(theme.fg)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(status_color)
                            .child(status),
                    ),
            )
            .child(
                Button::new("terminal-close", "Close")
                    .variant(ButtonVariant::Quiet)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_link();
                        this.model = None;
                        this.target = None;
                        this.status = Status::Picker;
                        this.error = None;
                        let state = this.state.clone();
                        state.update(cx, |state, cx| {
                            state.close_sheet();
                            cx.notify();
                        });
                    }))
                    .render(theme),
            )
    }

    fn picker(&self, theme: &theme::Theme, cx: &mut Context<Self>) -> AnyElement {
        let paired = self.state.read(cx).device.paired.clone();
        let mut list = div().flex().flex_col().gap_2();
        for (index, device) in paired.iter().enumerate() {
            let fingerprint = device.fingerprint.clone();
            let alias = device.alias.clone();
            list = list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.raised)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.fg)
                                    .child(alias.clone()),
                            )
                            .child(div().text_xs().text_color(theme.muted).child(format!(
                                "{}…",
                                &device.fingerprint[..device.fingerprint.len().min(12)]
                            ))),
                    )
                    .child(
                        Button::new(("terminal-open", index), "Open")
                            .variant(ButtonVariant::Accent)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.begin_remote(
                                    PairedDevice {
                                        fingerprint: fingerprint.clone(),
                                        alias: alias.clone(),
                                    },
                                    window,
                                    cx,
                                );
                            }))
                            .render(theme),
                    ),
            );
        }

        if paired.is_empty() {
            list =
                list.child(div().text_sm().text_color(theme.muted).child(
                    "No paired device yet. Pair one on the Devices tab, then come back here.",
                ));
        }

        #[cfg(debug_assertions)]
        {
            list = list.child(
                Button::new("terminal-local", "This Mac (dev harness)")
                    .variant(ButtonVariant::Quiet)
                    .on_click(cx.listener(|this, _, _window, cx| this.begin_local(cx)))
                    .render(theme),
            );
        }

        let go_pairing = self.state.clone();
        let go_home = self.state.clone();
        div()
            .id("terminal-picker")
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .min_h_0()
            .overflow_y_scroll()
            .rounded_xl()
            .bg(theme.ink)
            .border_1()
            .border_color(theme.line)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font(fonts::display(FontWeight::SEMIBOLD))
                            .text_color(theme.fg)
                            .child("Open a shell"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted)
                            .child(format!(
                                "The shell runs on the paired device and arrives over the pinned link. Scrollback keeps {SCROLLBACK} lines."
                            )),
                    ),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(
                        Button::new("terminal-pair", "Pair a device")
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, cx| {
                                go_pairing.update(cx, |state, cx| {
                                    state.show(Tab::Devices);
                                    cx.notify();
                                });
                            })
                            .render(theme),
                    )
                    .child(
                        Button::new("terminal-home", "Back")
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, cx| {
                                go_home.update(cx, |state, cx| {
                                    state.close_sheet();
                                    cx.notify();
                                });
                            })
                            .render(theme),
                    ),
            )
            .into_any_element()
    }

    fn terminal(&self, theme: &theme::Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(model) = self.model.as_ref() else {
            return div().into_any_element();
        };
        let snapshot = model.snapshot();
        let paint = self.paint_data(&snapshot, TermColors::new(theme, &snapshot.colors));
        let bounds = self.bounds.clone();
        let weak = cx.entity().downgrade();

        let paint_cell = paint;
        let bounds_cell = bounds;
        let prepaint_weak = weak.clone();
        let canvas = canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                let size = (bounds.origin, bounds.size);
                if bounds_cell.get() != Some(size) {
                    bounds_cell.set(Some(size));
                    let weak = prepaint_weak.clone();
                    window.defer(cx, move |_window, cx| {
                        if let Some(entity) = weak.upgrade() {
                            entity.update(cx, |this, cx| {
                                if this.sync_size() {
                                    cx.notify();
                                }
                            });
                        }
                    });
                }
                let font_size = px(FONT_SIZE);
                let lines: Vec<Option<ShapedLine>> = paint_cell
                    .rows
                    .iter()
                    .map(|row| {
                        if row.text.is_empty() {
                            None
                        } else {
                            Some(window.text_system().shape_line(
                                row.text.clone().into(),
                                font_size,
                                &row.runs,
                                None,
                            ))
                        }
                    })
                    .collect();
                (paint_cell, lines)
            },
            move |bounds: Bounds<Pixels>,
                  (paint, lines): (TerminalPaint, Vec<Option<ShapedLine>>),
                  window: &mut Window,
                  cx: &mut App| {
                let metrics = paint.metrics;
                window.paint_quad(fill(Bounds::new(bounds.origin, bounds.size), paint.bg));
                for (row_index, row) in paint.rows.iter().enumerate() {
                    let y = bounds.origin.y + metrics.cell_h * row_index as f32;
                    for background in &row.backgrounds {
                        let x = bounds.origin.x + metrics.cell_w * background.col as f32;
                        let width = metrics.cell_w * background.len as f32;
                        window.paint_quad(fill(
                            Bounds::new(point(x, y), size(width, metrics.cell_h)),
                            background.color,
                        ));
                    }
                    if let Some(Some(line)) = lines.get(row_index) {
                        let _ = line.paint(
                            point(bounds.origin.x, y),
                            metrics.cell_h,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
                if let Some((row, col, width, shape)) = paint.cursor {
                    let x = bounds.origin.x + metrics.cell_w * col as f32;
                    let y = bounds.origin.y + metrics.cell_h * row as f32;
                    let w = metrics.cell_w * width as f32;
                    match shape {
                        CursorShape::Underline => {
                            window.paint_quad(fill(
                                Bounds::new(point(x, y + metrics.cell_h - px(2.)), size(w, px(2.))),
                                paint.accent,
                            ));
                        }
                        CursorShape::Beam => {
                            window.paint_quad(fill(
                                Bounds::new(point(x, y), size(px(2.), metrics.cell_h)),
                                paint.accent,
                            ));
                        }
                        CursorShape::HollowBlock => {
                            window.paint_quad(outline(
                                Bounds::new(point(x, y), size(w, metrics.cell_h)),
                                paint.accent,
                                BorderStyle::Solid,
                            ));
                        }
                        _ => {}
                    }
                }
            },
        );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_3()
            .rounded(theme.node_radius())
            .bg(theme.raised)
            .border_1()
            .border_color(theme.line)
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                this.key_down(event, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.mouse_down(event, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                this.mouse_move(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.mouse_up(event, window, cx);
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _window, cx| {
                this.scroll(event, cx);
            }))
            .child(canvas.size_full())
            .into_any_element()
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        self.close_link();
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.metrics = Metrics::measure(window.text_system());
        let theme = theme::current(window, cx);
        // "Open a terminal" on the Remote panel already picked a device. Start on it
        // instead of asking again; the picker is only for a fresh Terminal visit.
        if self.model.is_none() && self.status == Status::Picker {
            let target = {
                let state = self.state.read(cx);
                state.remote.device.as_deref().and_then(|fp| {
                    state
                        .device
                        .paired
                        .iter()
                        .find(|p| p.fingerprint == fp)
                        .cloned()
                })
            };
            if let Some(device) = target {
                self.begin_remote(device, window, cx);
            }
        }
        if self.model.is_some() {
            self.sync_size();
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.ink)
            .font_family(fonts::BODY)
            .text_color(theme.fg)
            .child(self.header(&theme, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .px(px(16.))
                    .pb(px(16.))
                    .child(if self.model.is_some() {
                        self.terminal(&theme, cx)
                    } else {
                        self.picker(&theme, cx)
                    }),
            )
    }
}

fn encode_key(keystroke: &Keystroke, mode: TermMode) -> Option<String> {
    let key = keystroke.key.as_str();
    let modifiers = keystroke.modifiers;
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let alt = modifiers.alt;
    let ctrl = modifiers.control;
    let shift = modifiers.shift;

    let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let any_modifier = shift || alt || ctrl;

    let special = match key {
        "enter" => Some(if alt { "\x1b\r".into() } else { "\r".into() }),
        "space" if ctrl => Some("\0".into()),
        "tab" if shift => Some("\x1b[Z".into()),
        "tab" => Some(if alt { "\x1b\t".into() } else { "\t".into() }),
        "backspace" => Some(if ctrl {
            "\x08".into()
        } else if alt {
            "\x1b\x7f".into()
        } else {
            "\x7f".into()
        }),
        "escape" => Some(if alt {
            "\x1b\x1b".into()
        } else {
            "\x1b".into()
        }),
        "insert" => Some(csi_tilde(2, modifier, any_modifier)),
        "delete" => Some(csi_tilde(3, modifier, any_modifier)),
        "pageup" => Some(csi_tilde(5, modifier, any_modifier)),
        "pagedown" => Some(csi_tilde(6, modifier, any_modifier)),
        "home" if any_modifier => Some(format!("\x1b[1;{modifier}H")),
        "end" if any_modifier => Some(format!("\x1b[1;{modifier}F")),
        "home" if app_cursor => Some("\x1bOH".into()),
        "home" => Some("\x1b[H".into()),
        "end" if app_cursor => Some("\x1bOF".into()),
        "end" => Some("\x1b[F".into()),
        "up" => Some(cursor_key('A', modifier, any_modifier, app_cursor)),
        "down" => Some(cursor_key('B', modifier, any_modifier, app_cursor)),
        "right" => Some(cursor_key('C', modifier, any_modifier, app_cursor)),
        "left" => Some(cursor_key('D', modifier, any_modifier, app_cursor)),
        "f1" if any_modifier => Some(format!("\x1b[1;{modifier}P")),
        "f2" if any_modifier => Some(format!("\x1b[1;{modifier}Q")),
        "f3" if any_modifier => Some(format!("\x1b[1;{modifier}R")),
        "f4" if any_modifier => Some(format!("\x1b[1;{modifier}S")),
        "f1" => Some("\x1bOP".into()),
        "f2" => Some("\x1bOQ".into()),
        "f3" => Some("\x1bOR".into()),
        "f4" => Some("\x1bOS".into()),
        "f5" => Some(csi_tilde(15, modifier, any_modifier)),
        "f6" => Some(csi_tilde(17, modifier, any_modifier)),
        "f7" => Some(csi_tilde(18, modifier, any_modifier)),
        "f8" => Some(csi_tilde(19, modifier, any_modifier)),
        "f9" => Some(csi_tilde(20, modifier, any_modifier)),
        "f10" => Some(csi_tilde(21, modifier, any_modifier)),
        "f11" => Some(csi_tilde(23, modifier, any_modifier)),
        "f12" => Some(csi_tilde(24, modifier, any_modifier)),
        _ => None,
    };
    if special.is_some() {
        return special;
    }

    // Ctrl+letter, Ctrl+[ \ ] ^ _ @ and Ctrl+Space.
    if ctrl {
        return ctrl_byte(key).map(|byte| {
            if alt {
                format!("\x1b{byte}")
            } else {
                byte.to_string()
            }
        });
    }

    let text = keystroke.key_char.as_deref().unwrap_or(key);
    let mut out = String::new();
    if alt {
        out.push('\x1b');
    }
    out.push_str(text);
    (!out.is_empty()).then_some(out)
}

fn paste_bytes(text: &str, bracketed: bool) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text
    }
}

fn same_run(a: &TextRun, b: &TextRun) -> bool {
    a.font == b.font
        && a.color == b.color
        && a.background_color == b.background_color
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
}

fn make_run(text: &str, fg: Rgba, flags: Flags) -> TextRun {
    let color: Hsla = fg.into();
    let weight = if flags.contains(Flags::BOLD) {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    };
    let style = if flags.intersects(Flags::ITALIC | Flags::BOLD_ITALIC) {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    let underline = flags
        .intersects(Flags::ALL_UNDERLINES)
        .then_some(UnderlineStyle {
            thickness: if flags.contains(Flags::DOUBLE_UNDERLINE) {
                px(2.)
            } else {
                px(1.)
            },
            color: Some(color),
            wavy: flags.contains(Flags::UNDERCURL),
        });
    let strikethrough = flags
        .contains(Flags::STRIKEOUT)
        .then_some(StrikethroughStyle {
            thickness: px(1.),
            color: Some(color),
        });
    TextRun {
        len: text.len(),
        font: mono_font(weight, style),
        color,
        background_color: None,
        underline,
        strikethrough,
    }
}

fn push_bg(backgrounds: &mut Vec<CellBg>, col: usize, len: usize, color: Rgba) {
    if let Some(last) = backgrounds.last_mut()
        && last.color == color
        && last.col + last.len == col
    {
        last.len += len;
        return;
    }
    backgrounds.push(CellBg { col, len, color });
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r * (1.0 - t) + b.r * t,
        g: a.g * (1.0 - t) + b.g * t,
        b: a.b * (1.0 - t) + b.b * t,
        a: 1.0,
    }
}

fn cursor_key(final_byte: char, modifier: u8, any_modifier: bool, app_cursor: bool) -> String {
    if any_modifier {
        format!("\x1b[1;{modifier}{final_byte}")
    } else if app_cursor {
        format!("\x1bO{final_byte}")
    } else {
        format!("\x1b[{final_byte}")
    }
}

fn csi_tilde(n: u8, modifier: u8, any_modifier: bool) -> String {
    if any_modifier {
        format!("\x1b[{n};{modifier}~")
    } else {
        format!("\x1b[{n}~")
    }
}

fn ctrl_byte(key: &str) -> Option<char> {
    let c = key.chars().next()?;
    let byte = match c {
        'a'..='z' => (c as u8) & 0x1f,
        'A'..='Z' => (c as u8) & 0x1f,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 27,
        '\\' | '4' => 28,
        ']' | '5' => 29,
        '^' | '6' => 30,
        '_' | '7' => 31,
        '?' | '8' => 127,
        _ => return None,
    };
    Some(char::from(byte))
}

/// The ANSI palette. The default fg/bg come from the theme; these sixteen plus
/// the cube and greyscale ramps are fixed so screenshots and 256-colour apps
/// look the same on both OSes.
struct Palette {
    ansi: [Rgba; 16],
}

struct TermColors {
    palette: Palette,
    overrides: Colors,
    default_fg: Rgba,
    default_bg: Rgba,
    accent: Rgba,
    muted: Rgba,
}

impl TermColors {
    fn new(theme: &theme::Theme, overrides: &Colors) -> Self {
        Self {
            palette: Palette::new(theme.dark),
            overrides: *overrides,
            default_fg: theme.fg,
            default_bg: theme.raised,
            accent: theme.accent,
            muted: theme.muted,
        }
    }

    fn foreground(&self, color: TermColor) -> Rgba {
        self.resolve(color)
    }

    fn background(&self, color: TermColor) -> Rgba {
        match color {
            // The named background is the pane itself, even when an app sets a
            // different default. Everything else resolves normally.
            TermColor::Named(NamedColor::Background) => self.default_bg,
            other => self.resolve(other),
        }
    }

    fn resolve(&self, color: TermColor) -> Rgba {
        let index = match color {
            TermColor::Named(named) => named as usize,
            TermColor::Spec(rgb) => return rgba_from(rgb),
            TermColor::Indexed(index) => index as usize,
        };
        if let Some(rgb) = self.overrides[index] {
            return rgba_from(rgb);
        }
        if index < 16 {
            return self.palette.ansi[index];
        }
        match index {
            16..=231 => {
                let n = index - 16;
                let levels = [0, 95, 135, 175, 215, 255];
                Rgba {
                    r: levels[n / 36] as f32 / 255.0,
                    g: levels[(n / 6) % 6] as f32 / 255.0,
                    b: levels[n % 6] as f32 / 255.0,
                    a: 1.0,
                }
            }
            232..=255 => {
                let v = (8 + (index - 232) * 10) as f32 / 255.0;
                Rgba {
                    r: v,
                    g: v,
                    b: v,
                    a: 1.0,
                }
            }
            _ => match color {
                TermColor::Named(NamedColor::Foreground)
                | TermColor::Named(NamedColor::BrightForeground) => self.default_fg,
                TermColor::Named(NamedColor::Cursor) => self.accent,
                TermColor::Named(NamedColor::DimForeground) => self.muted,
                TermColor::Named(named)
                    if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize)
                        .contains(&(named as usize)) =>
                {
                    // Dim colours are the matching ANSI colour pulled toward the
                    // background, not the bright variant.
                    let base = named as usize - NamedColor::DimBlack as usize;
                    mix(self.palette.ansi[base.min(15)], self.default_bg, 0.55)
                }
                _ => self.default_fg,
            },
        }
    }
}

impl Palette {
    fn new(dark: bool) -> Self {
        // One Dark-ish for the dark UI, a readable light ramp for the light one.
        let ansi = if dark {
            [
                0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
                0x5c6370, 0xff7b86, 0xb5e68a, 0xf5d19b, 0x82c4ff, 0xdba0f0, 0x70d5df, 0xffffff,
            ]
        } else {
            [
                0x24292f, 0xcf222e, 0x116329, 0x9a6700, 0x0969da, 0x8250df, 0x1b7c83, 0x6e7781,
                0x57606a, 0xa40e26, 0x1a7f37, 0x7d4e00, 0x0550ae, 0x6639ba, 0x0f6f77, 0xffffff,
            ]
        };
        Self {
            ansi: ansi.map(rgb),
        }
    }
}

fn rgba_from(rgb: Rgb) -> Rgba {
    Rgba {
        r: rgb.r as f32 / 255.0,
        g: rgb.g as f32 / 255.0,
        b: rgb.b as f32 / 255.0,
        a: 1.0,
    }
}

#[cfg(debug_assertions)]
fn demo_command(kind: &str) -> portable_pty::CommandBuilder {
    use portable_pty::CommandBuilder;

    let mut command = match kind {
        "vim" => {
            let file = demo_file(
                "tenkai-demo.rs",
                "// Tenkai terminal demo\nuse std::collections::HashMap;\n\nfn main() {\n    let mut counts: HashMap<&str, u32> = HashMap::new();\n    for word in \"the quick brown fox jumps over the lazy dog\".split_whitespace() {\n        *counts.entry(word).or_default() += 1;\n    }\n    println!(\"{counts:?}\");\n}\n",
            );
            let mut command = CommandBuilder::new("vim");
            command.args(["-u", "NONE", "-N", "-c", "syntax on", "-c", "set number"]);
            command.arg(file);
            command
        }
        "less" => {
            let file = demo_file(
                "tenkai-demo.txt",
                &(0..240)
                    .map(|i| format!("{i:03}  Tenkai keeps the shell on the remote device; this pane only draws its bytes.\n"))
                    .collect::<String>(),
            );
            let mut command = CommandBuilder::new("less");
            command.arg(file);
            command
        }
        "htop" => CommandBuilder::new("htop"),
        _ => CommandBuilder::new_default_prog(),
    };
    command.env("TERM", "xterm-256color");
    command
}

#[cfg(debug_assertions)]
fn demo_file(name: &str, body: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::write(&path, body);
    path
}

#[cfg(test)]
mod tests {
    use super::{encode_key, paste_bytes};
    use alacritty_terminal::term::TermMode;
    use gpui::{Keystroke, Modifiers};

    fn key(name: &str) -> Keystroke {
        Keystroke {
            modifiers: Modifiers::none(),
            key: name.into(),
            key_char: None,
        }
    }

    fn with(modifiers: Modifiers, name: &str, char: Option<&str>) -> Keystroke {
        Keystroke {
            modifiers,
            key: name.into(),
            key_char: char.map(str::to_string),
        }
    }

    #[test]
    fn modifiers_become_xterm_sequences() {
        let ctrl_c = Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(
            encode_key(&with(ctrl_c, "c", Some("c")), TermMode::default()).as_deref(),
            Some("\x03")
        );

        let shift_up = Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            encode_key(&with(shift_up, "up", None), TermMode::default()).as_deref(),
            Some("\x1b[1;2A")
        );
        assert_eq!(
            encode_key(&with(shift_up, "up", None), TermMode::APP_CURSOR).as_deref(),
            Some("\x1b[1;2A")
        );

        let alt_s = Modifiers {
            alt: true,
            ..Default::default()
        };
        assert_eq!(
            encode_key(&with(alt_s, "s", Some("ß")), TermMode::default()).as_deref(),
            Some("\x1bß")
        );

        let ctrl_space = Modifiers {
            control: true,
            ..Default::default()
        };
        assert_eq!(
            encode_key(&with(ctrl_space, "space", Some(" ")), TermMode::default()).as_deref(),
            Some("\0")
        );
    }

    #[test]
    fn cursor_keys_follow_app_cursor_mode() {
        assert_eq!(
            encode_key(&key("up"), TermMode::default()).as_deref(),
            Some("\x1b[A")
        );
        assert_eq!(
            encode_key(&key("up"), TermMode::APP_CURSOR).as_deref(),
            Some("\x1bOA")
        );
        assert_eq!(
            encode_key(&key("f5"), TermMode::default()).as_deref(),
            Some("\x1b[15~")
        );
        assert_eq!(
            encode_key(&key("delete"), TermMode::default()).as_deref(),
            Some("\x1b[3~")
        );
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            encode_key(&with(shift, "tab", None), TermMode::default()).as_deref(),
            Some("\x1b[Z")
        );
    }

    #[test]
    fn paste_normalises_newlines_and_honours_bracketed_paste() {
        assert_eq!(paste_bytes("a\r\nb\nc", false), "a\rb\rc");
        assert_eq!(paste_bytes("a", true), "\x1b[200~a\x1b[201~");
    }
}
