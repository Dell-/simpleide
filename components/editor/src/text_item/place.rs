//! A change of the whole text, a reload or Replace All, keeps the cursor, the selection and the top line on their text.

use editor::reload::Moves;
use gpui_kit::component::input::{DisplayPoint, EditorState, RopeExt as _};
use gpui_kit::*;

use super::TextView;

/// The text at the top of the view, and how far the view is scrolled past the top of its row.
#[derive(Clone, Copy)]
pub(super) struct Top {
    offset: usize,
    past_row: f64,
}

/// Whose change `replace_span` puts in: another program's counts to the undo history's limit.
#[derive(Clone, Copy)]
pub(super) enum Change {
    Disk,
    User,
}

impl TextView {
    pub(super) fn replace_span(
        &mut self,
        editor: &Entity<EditorState>,
        moves: &Moves,
        text: &str,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = self.top.take();
        self.top = editor.update(cx, |state, cx| replace_span(state, moves, text, change, pending, window, cx));
        self.blame.text_changed();
        self.update_changes(cx);
    }
}

/// Replaces the changed part of the text as one undo step. `pending` is the top of an earlier reload that
/// was not drawn: the kit still answers with the scroll from before it.
fn replace_span(
    state: &mut EditorState,
    moves: &Moves,
    text: &str,
    change: Change,
    pending: Option<Top>,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> Option<Top> {
    let scroll = state.scroll_offset();
    let top = pending.or_else(|| top_of(state));
    let (selected, reversed) = (state.selected_range(), state.is_selection_reversed());
    let (start, end) = (moves.follow(selected.start), moves.follow(selected.end));
    state.set_selected_range(moves.span.range.clone(), cx);
    let put = text[moves.span.text.clone()].to_string();
    match change {
        Change::Disk => state.replace_external(put, window, cx),
        Change::User => state.replace(put, window, cx),
    }
    state.set_selected_range_with_direction(start.min(end)..start.max(end), reversed, cx);
    state.set_scroll_offset(scroll, cx);
    let (top, height) = (top?, line_height(state)?);
    let offset = moves.follow(top.offset);
    let row = state.display_map().offset_to_display_row(offset, false);
    state.set_scroll_y_f64(-(row as f64 * height + top.past_row), cx);
    Some(Top { offset, ..top })
}

fn top_of(state: &EditorState) -> Option<Top> {
    let height = line_height(state)?;
    let down = (-state.scroll_y_f64()).max(0.);
    let map = state.display_map();
    let row = ((down / height) as usize).min(map.display_row_count().checked_sub(1)?);
    let at = map.display_pos_to_buffer_pos(DisplayPoint::new(row, 0));
    let offset = state.text().line_start_offset(at.line) + at.col;
    Some(Top { offset, past_row: down - row as f64 * height })
}

fn line_height(state: &EditorState) -> Option<f64> {
    Some(f64::from(f32::from(state.line_height()?)))
}
