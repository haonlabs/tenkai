//! One remote shell's emulation state: a `Term` plus the byte parser, and a
//! small owned snapshot the view paints from. Only `alacritty_terminal` is used
//! here (Apache-2.0); the GPUI view is ours.
//!
//! Scrollback is capped at [`SCROLLBACK`] lines so a chatty remote cannot grow
//! the app without bound. The PTY itself lives on the remote device.

use alacritty_terminal::{
    event::VoidListener,
    grid::Dimensions,
    index::{Column, Point, Side},
    selection::{Selection, SelectionRange, SelectionType},
    term::{
        Term, TermMode,
        cell::{Cell, Flags},
        color::Colors,
    },
    vte::ansi::{CursorShape, Processor},
};

/// Lines of history a session keeps. The React terminal used xterm.js's
/// default 1000; a remote build log is more useful with 5000 and still small.
pub const SCROLLBACK: usize = 5_000;

/// The largest grid a window may ask for. Guards arithmetic on odd sizes.
const MAX_COLS: usize = 500;
const MAX_ROWS: usize = 300;

/// `alacritty_terminal::grid::Dimensions` for a screen-only resize request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Screen {
    cols: usize,
    rows: usize,
}

impl Dimensions for Screen {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

fn screen(cols: usize, rows: usize) -> Screen {
    Screen {
        cols: cols.clamp(2, MAX_COLS),
        rows: rows.clamp(1, MAX_ROWS),
    }
}

/// One visible cell plus the grid point it came from (points include the
/// scrollback offset, so the selection range and cursor can use them directly).
#[derive(Clone, Debug)]
pub struct SnapshotCell {
    pub point: Point,
    pub cell: Cell,
}

/// Everything the view needs for one frame, copied out so the term can keep
/// parsing while GPUI paints.
#[derive(Clone)]
pub struct Snapshot {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Vec<SnapshotCell>>,
    /// `(row, column)` in the viewport, and the shape to draw.
    pub cursor: Option<(usize, usize, CursorShape)>,
    pub selection: Option<SelectionRange>,
    pub display_offset: usize,
    pub mode: TermMode,
    pub colors: Colors,
}

/// The emulation for one shell.
pub struct Terminal {
    term: Term<VoidListener>,
    parser: Processor,
    size: Screen,
}

impl Terminal {
    pub fn new(cols: usize, rows: usize) -> Self {
        let size = screen(cols, rows);
        let config = alacritty_terminal::term::Config {
            scrolling_history: SCROLLBACK,
            ..Default::default()
        };
        Self {
            term: Term::new(config, &size, VoidListener),
            parser: Processor::new(),
            size,
        }
    }

    /// Feed remote PTY bytes into the parser and grid.
    pub fn advance(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    /// Resize the screen. Returns whether anything changed.
    pub fn resize(&mut self, cols: usize, rows: usize) -> bool {
        let next = screen(cols, rows);
        if next == self.size {
            return false;
        }
        self.term.resize(next);
        self.size = next;
        true
    }

    pub fn size(&self) -> (usize, usize) {
        (self.size.cols, self.size.rows)
    }

    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    /// Positive `lines` looks further back in the scrollback.
    pub fn scroll(&mut self, lines: i32) {
        if lines != 0 {
            self.term
                .scroll_display(alacritty_terminal::grid::Scroll::Delta(lines));
        }
    }

    pub fn scroll_page(&mut self, up: bool) {
        self.term.scroll_display(if up {
            alacritty_terminal::grid::Scroll::PageUp
        } else {
            alacritty_terminal::grid::Scroll::PageDown
        });
    }

    pub fn scroll_to_bottom(&mut self) {
        self.term
            .scroll_display(alacritty_terminal::grid::Scroll::Bottom);
    }

    /// Start a selection at a viewport cell (row is what the window shows).
    pub fn begin_selection(&mut self, row: usize, col: usize, ty: SelectionType) {
        let point = self.viewport_point(row, col);
        self.term.selection = Some(Selection::new(ty, point, Side::Left));
    }

    pub fn update_selection(&mut self, row: usize, col: usize) {
        let point = self.viewport_point(row, col);
        if let Some(selection) = self.term.selection.as_mut() {
            selection.update(point, Side::Left);
        }
    }

    pub fn clear_selection(&mut self) {
        self.term.selection = None;
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.selection_to_string()
    }

    /// Translate a viewport cell to a grid point, taking scrollback into account.
    pub fn viewport_point(&self, row: usize, col: usize) -> Point {
        let row = row.min(self.size.rows.saturating_sub(1));
        let col = col.min(self.size.cols.saturating_sub(1));
        alacritty_terminal::term::viewport_to_point(
            self.term.grid().display_offset(),
            Point::new(row, Column(col)),
        )
    }

    pub fn snapshot(&self) -> Snapshot {
        let content = self.term.renderable_content();
        let cursor_row = content.cursor.point.line.0 + content.display_offset as i32;
        let cursor_col = content.cursor.point.column.0;

        let mut cells: Vec<Vec<SnapshotCell>> = Vec::with_capacity(self.size.rows);
        let mut row = Vec::with_capacity(self.size.cols);
        for indexed in content.display_iter {
            if indexed.point.column.0 == 0 && !row.is_empty() {
                cells.push(std::mem::take(&mut row));
            }
            row.push(SnapshotCell {
                point: indexed.point,
                cell: indexed.cell.clone(),
            });
        }
        if !row.is_empty() {
            cells.push(row);
        }

        let cursor = (content.cursor.shape != CursorShape::Hidden
            && cursor_row >= 0
            && (cursor_row as usize) < self.size.rows
            && cursor_col < self.size.cols)
            .then_some((cursor_row as usize, cursor_col, content.cursor.shape));

        Snapshot {
            cols: self.size.cols,
            rows: self.size.rows,
            cells,
            cursor,
            selection: content.selection,
            display_offset: content.display_offset,
            mode: content.mode,
            colors: *content.colors,
        }
    }

    #[cfg(test)]
    fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }

    #[cfg(test)]
    fn cell(&self, row: usize, col: usize) -> Cell {
        let snapshot = self.snapshot();
        snapshot.cells[row][col].cell.clone()
    }
}

/// The text of a cell, with the invisible-cell rules every terminal uses.
pub fn cell_text(cell: &Cell) -> String {
    let mut text = String::new();
    if !cell
        .flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
    {
        let mut c = cell.c;
        if c.is_control() {
            c = ' ';
        }
        text.push(c);
        if let Some(extra) = cell.zerowidth() {
            text.extend(extra);
        }
    }
    text
}

/// Cells a glyph occupies in the grid (wide characters take two).
pub fn cell_width(cell: &Cell) -> usize {
    if cell.flags.contains(Flags::WIDE_CHAR) {
        2
    } else {
        1
    }
}

impl Snapshot {
    /// The grid point behind a viewport row/column.
    pub fn point_at(&self, row: usize, col: usize) -> Point {
        alacritty_terminal::term::viewport_to_point(
            self.display_offset,
            Point::new(row, Column(col)),
        )
    }

    pub fn is_selected(&self, point: Point) -> bool {
        self.selection.is_some_and(|range| range.contains(point))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::vte::ansi::Color;

    #[test]
    fn parses_text_colours_and_cursor() {
        let mut term = Terminal::new(20, 4);
        term.advance(b"hello \x1b[31mred\x1b[0m");
        let snap = term.snapshot();
        assert!(snap.cells[0].len() >= 9);
        assert_eq!(snap.cells[0][0].cell.c, 'h');
        let red = term.cell(0, 6);
        assert!(
            matches!(red.fg, Color::Named(_)),
            "ANSI red is a named colour"
        );
        assert_eq!(red.c, 'r');
        assert_eq!(snap.cursor.map(|(r, c, _)| (r, c)), Some((0, 9)));
    }

    #[test]
    fn resize_changes_the_screen_and_keeps_history() {
        let mut term = Terminal::new(10, 3);
        for i in 0..8 {
            term.advance(format!("line {i}\r\n").as_bytes());
        }
        assert_eq!(term.size(), (10, 3));
        assert!(term.resize(20, 5));
        assert_eq!(term.size(), (20, 5));
        assert!(!term.resize(20, 5), "same size is a no-op");
        assert!(term.history_size() > 0);
    }

    #[test]
    fn scrollback_is_capped() {
        let mut term = Terminal::new(20, 4);
        for i in 0..(SCROLLBACK + 50) {
            term.advance(format!("row {i}\r\n").as_bytes());
        }
        assert_eq!(term.history_size(), SCROLLBACK, "history stays at the cap");
        term.scroll(SCROLLBACK as i32);
        assert_eq!(term.snapshot().display_offset, SCROLLBACK);
        term.scroll_to_bottom();
        assert_eq!(term.snapshot().display_offset, 0);
    }

    #[test]
    fn selection_copies_text() {
        let mut term = Terminal::new(20, 3);
        term.advance(b"first line\r\nsecond line");
        term.begin_selection(0, 0, SelectionType::Lines);
        assert_eq!(term.selection_text().as_deref(), Some("first line\n"));
        term.clear_selection();
        assert!(term.selection_text().is_none());
    }

    #[test]
    fn wide_characters_advance_two_cells() {
        let mut term = Terminal::new(10, 2);
        term.advance("日本".as_bytes());
        let snap = term.snapshot();
        assert_eq!(snap.cells[0][0].cell.c, '日');
        assert_eq!(cell_width(&snap.cells[0][0].cell), 2);
        assert!(
            snap.cells[0][1]
                .cell
                .flags
                .contains(Flags::WIDE_CHAR_SPACER)
        );
        assert_eq!(cell_text(&snap.cells[0][1].cell), "");
        assert_eq!(snap.cells[0][2].cell.c, '本');
    }
}
