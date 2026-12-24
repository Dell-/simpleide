//! Another component's `Reveal`: the cursor at the asked place, unless the user types in the text, its line in the middle when it was not on screen.

use contract::TextPosition;
use editor::position;
use gpui_kit::component::input::{EditorState, Position, RopeExt as _};
use gpui_kit::*;

use super::{Content, TextView};

/// What is left to do; each step needs the layout the draw before it made.
pub(super) enum Reveal {
    Place {
        at: TextPosition,
        /// A preview leaves the focus where it is, and the cursor too when the user types in this very text.
        focus: bool,
    },
    Centre(Position),
}

impl TextView {
    pub(crate) fn reveal(&mut self, at: TextPosition, focus: bool, cx: &mut Context<Self>) {
        if let Content::Large(large) = &self.content {
            large.view.update(cx, |view, cx| view.reveal(at, cx));
            return;
        }
        // A preview leaves the user in the comparison with the disk.
        if !focus && self.compare.is_some() {
            return;
        }
        // A loading tab may turn out to be a large file, which takes the place from here.
        self.reveal = Some(Reveal::Place { at, focus });
        self.preview = false;
        self.end_compare(cx);
        cx.notify();
    }

    pub(super) fn step_reveal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        self.reveal = match self.reveal.take() {
            Some(Reveal::Place { at, focus }) => {
                let before = window.focused(cx);
                let typed_in = editor.focus_handle(cx).is_focused(window);
                let left = editor.update(cx, |state, cx| place(state, at, focus || !typed_in, window, cx));
                match before {
                    _ if focus => {}
                    Some(before) => window.focus(&before, cx),
                    None => window.blur(cx),
                }
                left.map(Reveal::Centre)
            }
            Some(Reveal::Centre(at)) => {
                editor.update(cx, |state, cx| centre(state, at, cx));
                None
            }
            None => None,
        };
        if self.reveal.is_some() {
            cx.notify();
        }
    }
}

/// Puts the cursor there, which also focuses the text, or only scrolls there. The place if its line was not on screen.
fn place(
    state: &mut EditorState,
    at: TextPosition,
    cursor: bool,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> Option<Position> {
    let text = state.text();
    let (line, column) = position::clamp(at.line as usize, at.column as usize, text.lines_len(), |line| {
        text.slice_line(line).len_chars()
    });
    let position = Position::new(line as u32, column as u32);
    let offset = text.position_to_offset(&position);
    let area = state.input_bounds();
    let on_screen = state
        .range_to_bounds(&(offset..offset))
        .is_some_and(|row| row.top() >= area.top() && row.bottom() <= area.bottom());
    if cursor {
        state.set_cursor_position(position, window, cx);
    } else if !on_screen {
        // Near enough for the line to be drawn, wrapped lines above it aside; then it is centred.
        let above = f64::from(position.line) * state.line_height().map_or(0., |height| f64::from(f32::from(height)));
        state.set_scroll_y_f64(-(above - f64::from(f32::from(area.size.height)) / 2.).max(0.), cx);
    }
    (!on_screen).then_some(position)
}

fn centre(state: &mut EditorState, at: Position, cx: &mut Context<EditorState>) {
    let offset = state.text().position_to_offset(&at);
    let Some(row) = state.range_to_bounds(&(offset..offset)) else { return };
    let below_middle = row.center().y - state.input_bounds().center().y;
    state.scroll_by_y_f64(-f64::from(f32::from(below_middle)), cx);
}
