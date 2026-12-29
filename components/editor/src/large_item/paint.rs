//! The rows and the gutter of a large view, with the text tab's metrics and colours.

use std::ops::Range;

use editor::highlight::Span;
use editor::large::{Mark, ROW_CHARS, Row};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use super::{Across, LargeView};
use crate::find_bar::BESIDE;
use crate::text_item::TAB_WIDTH;

/// The kit's gutter at the text tab's size (`surface.rs`): its left padding, then after the digits its gap (6) and
/// fold column (18), so that the numbers and the text stand where a text tab has them.
const GUTTER_PADDING: f32 = 4.;
const GUTTER_GAP: f32 = 24.;
/// Kept right of the widest row when scrolled to its end, clear of the vertical slider.
const RIGHT_MARGIN: f32 = 20.;

/// A row's text as shaped: tabs as spaces, and the class of each run of it.
struct Expanded {
    text: String,
    runs: Vec<(usize, Option<&'static str>)>,
}

/// Appends `piece` with its tabs filled to the next tab stop; `column` counts across pieces.
fn expand_into(out: &mut String, column: &mut usize, piece: &str) {
    for c in piece.chars() {
        if c == '\t' {
            let width = TAB_WIDTH - *column % TAB_WIDTH;
            out.extend(std::iter::repeat_n(' ', width));
            *column += width;
        } else {
            out.push(c);
            *column += 1;
        }
    }
}

/// The parts of `text` with their class, plain ones included.
fn pieces<'a>(text: &'a str, spans: &'a [Span]) -> impl Iterator<Item = (Range<usize>, Option<&'static str>)> + 'a {
    let coloured = spans.iter().map(|span| (span.range.clone(), Some(span.class)));
    let mut at = 0;
    coloured.chain([(text.len()..text.len(), None)]).flat_map(move |(range, class)| {
        let plain = (at..range.start, None);
        at = range.end;
        [plain, (range, class)].into_iter().filter(|(range, _)| !range.is_empty())
    })
}

fn expand(text: &str, spans: &[Span]) -> Expanded {
    let mut expanded = Expanded { text: String::with_capacity(text.len()), runs: Vec::new() };
    let mut column = 0;
    for (range, class) in pieces(text, spans) {
        let before = expanded.text.len();
        expand_into(&mut expanded.text, &mut column, &text[range]);
        expanded.runs.push((expanded.text.len() - before, class));
    }
    expanded
}

/// The bytes of the expanded text before the first `chars` characters of `text`.
fn expanded_len(text: &str, chars: usize) -> usize {
    let mut out = String::new();
    let end = text.char_indices().nth(chars).map_or(text.len(), |(at, _)| at);
    expand_into(&mut out, &mut 0, &text[..end]);
    out.len()
}

/// The characters of `text` before the boundary of it nearest to byte `index` of its expanded form.
pub(super) fn chars_at(text: &str, index: usize) -> usize {
    let (mut out, mut column) = (String::new(), 0);
    for (chars, (at, c)) in text.char_indices().enumerate() {
        let before = out.len();
        expand_into(&mut out, &mut column, &text[at..at + c.len_utf8()]);
        if out.len() > index {
            return if index.saturating_sub(before) <= out.len() - index { chars } else { chars + 1 };
        }
    }
    text.chars().count()
}

/// The marks of a row in the window, the current match told apart. A row can hold thousands, so the text is expanded and
/// the shaped glyphs are walked once for all of them, in the order of the text; `ShapedLine::x_for_index` starts from the
/// row's start each time.
fn mark_quads<'a>(
    row: &'a Row,
    line: &'a ShapedLine,
    marks: &'a [Mark],
    left: Pixels,
    top: Pixels,
) -> impl Iterator<Item = (Bounds<Pixels>, bool)> + 'a {
    let line_height = px(theme::EDITOR_LINE_HEIGHT);
    let (mut out, mut column, mut at) = (String::new(), 0, 0);
    let mut glyphs = line.runs.iter().flat_map(|run| &run.glyphs).peekable();
    let mut x = move |byte: usize| {
        expand_into(&mut out, &mut column, &row.text[at..byte]);
        at = byte;
        while glyphs.next_if(|glyph| glyph.index < out.len()).is_some() {}
        left + glyphs.peek().map_or(line.width, |glyph| glyph.position.x)
    };
    let quads = marks.iter().map(move |mark| {
        let (from, to) = (x(mark.range.start), x(mark.range.end));
        (Bounds::from_corners(point(from, top), point(to, top + line_height)), mark.current)
    });
    quads.filter(|(quad, _)| quad.size.width > px(0.))
}

/// Where the line's character `column` starts in `row`, a row that holds it.
fn column_x(row: &Row, line: &ShapedLine, column: u64) -> Pixels {
    // The column counts from the line's start; a row holds `ROW_CHARS` of it.
    let chars = row.text.chars().count();
    let within = if row.continuation { column % ROW_CHARS as u64 } else { column.min(ROW_CHARS as u64) };
    let within = usize::try_from(within).unwrap_or(chars).min(chars);
    line.x_for_index(expanded_len(&row.text, within))
}

impl LargeView {
    pub(super) fn paint(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let font = font(cx.theme().mono_font_family.clone());
        let size = px(theme::EDITOR_TEXT_SIZE);
        let line_height = px(theme::EDITOR_LINE_HEIGHT);
        let number_color: Hsla = rgb(theme::LINE_NUMBER).into();
        let run = |len: usize, class: Option<&str>, color: Hsla| {
            let style = class.map(theme::syntax_style).unwrap_or_default();
            let mut font = font.clone();
            font.weight = style.font_weight.unwrap_or(font.weight);
            TextRun {
                len,
                font,
                color: style.color.unwrap_or(color),
                background_color: None,
                underline: None,
                strikethrough: None,
            }
        };
        let plain = |window: &Window, line: SharedString, color: Hsla| {
            let runs = [run(line.len(), None, color)];
            window.text_system().shape_line(line, size, &runs, None)
        };
        let digits = plain(window, "+".repeat(self.gutter_digits).into(), number_color).width;
        let gutter_right = area.origin.x + px(GUTTER_PADDING) + digits;
        let text_x = gutter_right + px(GUTTER_GAP);

        let lines: Vec<ShapedLine> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let spans = self.spans.get(index).map_or(&[][..], Vec::as_slice);
                let expanded = expand(&row.text, spans);
                let runs: Vec<TextRun> =
                    expanded.runs.iter().map(|&(len, class)| run(len, class, rgb(theme::EDITOR_FG).into())).collect();
                window.text_system().shape_line(expanded.text.into(), size, &runs, None)
            })
            .collect();
        let view_width = area.right() - text_x;
        let changed = self.place_across(&lines, view_width, text_x - area.left());
        (self.select.area, self.select.text_x, self.select.lines) = (area, text_x, lines);
        self.select.rows = self.rows.clone();
        self.follow_pointer();
        let found = self.found_marks();
        let selection = self.selection_marks(plain(window, "+".into(), number_color).width, &found, window);

        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            for (index, row) in self.rows.iter().enumerate() {
                let Some(line) = row.line else { continue };
                let number = plain(window, (line + 1).to_string().into(), number_color);
                let at = point(gutter_right - number.width, area.origin.y + line_height * index as f32);
                let _ = number.paint(at, line_height, TextAlign::Left, None, window, cx);
            }
        });
        let text_area = Bounds::from_corners(point(text_x, area.top()), area.bottom_right());
        window.with_content_mask(Some(ContentMask { bounds: text_area }), |window| {
            for &(mark, color) in found.iter().flatten().chain(selection.iter().flatten()) {
                window.paint_quad(fill(mark, color));
            }
            for (index, line) in self.select.lines.iter().enumerate() {
                let at = point(text_x - self.scroll_x, area.origin.y + line_height * index as f32);
                let _ = line.paint(at, line_height, TextAlign::Left, None, window, cx);
            }
        });
        // As a text tab stamps its frames; the first one after `large_rows` shows those rows.
        if !self.rows.is_empty() {
            contract::probe::stamp("editor_paint", cx);
        }
        // The sliders were laid out from the place before this frame.
        if changed {
            cx.notify();
        }
        #[cfg(feature = "test-support")]
        {
            let drawn = |(bounds, color)| super::DrawnMark { bounds, color };
            self.select.marks = selection.into_iter().map(|mark| mark.map(drawn)).collect();
            self.record(area, gutter_right, text_x, number_color);
            for (row, marks) in self.drawn.rows.iter_mut().zip(found) {
                row.marks = marks.into_iter().map(drawn).collect();
            }
        }
    }

    /// The find's marks on each row.
    fn found_marks(&self) -> Vec<Vec<(Bounds<Pixels>, Hsla)>> {
        let line_height = px(theme::EDITOR_LINE_HEIGHT);
        let left = self.select.text_x - self.scroll_x;
        let (current, other): (Hsla, Hsla) = (rgb(theme::FIND_MATCH).into(), rgba(theme::FIND_OTHER).into());
        let shaped = self.rows.iter().zip(&self.select.lines).zip(&self.marks).enumerate();
        shaped
            .map(|(index, ((row, line), marks))| {
                let top = self.select.area.top() + line_height * index as f32;
                // A row can hold thousands beside the window: none is kept, and none is placed past its right edge.
                let quads = mark_quads(row, line, marks, left, top)
                    .skip_while(|(quad, _)| quad.right() <= self.select.text_x)
                    .take_while(|(quad, _)| quad.left() < self.select.area.right());
                quads.map(|(quad, is_current)| (quad, if is_current { current } else { other })).collect()
            })
            .collect()
    }

    /// The selection's mark on each row. A selected line end takes a cell of `space` after its text, as in a text tab.
    fn selection_marks(
        &self,
        space: Pixels,
        found: &[Vec<(Bounds<Pixels>, Hsla)>],
        window: &Window,
    ) -> Vec<Option<(Bounds<Pixels>, Hsla)>> {
        let focused = self.focus.is_focused(window);
        let current: Hsla = rgb(theme::FIND_MATCH).into();
        let color: Hsla = rgb(if focused { theme::SELECTION } else { theme::SELECTION_INACTIVE }).into();
        let line_height = px(theme::EDITOR_LINE_HEIGHT);
        let left = self.select.text_x - self.scroll_x;
        let shaped = self.rows.iter().zip(&self.select.lines).enumerate();
        shaped
            .map(|(index, (row, line))| {
                let chars = row.text.chars().count();
                let (from, to, onwards) = self.select.on_row(&row.bytes, chars)?;
                let cut = match self.rows.get(index + 1) {
                    Some(next) => next.continuation,
                    None => chars == ROW_CHARS,
                };
                let line_end = onwards && !cut && row.bytes.end < self.len;
                let x = |chars| line.x_for_index(expanded_len(&row.text, chars));
                let right = if line_end { line.width + space } else { x(to) };
                let top = self.select.area.top() + line_height * index as f32;
                let mark = Bounds::from_corners(point(left + x(from), top), point(left + right, top + line_height));
                // Away from the view, the selection's fill would hide the current match that lies under it.
                let hides = !focused && found.get(index).is_some_and(|marks| marks.contains(&(mark, current)));
                (mark.size.width > px(0.) && !hides).then_some((mark, color))
            })
            .collect()
    }

    /// Takes the widest row seen, brings a revealed column into view and keeps the place within the range, which
    /// never gets narrower, so that the place does not move by itself. True when anything changed.
    fn place_across(&mut self, lines: &[ShapedLine], view_width: Pixels, text_left: Pixels) -> bool {
        let before = (self.scroll_x, self.widest, self.text_left);
        self.widest = lines.iter().map(|line| line.width).fold(self.widest, Pixels::max);
        self.view_width = view_width;
        self.text_left = text_left;
        if let Some((place, across)) = self.across_to
            && let Some(index) = self.rows.iter().position(|row| row.bytes.start == place.byte)
            && let Some((from, to)) = self.span_across(index, &lines[index], across)
        {
            self.across_to = None;
            if from < self.scroll_x || from + px(theme::EDITOR_TEXT_SIZE) > self.scroll_x + view_width {
                self.scroll_x = from - view_width / 2.;
            }
            // A match's end too, but no further than its start at the text's left edge.
            if let Some(to) = to {
                let past = (to + BESIDE - self.scroll_x - view_width).min(from - self.scroll_x);
                self.scroll_x += past.max(px(0.));
            }
        }
        self.scroll_x = self.scroll_x.clamp(px(0.), self.max_scroll_x());
        before != (self.scroll_x, self.widest, self.text_left)
    }

    /// Where `across` starts in the row, and where a match ends; `None` while the row has no mark of it yet.
    fn span_across(&self, index: usize, line: &ShapedLine, across: Across) -> Option<(Pixels, Option<Pixels>)> {
        let row = &self.rows[index];
        match across {
            Across::Column(column) => Some((column_x(row, line, column), None)),
            Across::Match => {
                let mark = self.marks.get(index)?.iter().find(|mark| mark.current)?;
                let quad = mark_quads(row, line, std::slice::from_ref(mark), px(0.), px(0.)).next();
                quad.map(|(quad, _)| (quad.left(), Some(quad.right())))
            }
        }
    }

    pub(super) fn max_scroll_x(&self) -> Pixels {
        (self.widest + px(RIGHT_MARGIN) - self.view_width).max(px(0.))
    }

    #[cfg(feature = "test-support")]
    fn record(&mut self, area: Bounds<Pixels>, gutter_right: Pixels, text_x: Pixels, color: Hsla) {
        let line_height = px(theme::EDITOR_LINE_HEIGHT);
        let rows = self.rows.iter().zip(&self.select.lines).enumerate().map(|(index, (row, line))| {
            let spans = self.spans.get(index).map_or(&[][..], Vec::as_slice);
            let colors = spans.iter().filter_map(|span| {
                let color = theme::syntax_style(span.class).color?;
                Some((row.text[span.range.clone()].to_string(), color))
            });
            super::DrawnRow {
                number: row.line.map(|line| line + 1),
                text: row.text.clone(),
                width: line.width,
                colors: colors.collect(),
                selection: self.drawn_mark(index),
                marks: Vec::new(),
                bounds: Bounds::new(
                    point(area.origin.x, area.origin.y + line_height * index as f32),
                    gpui_kit::size(area.size.width, line_height),
                ),
            }
        });
        self.drawn = super::LargeDrawn {
            rows: rows.collect(),
            gutter_right,
            text_x,
            font_size: px(theme::EDITOR_TEXT_SIZE),
            number_color: color,
            area,
            scroll_x: self.scroll_x,
        };
    }
}
