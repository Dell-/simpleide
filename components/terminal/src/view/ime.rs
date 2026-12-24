//! The terminal as a text field of the system. Without it macOS shows no mark of the keyboard language at the cursor when the
//! language changes, and text that takes several keys (an accent, Japanese) cannot be composed.
//! Plain keys do not come this way: `on_key` sends them.

use std::ops::Range;

use gpui_kit::*;
use terminal::{Key, Modifiers};

use super::{FONT_SIZE, Grid, LINE_HEIGHT, TerminalView};

impl Grid {
    fn caret_bounds(&self) -> Option<Bounds<Pixels>> {
        let (row, col) = self.caret?;
        let cell = point(self.cell_width * col as f32, px(LINE_HEIGHT * row as f32));
        Some(Bounds::new(self.origin + cell, size(self.cell_width, px(LINE_HEIGHT))))
    }
}

impl TerminalView {
    fn compose(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.composed != text {
            self.composed = text.to_string().into();
            cx.notify();
        }
    }
}

/// What the terminal holds is the program's: the system gets the place of the cursor and the text in composition only.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let end = self.composed.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composed.is_empty()).then(|| 0..self.composed.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.compose("", cx);
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.compose("", cx);
        if !text.is_empty() {
            self.send(Key::Text(text.into()), Modifiers::default());
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compose(text, cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.grid.get().caret_bounds()
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

/// The text in composition, underlined, over what the program shows at the cursor.
pub(super) fn paint_composed(text: SharedString, grid: Grid, font: Font, window: &mut Window, cx: &mut App) {
    let Some(caret) = grid.caret_bounds().filter(|_| !text.is_empty()) else { return };
    let color: Hsla = rgb(theme::FG).into();
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false }),
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text, px(FONT_SIZE), &[run], None);
    window.paint_quad(fill(Bounds::new(caret.origin, size(line.width, caret.size.height)), rgb(theme::BG_MAIN)));
    // A glyph that cannot be drawn is skipped.
    let _ = line.paint(caret.origin, px(LINE_HEIGHT), TextAlign::Left, None, window, cx);
}
