//! The writes of the find bar into the text: they use the places of an answer that is `fresh`.

use editor::reload;
use gpui_kit::component::input::RopeExt as _;
use gpui_kit::*;

use super::super::TextView;
use super::super::place::Change;
use super::search::replaced;
use super::{Ask, Find, Goal, bytes, line_start};
use crate::hold;

impl TextView {
    /// Whether there is a match that may be written over: the kit's `replace` changes a read-only text too, and a cut
    /// match may be a part of the real one or a false one.
    fn may_replace(&self) -> bool {
        let written = |find: &Find| !find.matches.is_empty() && find.answer.as_ref().is_some_and(|answer| !answer.cut);
        self.locked().is_none() && self.find.as_ref().is_some_and(written)
    }

    pub(super) fn replace_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_replace() {
            return;
        }
        let (Some(editor), Some(find)) = (&self.editor, &mut self.find) else { return };
        let Some(found) = find.matches.get(find.current).map(bytes) else { return };
        let Some(answer) = &find.answer else { return };
        let text = editor.read(cx).text();
        let mut replacement = find.bar.read(cx).replacement(cx);
        // The line is copied on the UI thread, and may be a very long one.
        if answer.matcher.expands(&replacement) {
            let row = text.offset_to_point(found.start).row;
            let line = line_start(text, row)..line_start(text, row + 1);
            let in_line = found.start - line.start..found.end - line.start;
            replacement =
                answer.matcher.replacement(&text.slice(line).to_string(), in_line, &replacement).into_owned().into();
        }
        let end = editor.update(cx, |state, cx| {
            // An unfinished composition would be replaced in the place of the selection.
            state.unmark_text(window, cx);
            state.set_selected_range(found, cx);
            state.replace(replacement, window, cx);
            state.cursor()
        });
        find.goal = Goal::After { at: end, ours: true };
        find.stale = true;
    }

    /// The new text and where the places go are made off the UI thread.
    pub(super) fn replace_every(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_replace() {
            return;
        }
        let (Some(editor), Some(find)) = (&self.editor, &mut self.find) else { return };
        if find.replacing.is_some() {
            return;
        }
        let shown = editor.read(cx).text().clone();
        let matches = find.matches.clone();
        let Some(matcher) = find.answer.as_ref().map(|answer| answer.matcher.clone()) else { return };
        let replacement = find.bar.read(cx).replacement(cx);
        let held = hold::gate(hold::Step::Replace, cx);
        find.replacing = Some(cx.spawn_in(window, async move |this, cx| {
            let (shown, new, moves) = cx
                .background_spawn(async move {
                    let old = shown.to_string();
                    let new = replaced(&old, &matches, &matcher, &replacement);
                    let moves = reload::moves(&old, &new);
                    held.await;
                    (shown, new, moves)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let (Some(editor), Some(find)) = (this.editor.clone(), &mut this.find) else { return };
                find.replacing = None;
                if *editor.read(cx).text() != shown {
                    return this.ask(Ask::ReplaceAll, window, cx);
                }
                let Some(moves) = moves else { return };
                if this.locked().is_none() {
                    this.replace_span(&editor, &moves, &new, Change::User, window, cx);
                }
            });
        }));
    }
}
