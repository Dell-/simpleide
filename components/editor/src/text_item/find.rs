//! Joins the find bar to the text: the background search, the places it found, the current match, the
//! marks, the steps and the replacements.
//!
//! The places are of one version of the text. Whatever uses one (a step, a replacement) first asks `fresh`, and waits
//! for the next answer when the text is another by now.

use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use editor::find::{Query, QueryError};
use gpui_kit::component::input::{
    EditorState, Escape, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, Replace, Rope, RopeExt as _,
    Search,
};
use gpui_kit::*;

mod replace;
mod search;

use search::{Answer, Found, search};

use super::{NextMatch, PreviousMatch, TextView};
use crate::find_bar::{Asked, BESIDE, Current, FindBar, FindStatus, for_field};
use crate::hold;

/// The matches given to the kit at most, the current one among them.
const MARKS: usize = 20_000;

pub(super) struct Find {
    pub(super) bar: Entity<FindBar>,
    pub(super) open: bool,
    pub(super) current_mark: RangeDecorationCollection,
    pub(super) other_marks: RangeDecorationCollection,
    /// The query last asked for.
    query: Query,
    /// The answer of the last search, `None` while there is none for `query`.
    answer: Option<Answer>,
    /// In the order of the text; 8 bytes each, and a text tab's file is far under 4 GB.
    matches: Arc<Vec<Range<u32>>>,
    current: usize,
    /// The text the matches are of.
    searched: Rope,
    /// The text has changed since the answer: its places are not used, and not marked again.
    stale: bool,
    /// What the next answer does with the current match.
    goal: Goal,
    /// One search a tab: the next one starts when this one has returned.
    pub(super) running: Option<Running>,
    /// Asked while the answer was not there.
    waiting: VecDeque<Ask>,
    replacing: Option<Task<()>>,
    /// The lines whose matches are marked.
    marked: Range<usize>,
    /// The selection is the current match: its own fill is off.
    fill_off: bool,
    /// The current match was selected and its draw has not been looked at yet.
    reveal: bool,
    _asked: Subscription,
}

pub(super) struct Running {
    pub(super) cancel: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Running {
    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A closed tab drops its search: the task alone cannot interrupt the closure that runs, only the flag can.
impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Clone, Copy)]
enum Goal {
    /// Selects nothing: the current match is the first at or after the selection's start.
    Keep,
    /// A new query: the first match that ends at or after the top of the view, selected and shown.
    Top,
    /// After a replacement: the first match at or after `at`, the end of what was put in, selected and shown.
    After {
        at: usize,
        /// The change of the text that the replacement sends is still to come.
        ours: bool,
    },
}

#[derive(Clone, Copy)]
pub(super) enum Ask {
    Next,
    Previous,
    Replace,
    ReplaceAll,
}

fn bytes(found: &Range<u32>) -> Range<usize> {
    found.start as usize..found.end as usize
}

fn line_start(text: &Rope, line: usize) -> usize {
    if line < text.lines_len() { text.line_start_offset(line) } else { text.len() }
}

impl Find {
    fn status(&self) -> FindStatus {
        let Some(answer) = &self.answer else { return FindStatus::Blank };
        let total = self.matches.len() as u64;
        let current = (total > 0).then(|| Current::Numbered(self.current as u64 + 1));
        FindStatus::Count { current, total, more: false, cut: answer.cut, line_end: answer.matcher.names_line_end() }
    }

    fn show_status(&self, cx: &mut App) {
        let status = self.status();
        self.bar.update(cx, |bar, cx| bar.set_status(status, cx));
    }

    /// Forgets the places and takes their marks away.
    fn forget(&mut self, cx: &mut App) {
        self.answer = None;
        self.matches = Arc::default();
        self.current = 0;
        self.current_mark.clear(cx);
        self.other_marks.clear(cx);
    }

    /// An answer that comes late must not move a user who has gone on typing: it selects nothing, and what was asked
    /// before the edit is not done. A "Replace All" stays: it starts again from the newer text.
    fn keep_the_place(&mut self) {
        self.goal = Goal::Keep;
        self.waiting.retain(|ask| matches!(ask, Ask::ReplaceAll));
    }

    fn cancel(&self) {
        if let Some(running) = &self.running {
            running.stop();
        }
    }

    /// The matches of the lines on screen and as many on each side.
    fn mark(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        let state = editor.read(cx);
        let text = state.text();
        let visible = state.visible_row_range().unwrap_or_default();
        self.marked = visible.start.saturating_sub(visible.len())..visible.end + visible.len();
        let (start, end) = (line_start(text, self.marked.start), line_start(text, self.marked.end));
        let mut first = self.matches.partition_point(|found| found.end as usize <= start);
        let mut last = self.matches.partition_point(|found| (found.start as usize) < end);
        // The current one may lie outside these and is given all the same.
        let others = MARKS - 1;
        if last - first > others {
            let middle = line_start(text, visible.start + visible.len() / 2);
            let middle = self.matches.partition_point(|found| (found.start as usize) < middle);
            first = middle.saturating_sub(others / 2).clamp(first, last - others);
            last = first + others;
        }
        let mark = |found: &Range<u32>, color: Hsla| {
            RangeDecoration::new(bytes(found)).with_style(RangeDecorationStyle::Fill).with_color(color)
        };
        let others = (first..last).filter(|&index| index != self.current);
        let others = others.map(|index| mark(&self.matches[index], rgba(theme::FIND_OTHER).into()));
        let others = others.collect();
        let current = self.matches.get(self.current).map(|found| mark(found, rgb(theme::FIND_MATCH).into()));
        self.other_marks.set(others, cx);
        self.current_mark.set(current.into_iter().collect(), cx);
    }

    /// Over the current match the selection's fill would hide the mark, which lies under it.
    fn fill(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        let off = self.open && self.current_mark.get_ranges(cx).first() == Some(&editor.read(cx).selected_range());
        if off != self.fill_off {
            self.fill_off = off;
            let fill = (!off).then(|| rgb(theme::SELECTION_INACTIVE).into());
            editor.update(cx, |state, cx| state.set_inactive_selection_background(fill, cx));
        }
    }

    /// The kit scrolls sideways to a selection's start, which can leave the end of a match past the right edge.
    fn reveal_the_end(&mut self, editor: &Entity<EditorState>, cx: &mut App) {
        if !std::mem::take(&mut self.reveal) {
            return;
        }
        let Some(found) = self.matches.get(self.current).map(bytes) else { return };
        let state = editor.read(cx);
        let Some(drawn) = state.range_to_bounds(&found) else { return };
        let text = state.text();
        let line = text.line_start_offset(text.offset_to_point(found.start).row);
        let Some(from) = state.range_to_bounds(&(line..line)) else { return };
        // A match wider than the view goes no further than its start at the text's left edge.
        let most = drawn.left() - (from.left() - state.scroll_offset().x);
        let past = (drawn.right() + BESIDE - state.input_bounds().right()).min(most);
        if past > px(0.) {
            let mut offset = state.scroll_offset();
            offset.x -= past;
            editor.update(cx, |state, cx| state.set_scroll_offset(offset, cx));
        }
    }

    /// Marks the current match, and with `select` selects it and brings it into view.
    fn show_current(&mut self, select: bool, editor: &Entity<EditorState>, cx: &mut App) {
        self.mark(editor, cx);
        if let Some(found) = self.matches.get(self.current).filter(|_| select).map(bytes) {
            editor.update(cx, |state, cx| state.set_selected_range(found, cx));
            self.reveal = true;
        }
        self.fill(editor, cx);
        self.show_status(cx);
    }
}

/// Painted after the text, when the lines on screen are those of this frame.
pub(super) fn after_the_text(view: WeakEntity<TextView>) -> impl IntoElement {
    let kept = canvas(
        |_, _, _| (),
        move |_, _, _, cx| {
            cx.defer(move |cx| {
                let _ = view.update(cx, |view, cx| view.keep_marks(cx));
            })
        },
    );
    kept.absolute().size_0()
}

impl TextView {
    /// The keys of the bar that the text leaves to the view.
    pub(super) fn find_keys(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|this, _: &Search, window, cx| this.open_find(false, window, cx)))
            .on_action(cx.listener(|this, _: &Replace, window, cx| this.open_find(true, window, cx)))
            .on_action(cx.listener(|this, _: &NextMatch, window, cx| this.ask(Ask::Next, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousMatch, window, cx| this.ask(Ask::Previous, window, cx)))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.find.as_ref().is_some_and(|find| find.open) {
                    this.close_find(true, window, cx);
                } else {
                    cx.propagate();
                }
            }))
    }

    /// The bar for this draw, when it is open.
    pub(super) fn shown_bar(&self, cx: &mut Context<Self>) -> Option<Entity<FindBar>> {
        let bar = self.find.as_ref().filter(|find| find.open)?.bar.clone();
        let editable = self.locked().is_none();
        bar.update(cx, |bar, cx| bar.set_replaceable(editable, cx));
        Some(bar)
    }

    /// Ctrl+F and Ctrl+H from the text.
    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Neither the rendered Markdown nor Compare shows the text.
        if self.rendered() || self.compare.is_some() {
            return;
        }
        let Some(editor) = self.editor.clone() else { return };
        if self.find.is_none() {
            self.find = Some(self.new_find(&editor, window, cx));
        }
        let selection = {
            let state = editor.read(cx);
            let range = state.selected_range();
            let taken = (!range.is_empty()).then_some(range);
            taken.and_then(|range| for_field(range.len(), || state.text().slice(range).to_string()))
        };
        let editable = self.locked().is_none();
        let Some(find) = &mut self.find else { return };
        let was_open = std::mem::replace(&mut find.open, true);
        let query = find.bar.update(cx, |bar, cx| {
            bar.set_replaceable(editable, cx);
            bar.open(replace, selection.as_deref(), window, cx);
            bar.query(cx)
        });
        if query != find.query {
            self.query_changed(window, cx);
        } else if !was_open {
            // The text may have changed while the bar was closed.
            self.start_search(window, cx);
        }
        cx.notify();
    }

    fn new_find(&mut self, editor: &Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) -> Find {
        let bar = cx.new(|cx| FindBar::new(window, cx));
        let asked = cx.subscribe_in(&bar, window, |this, _, asked: &Asked, window, cx| match asked {
            Asked::Query => this.query_changed(window, cx),
            Asked::Next => this.ask(Ask::Next, window, cx),
            Asked::Previous => this.ask(Ask::Previous, window, cx),
            Asked::Replace => this.ask(Ask::Replace, window, cx),
            Asked::ReplaceAll => this.ask(Ask::ReplaceAll, window, cx),
            Asked::Close => this.close_find(true, window, cx),
        });
        let (current_mark, other_marks) = editor.update(cx, |state, cx| {
            (
                state.create_range_decorations_collection(Vec::new(), cx),
                state.create_range_decorations_collection(Vec::new(), cx),
            )
        });
        Find {
            bar,
            open: false,
            current_mark,
            other_marks,
            query: Query::default(),
            answer: None,
            matches: Arc::default(),
            current: 0,
            searched: Rope::new(),
            stale: false,
            goal: Goal::Keep,
            running: None,
            waiting: VecDeque::new(),
            replacing: None,
            marked: 0..0,
            fill_off: false,
            reveal: false,
            _asked: asked,
        }
    }

    pub(super) fn close_find(&mut self, focus_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(find)) = (&self.editor, &mut self.find) else { return };
        if !find.open {
            return;
        }
        find.open = false;
        find.cancel();
        find.waiting.clear();
        find.replacing = None;
        find.goal = Goal::Keep;
        find.forget(cx);
        find.fill(editor, cx);
        find.show_status(cx);
        find.bar.update(cx, |bar, _| bar.closed());
        if focus_text {
            self.focus_editor(window, cx);
        }
        cx.notify();
    }

    fn query_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let query = find.bar.read(cx).query(cx);
        if query == find.query {
            return;
        }
        find.query = query;
        find.goal = Goal::Top;
        find.answer = None;
        // What was asked was asked of the older query's matches.
        find.waiting.clear();
        find.replacing = None;
        find.show_status(cx);
        self.start_search(window, cx);
    }

    /// The text was edited, by anyone.
    pub(super) fn search_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut().filter(|find| find.open) else { return };
        find.stale = true;
        match find.goal {
            Goal::After { at, ours: true } => find.goal = Goal::After { at, ours: false },
            _ => find.keep_the_place(),
        }
        self.start_search(window, cx);
    }

    fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(find)) = (&self.editor, &mut self.find) else { return };
        find.cancel();
        if find.query.text.is_empty() {
            find.waiting.clear();
            find.forget(cx);
            find.show_status(cx);
            return;
        }
        // The one that runs starts the next when it returns.
        if find.running.is_some() {
            return;
        }
        let text = editor.read(cx).text().clone();
        let query = find.query.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let held = hold::gate(hold::Step::Find, cx);
        let cancelled = cancel.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let (text, result) = cx
                .background_spawn(async move {
                    let result = search(&query, &text, &cancelled);
                    held.await;
                    (text, result)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| this.found(text, result, window, cx));
        });
        find.running = Some(Running { cancel, _task: task });
    }

    fn found(&mut self, text: Rope, result: Option<Found>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(editor), Some(find)) = (self.editor.clone(), &mut self.find) else { return };
        let cancelled = find.running.take().is_none_or(|running| running.cancel.load(Ordering::Relaxed));
        if !find.open {
            return;
        }
        let Some(result) = result.filter(|_| !cancelled) else { return self.start_search(window, cx) };
        if *editor.read(cx).text() != text {
            // A change that sent no event, an input method's composition: as after any edit.
            find.keep_the_place();
            return self.start_search(window, cx);
        }
        find.searched = text;
        find.stale = false;
        let goal = std::mem::replace(&mut find.goal, Goal::Keep);
        let (matches, answer) = match result {
            Ok(found) => found,
            Err(error) => {
                find.waiting.clear();
                find.forget(cx);
                find.fill(&editor, cx);
                let status = match error {
                    QueryError::Invalid(reason) => FindStatus::Invalid(reason),
                    QueryError::TooLarge => FindStatus::TooLarge,
                };
                find.bar.update(cx, |bar, cx| bar.set_status(status, cx));
                return;
            }
        };
        let count = matches.len();
        let state = editor.read(cx);
        find.current = match goal {
            Goal::Keep => {
                let at = state.selected_range().start;
                let index = matches.partition_point(|found| (found.start as usize) < at);
                if index == count { 0 } else { index }
            }
            Goal::Top => {
                let line = state.visible_row_range().map_or(0, |rows| rows.start);
                let at = line_start(state.text(), line);
                matches.partition_point(|found| (found.end as usize) < at).min(count.saturating_sub(1))
            }
            Goal::After { at, .. } => {
                let index = matches.partition_point(|found| (found.start as usize) < at);
                if index == count { 0 } else { index }
            }
        };
        find.matches = Arc::new(matches);
        find.answer = Some(answer);
        find.show_current(!matches!(goal, Goal::Keep), &editor, cx);
        self.run_waiting(window, cx);
    }

    /// Whether the places are those of the text as it is now.
    fn fresh(&self, cx: &App) -> bool {
        let (Some(editor), Some(find)) = (&self.editor, &self.find) else { return false };
        find.running.is_none() && !find.stale && *editor.read(cx).text() == find.searched
    }

    pub(super) fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find.as_ref().is_some_and(|find| find.open) {
            return;
        }
        if let Some(find) = &mut self.find {
            find.waiting.push_back(ask);
        }
        // The compare of the whole text is made once for an ask: it takes milliseconds in a long one.
        if self.fresh(cx) {
            self.run_waiting(window, cx);
        } else if self.find.as_ref().is_some_and(|find| find.running.is_none()) {
            self.start_search(window, cx);
        }
    }

    /// Does what was asked, in order, until a replacement makes the places stale. The caller knows them to be those of
    /// the text.
    fn run_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(ask) = self.find.as_mut().filter(|find| !find.stale).and_then(|find| find.waiting.pop_front()) {
            match ask {
                Ask::Next => self.step(true, cx),
                Ask::Previous => self.step(false, cx),
                Ask::Replace => self.replace_current(window, cx),
                Ask::ReplaceAll => self.replace_every(window, cx),
            }
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let (Some(editor), Some(find)) = (&self.editor, &mut self.find) else { return };
        let count = find.matches.len();
        if count == 0 {
            return;
        }
        find.current = (find.current + if forward { 1 } else { count - 1 }) % count;
        find.show_current(true, editor, cx);
    }

    /// After each draw of the text: the view may have left the marked lines, and the selection the current match.
    pub(super) fn keep_marks(&mut self, cx: &mut Context<Self>) {
        let (Some(editor), Some(find)) = (&self.editor, &mut self.find) else { return };
        if !find.open {
            return;
        }
        let visible = editor.read(cx).visible_row_range().unwrap_or_default();
        let left = visible.start < find.marked.start || visible.end > find.marked.end;
        if left && !find.stale && find.answer.is_some() {
            find.mark(editor, cx);
        }
        find.reveal_the_end(editor, cx);
        find.fill(editor, cx);
    }
}
