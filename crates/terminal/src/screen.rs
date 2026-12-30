//! The emulated screen: `alacritty_terminal`'s grid behind our own types, and the frame the view paints.

use std::sync::{Arc, OnceLock};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::event_loop::{EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll as GridScroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape as GridShape, Rgb as GridRgb};

use crate::event::SessionEvent;
use crate::file_link::{self, FileName};
use crate::input::{MouseEncoding, MouseTracking};

/// How far a file name is followed over the edge of the screen, each way.
const MOST_LINES: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// The colours a program's colour codes resolve to.
#[derive(Clone, Debug)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
}

impl Rgb {
    /// `0xRRGGBB`.
    pub const fn hex(value: u32) -> Rgb {
        Rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    /// Two thirds of the brightness (the SGR "dim" look).
    fn dimmed(self) -> Rgb {
        Rgb((self.0 as u16 * 2 / 3) as u8, (self.1 as u16 * 2 / 3) as u8, (self.2 as u16 * 2 / 3) as u8)
    }
}

impl Palette {
    /// `bold` draws the eight base colours in their bright form (VS Code's default).
    fn resolve(&self, color: Color, bold: bool) -> Rgb {
        match color {
            Color::Spec(c) => Rgb(c.r, c.g, c.b),
            Color::Indexed(i) if bold && i < 8 => self.indexed(i + 8),
            Color::Indexed(i) => self.indexed(i),
            Color::Named(name) => match name as usize {
                i @ 0..=7 => self.ansi[if bold { i + 8 } else { i }],
                i @ 8..=15 => self.ansi[i],
                257 => self.background,
                i @ 259..=266 => self.ansi[i - 259].dimmed(),
                268 => self.foreground.dimmed(),
                _ => self.foreground, // foreground, cursor, bright foreground
            },
        }
    }

    fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi[usize::from(i)],
            16..=231 => {
                let i = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
                Rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            _ => {
                let v = 8 + 10 * (i - 232);
                Rgb(v, v, v)
            }
        }
    }

    /// The colour a program asks for by its xterm index: 0..=255, 256 foreground, 257 background.
    fn by_index(&self, index: usize) -> Rgb {
        match index {
            0..=255 => self.indexed(index as u8),
            257 => self.background,
            _ => self.foreground,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub foreground: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// Cells `col..col + cells` of `row` with one background colour (the default background is not listed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundRun {
    pub row: usize,
    pub col: usize,
    pub cells: usize,
    pub color: Rgb,
}

/// Text in one style, laid on the cell grid from `col`; `cells` counts wide characters twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRun {
    pub row: usize,
    pub col: usize,
    pub cells: usize,
    pub text: String,
    pub style: Style,
}

/// Cells `col..col + cells` of `row` (a selected stretch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub row: usize,
    pub col: usize,
    pub cells: usize,
}

/// How the program asked the cursor to look (a hollow block is a block).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
    /// 2 on a wide character.
    pub cells: usize,
    pub shape: CursorShape,
    /// The colour the character under a block has without the block: an outline cursor leaves it as it is.
    pub text: Rgb,
}

/// What is on the visible screen, copied out of the grid so painting needs no lock.
#[derive(Clone, Debug)]
pub struct Frame {
    pub cols: usize,
    pub lines: usize,
    pub background: Vec<BackgroundRun>,
    /// The cell under the cursor is its own run, in the background colour (readable on the block).
    pub text: Vec<TextRun>,
    pub selection: Vec<Span>,
    /// `None` when the program hid the cursor or the view is scrolled back.
    pub cursor: Option<Cursor>,
    /// Row and column where the next text goes, the cursor hidden or not; none while the view is scrolled back.
    pub caret: Option<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    /// Positive = towards older output.
    Lines(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// The lines above the screen, and where the view stands in them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scrollback {
    pub lines: usize,
    /// How many of them the view is scrolled back.
    pub back: usize,
    /// The lines of one screen.
    pub page: usize,
    /// No more lines are taken: the oldest one goes with each new one.
    pub full: bool,
}

/// Receives the grid's events: wake-ups and exit become `SessionEvent`s, queries of the program are answered.
#[derive(Clone)]
pub(crate) struct Listener {
    pub on_event: Arc<dyn Fn(SessionEvent) + Send + Sync>,
    pub pty: Arc<OnceLock<EventLoopSender>>,
    pub palette: Palette,
}

impl Listener {
    fn write(&self, bytes: Vec<u8>) {
        if let Some(pty) = self.pty.get() {
            // An error means the PTY thread has ended; there is nobody to answer.
            let _ = pty.send(Msg::Input(bytes.into()));
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => (self.on_event)(SessionEvent::Output),
            Event::Exit => (self.on_event)(SessionEvent::Exited),
            Event::Title(title) => (self.on_event)(SessionEvent::Title(title)),
            Event::ResetTitle => (self.on_event)(SessionEvent::Title(String::new())),
            // Answers to the program's queries (cursor position, device attributes, colours): Claude Code asks.
            Event::PtyWrite(text) => self.write(text.into_bytes()),
            Event::ColorRequest(index, format) => {
                let Rgb(r, g, b) = self.palette.by_index(index);
                self.write(format(GridRgb { r, g, b }).into_bytes());
            }
            _ => {}
        }
    }
}

struct Dims {
    cols: usize,
    lines: usize,
}

impl Dimensions for Dims {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone)]
pub(crate) struct Screen {
    pub term: Arc<FairMutex<Term<Listener>>>,
    palette: Palette,
}

impl Screen {
    pub fn new(cols: usize, lines: usize, listener: Listener) -> Screen {
        let palette = listener.palette.clone();
        let term = Term::new(Config::default(), &Dims { cols, lines }, listener);
        Screen { term: Arc::new(FairMutex::new(term)), palette }
    }

    pub fn resize(&self, cols: usize, lines: usize) {
        self.term.lock().resize(Dims { cols, lines });
    }

    pub fn scroll(&self, scroll: Scroll) {
        let scroll = match scroll {
            Scroll::Lines(n) => GridScroll::Delta(n),
            Scroll::PageUp => GridScroll::PageUp,
            Scroll::PageDown => GridScroll::PageDown,
            Scroll::Top => GridScroll::Top,
            Scroll::Bottom => GridScroll::Bottom,
        };
        self.term.lock().scroll_display(scroll);
    }

    /// None on the alternate screen.
    pub fn scrollback(&self) -> Option<Scrollback> {
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let (grid, lines) = (term.grid(), term.history_size());
        let full = lines >= Config::default().scrolling_history;
        Some(Scrollback { lines, back: grid.display_offset(), page: term.screen_lines(), full })
    }

    /// A full-screen program is on the alternate screen, which has no scrollback.
    pub fn alt_screen(&self) -> bool {
        self.term.lock().mode().contains(TermMode::ALT_SCREEN)
    }

    /// The mouse tracking the program turned on; `None` while it did not.
    pub fn mouse_tracking(&self) -> Option<MouseTracking> {
        let mode = *self.term.lock().mode();
        if mode.contains(TermMode::MOUSE_MOTION) {
            Some(MouseTracking::Motion)
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            Some(MouseTracking::Drag)
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            Some(MouseTracking::Click)
        } else {
            None
        }
    }

    pub fn mouse_encoding(&self) -> MouseEncoding {
        let mode = *self.term.lock().mode();
        if mode.contains(TermMode::SGR_MOUSE) {
            MouseEncoding::Sgr
        } else if mode.contains(TermMode::UTF8_MOUSE) {
            MouseEncoding::Utf8
        } else {
            MouseEncoding::Default
        }
    }

    /// On the alternate screen with alternate scroll (DECSET 1007, on by default): the wheel is the arrow keys.
    pub fn alternate_scroll(&self) -> bool {
        self.term.lock().mode().contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
    }

    pub fn app_cursor(&self) -> bool {
        self.term.lock().mode().contains(TermMode::APP_CURSOR)
    }

    pub fn bracketed_paste(&self) -> bool {
        self.term.lock().mode().contains(TermMode::BRACKETED_PASTE)
    }

    /// The grid point of a cell of the visible screen.
    fn point(term: &Term<Listener>, row: usize, col: usize) -> Point {
        let offset = term.grid().display_offset() as i32;
        Point::new(Line(row as i32 - offset), Column(col))
    }

    /// Starts a selection at a cell of the visible screen.
    pub fn select_start(&self, row: usize, col: usize) {
        let mut term = self.term.lock();
        let point = Self::point(&term, row, col);
        term.selection = Some(Selection::new(SelectionType::Simple, point, Side::Left));
    }

    /// Extends the selection to a cell of the visible screen.
    pub fn select_to(&self, row: usize, col: usize) {
        let mut term = self.term.lock();
        let point = Self::point(&term, row, col);
        if let Some(selection) = term.selection.as_mut() {
            selection.update(point, Side::Right);
        }
    }

    /// Whether there was a selection to clear.
    pub fn select_clear(&self) -> bool {
        self.term.lock().selection.take().is_some()
    }

    /// The file name written at a cell of the visible screen, or behind it as a link of the program (OSC 8).
    pub fn file_name_at(&self, row: usize, col: usize) -> Option<FileName> {
        let term = self.term.lock();
        let at = Self::point(&term, row, col);
        if row >= term.screen_lines() || col >= term.columns() {
            return None;
        }
        let grid = term.grid();
        // A name that reaches the edge goes on in the next line.
        let last = Column(term.columns() - 1);
        let goes_on = |line: Line| grid[line][last].flags.contains(Flags::WRAPLINE);
        let (mut first, mut end) = (at.line, at.line);
        while first > term.topmost_line() && at.line - first < MOST_LINES && goes_on(first - 1) {
            first -= 1;
        }
        while end < term.bottommost_line() && end - at.line < MOST_LINES && goes_on(end) {
            end += 1;
        }
        let text: Vec<char> =
            (first.0..=end.0).flat_map(|line| grid[Line(line)][..].iter().map(|cell| cell.c)).collect();
        let index = (at.line.0 - first.0) as usize * term.columns() + at.column.0;
        let word = file_link::word_at(&text, index).map(|word| String::from_iter(&text[word]));
        let Some(link) = grid[at].hyperlink() else { return file_link::parse(&word?) };
        // Only a link to a file: a web address is the program's.
        let mut linked = file_link::parse(link.uri()).filter(|_| link.uri().starts_with("file://"))?;
        // The line often stands only in the text.
        if let Some(word) = word.filter(|_| linked.line.is_none()) {
            (_, linked.line, linked.column) = file_link::place_of(&word);
        }
        Some(linked)
    }

    /// The view shows older output than the bottom of the screen.
    pub fn scrolled_back(&self) -> bool {
        self.term.lock().grid().display_offset() > 0
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    pub fn last_lines(&self, most: usize) -> String {
        let term = self.term.lock();
        let (top, mut end) = (term.topmost_line(), term.bottommost_line());
        while end > top && term.grid()[end].is_clear() {
            end -= 1;
        }
        let first = top.max(end - most.saturating_sub(1).min(term.total_lines()));
        term.bounds_to_string(Point::new(first, Column(0)), Point::new(end, term.last_column()))
    }

    /// Copies the visible cells out under the lock into runs.
    pub fn frame(&self) -> Frame {
        let term = self.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        let lines = term.screen_lines();
        let mut frame = Frame {
            cols: term.columns(),
            lines,
            background: Vec::new(),
            text: Vec::new(),
            selection: Vec::new(),
            cursor: self.cursor(&term, content.cursor.shape, content.cursor.point, offset),
            caret: (offset == 0).then_some((content.cursor.point.line.0 as usize, content.cursor.point.column.0)),
        };
        // Index of the text run the next narrow cell may extend.
        let mut open_run: Option<usize> = None;
        for cell in content.display_iter {
            let row = cell.point.line.0 + offset;
            if row < 0 || row as usize >= lines {
                continue;
            }
            let (row, col) = (row as usize, cell.point.column.0);
            let flags = cell.flags;
            if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let bold = flags.contains(Flags::BOLD);
            let (mut foreground, mut background) =
                (self.palette.resolve(cell.fg, bold), self.palette.resolve(cell.bg, false));
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut foreground, &mut background);
            } else if flags.contains(Flags::DIM) {
                foreground = foreground.dimmed();
            }
            let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            if background != self.palette.background {
                frame.add_background(row, col, width, background);
            }
            if content.selection.is_some_and(|range| range.contains(cell.point)) {
                frame.add_selection(row, col, width);
            }
            let under_cursor =
                frame.cursor.is_some_and(|c| c.shape == CursorShape::Block && (c.row, c.col) == (row, col));
            if let Some(cursor) = frame.cursor.as_mut().filter(|_| under_cursor) {
                cursor.text = foreground;
                foreground = self.palette.background;
            }
            let style = Style {
                foreground,
                bold,
                italic: flags.contains(Flags::ITALIC),
                underline: flags.intersects(Flags::ALL_UNDERLINES),
            };
            let ch = if flags.contains(Flags::HIDDEN) || cell.c == '\0' { ' ' } else { cell.c };
            let extend = open_run
                .filter(|_| width == 1 && !under_cursor)
                .map(|i| &mut frame.text[i])
                .filter(|run| run.row == row && run.col + run.cells == col && run.style == style);
            match extend {
                Some(run) => {
                    run.text.push(ch);
                    run.cells += 1;
                }
                None => {
                    frame.text.push(TextRun { row, col, cells: width, text: ch.to_string(), style });
                    // A wide character or the cursor cell stands alone: its neighbours do not join it.
                    open_run = (width == 1 && !under_cursor).then(|| frame.text.len() - 1);
                }
            }
        }
        frame.text.retain(|run| run.style.underline || !run.text.trim().is_empty());
        frame
    }

    /// The cursor as the program wants it; none while it is hidden or the view is scrolled back.
    fn cursor(&self, term: &Term<Listener>, shape: GridShape, point: Point, offset: i32) -> Option<Cursor> {
        if shape == GridShape::Hidden || offset != 0 {
            return None;
        }
        let wide = term.grid()[point].flags.contains(Flags::WIDE_CHAR);
        let shape = match shape {
            GridShape::Beam => CursorShape::Beam,
            GridShape::Underline => CursorShape::Underline,
            _ => CursorShape::Block,
        };
        Some(Cursor {
            row: point.line.0 as usize,
            col: point.column.0,
            cells: if wide { 2 } else { 1 },
            shape,
            text: self.palette.foreground,
        })
    }
}

impl Frame {
    /// Adds a cell to the background run it continues, else starts one.
    fn add_background(&mut self, row: usize, col: usize, width: usize, color: Rgb) {
        match self.background.last_mut() {
            Some(run) if run.row == row && run.col + run.cells == col && run.color == color => run.cells += width,
            _ => self.background.push(BackgroundRun { row, col, cells: width, color }),
        }
    }

    /// Adds a cell to the selection span it continues, else starts one.
    fn add_selection(&mut self, row: usize, col: usize, width: usize) {
        match self.selection.last_mut() {
            Some(span) if span.row == row && span.col + span.cells == col => span.cells += width,
            _ => self.selection.push(Span { row, col, cells: width }),
        }
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
