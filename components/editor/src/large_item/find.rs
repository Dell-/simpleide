//! Joins the find bar to the large view: the requests to the thread, the status from its answers, the
//! current match and the close.

use editor::find::{Query, QueryError};
use editor::large::{Anchor, Found, Place, Refresh, Request, Row, TextEnd};
use gpui_kit::base::async_util::unbounded;
use gpui_kit::*;

use super::select::key;
use super::{Across, LargeView, Reveal};
use crate::find_bar::{Asked, Current, FindBar, FindStatus, for_field};
#[cfg(feature = "test-support")]
use crate::find_bar::{StatusWords, status_words};

pub(super) struct Find {
    bar: Entity<FindBar>,
    open: bool,
    /// The query last asked for.
    query: Query,
    /// The number of the latest search asked of the thread.
    seq: u64,
    /// Its latest answer, `None` before the first.
    found: Option<Result<Found, QueryError>>,
    /// The view goes to the current match as the thread names another one.
    follows: bool,
    /// The close selects the current match.
    selects: bool,
    /// The steps asked of the latest search. While its answers count fewer, one is under way, and a file that grows
    /// does not keep the view from its match.
    steps: u64,
    /// The first request for rows after the latest search was asked for.
    rows_from: u64,
    /// The next rows with the current match, which was on screen as it was named, bring it into view sideways.
    across: bool,
    /// The top the queries being typed search from, however far their answers move the view; gone once the user moves
    /// the view or steps.
    origin: Option<u64>,
    /// The first byte of the match the close selected, while that selection stands.
    kept: Option<u64>,
    /// The current match's ends, taken from rows asked for after it was named (from `ends_from`).
    ends: Option<(TextEnd, TextEnd)>,
    ends_from: u64,
    /// Waits for the selection's text, to put it into the field.
    filling: Option<Task<()>>,
    _asked: Subscription,
}

impl Find {
    fn current(&self) -> Option<&editor::large::Current> {
        self.found.as_ref()?.as_ref().ok()?.current.as_ref()
    }

    fn answered_steps(&self) -> u64 {
        self.found.as_ref().and_then(|found| found.as_ref().ok()).map_or(0, |found| found.steps)
    }

    fn status(&self) -> FindStatus {
        match &self.found {
            None => FindStatus::Blank,
            Some(Err(QueryError::Invalid(reason))) => FindStatus::Invalid(reason.clone()),
            Some(Err(QueryError::TooLarge)) => FindStatus::TooLarge,
            Some(Ok(found)) => FindStatus::Count {
                current: found.current.as_ref().map(|it| it.number.map_or(Current::Unnumbered, Current::Numbered)),
                total: found.count,
                more: !found.done,
                cut: found.cut,
                line_end: found.line_end,
            },
        }
    }

    fn show_status(&self, cx: &mut App) {
        let status = self.status();
        self.bar.update(cx, |bar, cx| bar.set_status(status, cx));
    }
}

/// The ends of the current match, as far as `rows` hold it: a long line can cut it over several.
fn match_ends(rows: &[Row], marks: &[Vec<editor::large::Mark>]) -> Option<(TextEnd, TextEnd)> {
    let mut parts = rows.iter().zip(marks).filter_map(|(row, marks)| {
        let mark = marks.iter().find(|mark| mark.current)?;
        let place = Place { byte: row.bytes.start, continuation: row.continuation };
        let end = |byte: usize| TextEnd::Chars { row: place, chars: row.text[..byte].chars().count() };
        Some((end(mark.range.start), end(mark.range.end)))
    });
    let (start, end) = parts.next()?;
    Some((start, parts.next_back().map_or(end, |(_, end)| end)))
}

impl LargeView {
    /// The bar, while it is open.
    pub(crate) fn shown_bar(&self) -> Option<Entity<FindBar>> {
        self.find.as_ref().filter(|find| find.open).map(|find| find.bar.clone())
    }

    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    fn open_bar(&mut self) -> Option<&mut Find> {
        self.find.as_mut().filter(|find| find.open)
    }

    /// Ctrl+F from the view.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            self.find = Some(self.new_find(window, cx));
        }
        let Some(find) = &mut self.find else { return };
        let was_open = std::mem::replace(&mut find.open, true);
        if !was_open {
            (find.follows, find.selects) = (false, false);
            find.origin = None;
        }
        // Just past the kept match's first byte: a match that ends where it starts would be taken for it.
        let again = find.kept.map(|byte| byte + 1).or_else(|| self.select.start());
        let query = find.bar.update(cx, |bar, cx| {
            bar.open(false, None, window, cx);
            bar.query(cx)
        });
        if query != find.query {
            self.query_changed(cx);
        } else if !was_open {
            self.search(again, cx);
        }
        self.take_selection(window, cx);
        cx.notify();
    }

    fn new_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Find {
        let bar = cx.new(|cx| FindBar::new(window, cx));
        let asked = cx.subscribe_in(&bar, window, |this, _, asked: &Asked, window, cx| match asked {
            Asked::Query => this.query_changed(cx),
            Asked::Next => this.step(true),
            Asked::Previous => this.step(false),
            Asked::Close => this.close_find(window, cx),
            // A read-only view's bar has no replace parts.
            Asked::Replace | Asked::ReplaceAll => {}
        });
        Find {
            bar,
            open: false,
            query: Query::default(),
            seq: 0,
            found: None,
            follows: false,
            selects: false,
            steps: 0,
            rows_from: 0,
            across: false,
            origin: None,
            kept: None,
            ends: None,
            ends_from: 0,
            filling: None,
            _asked: asked,
        }
    }

    /// Reads the selection, as a copy does; its text goes into the field unless that was typed in meanwhile.
    fn take_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let before = find.bar.read(cx).query(cx).text;
        let top = self.top.byte;
        let (sent, answer) = unbounded::<String>();
        find.filling = Some(cx.spawn_in(window, async move |this, cx| {
            if let Ok(text) = answer.recv().await {
                let _ = this.update_in(cx, |this, window, cx| this.fill_field(&text, &before, top, window, cx));
            }
        }));
        self.read_selection(sent, cx);
    }

    /// `top` is the view's as the bar was asked for: a query the selection changes searches from there.
    fn fill_field(&mut self, selection: &str, before: &str, top: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.open_bar() else { return };
        let Some(selection) = for_field(selection.len(), || selection) else { return };
        if find.bar.read(cx).query(cx).text != before {
            return;
        }
        find.bar.update(cx, |bar, cx| bar.fill(selection, window, cx));
        if find.bar.read(cx).query(cx) != find.query {
            find.origin = Some(top);
        }
        self.query_changed(cx);
        // A selection put into the field is no query typed: the close leaves it selected.
        if let Some(find) = &mut self.find {
            find.selects = false;
        }
    }

    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let query = find.bar.read(cx).query(cx);
        if query == find.query {
            return;
        }
        find.query = query;
        (find.follows, find.selects) = (true, true);
        self.search(None, cx);
    }

    /// Asks the thread for the bar's query in the place of the search before: from `from`, else from where the typing
    /// began.
    fn search(&mut self, from: Option<u64>, cx: &mut Context<Self>) {
        let here = self.top.byte;
        let Some(find) = &mut self.find else { return };
        let top = from.unwrap_or_else(|| *find.origin.get_or_insert(here));
        find.seq += 1;
        (find.found, find.ends, find.steps) = (None, None, 0);
        (find.ends_from, find.rows_from) = (self.seq + 1, self.seq + 1);
        let query = (!find.query.text.is_empty()).then(|| find.query.clone());
        // The marks of the search before stay until the new one's first rows, or they would blink at each letter; for a
        // file that is gone no rows come.
        let keeps_marks = query.is_some() && !self.gone;
        if let Some(thread) = &self.thread {
            thread.request(Request::Find { seq: find.seq, query, top });
        }
        find.show_status(cx);
        if keeps_marks {
            self.forget_match();
            self.ask_rows_again();
        } else {
            self.drop_marks();
        }
        cx.notify();
    }

    /// Takes the marks of the search before away, with what it was still bringing into view.
    fn drop_marks(&mut self) {
        self.forget_match();
        self.marks = Vec::new();
        self.marks_from = self.seq + 1;
        self.ask_rows_again();
    }

    /// No rows of the latest search will come: marks still shown from the one before go.
    pub(super) fn drop_old_marks(&mut self) {
        if self.find.as_ref().is_some_and(|find| self.answered < find.rows_from) {
            self.marks = Vec::new();
        }
    }

    fn forget_match(&mut self) {
        if let Some(find) = &mut self.find {
            find.across = false;
        }
        if matches!(self.reveal, Some(Reveal::Match(_))) {
            self.reveal = None;
        }
        if matches!(self.across_to, Some((_, Across::Match))) {
            self.across_to = None;
        }
    }

    /// The rows shown once more, with the marks as they are now.
    fn ask_rows_again(&mut self) {
        if !self.gone {
            self.request_rows();
            self.request_reveal();
        }
    }

    pub(crate) fn step(&mut self, forwards: bool) {
        // The thread drops it.
        if self.gone {
            return;
        }
        let Some(find) = self.open_bar() else { return };
        (find.follows, find.selects, find.origin) = (true, true, None);
        find.steps += 1;
        if let Some(thread) = &self.thread {
            thread.request(Request::Step { forwards });
        }
    }

    /// The steps asked are dropped: the answer that says so does not move the view. A query without one goes on in the
    /// file's next version.
    pub(super) fn search_failed(&mut self) {
        if let Some(find) = self.find.as_mut().filter(|find| find.steps > find.answered_steps()) {
            find.follows = false;
        }
    }

    pub(super) fn searching(&self, seq: u64) -> bool {
        self.find.as_ref().is_some_and(|find| find.open && find.seq == seq)
    }

    pub(super) fn found(&mut self, seq: u64, found: Result<Found, QueryError>, cx: &mut Context<Self>) {
        if !self.searching(seq) {
            return;
        }
        let Some(find) = &mut self.find else { return };
        let before = find.current().map(|current| current.bytes.clone());
        let answered = find.answered_steps();
        find.found = Some(found);
        // A step can land on the same match; one that failed leaves the way to the match before it as it was.
        let stepped = find.follows && find.answered_steps() != answered;
        find.show_status(cx);
        let now = find.current().map(|current| current.bytes.clone());
        if now == before && !stepped {
            return;
        }
        (find.ends, find.ends_from) = (None, self.seq + 1);
        let goes_to = now.filter(|_| find.follows && !self.gone);
        self.forget_match();
        match goes_to {
            Some(current) if !self.shows_whole(current.start) => {
                (self.reveal, self.across_to) = (Some(Reveal::Match(current.start)), None);
                self.request_reveal();
            }
            on_screen => {
                if let Some(find) = &mut self.find {
                    find.across = on_screen.is_some();
                }
                self.ask_rows_again();
            }
        }
        cx.notify();
    }

    /// Whether `byte` is in a row shown wholly, with no move of the view under way.
    fn shows_whole(&self, byte: u64) -> bool {
        let settled =
            self.reveal.is_none() && self.move_by == 0 && matches!(self.at, Anchor::Row(top) if top == self.top);
        settled && self.rows.iter().take(self.full).any(|row| row.bytes.contains(&byte))
    }

    /// The next query searches from the view's top, wherever the user has taken it.
    pub(super) fn moved_by_hand(&mut self) {
        if let Some(find) = &mut self.find {
            find.origin = None;
        }
    }

    /// Keeps the current match's ends, which the close selects, from the rows of the request `seq`.
    pub(super) fn take_match_ends(&mut self, seq: u64) {
        let Some(find) = self.find.as_mut().filter(|find| find.open && seq >= find.ends_from) else { return };
        let Some((start, end)) = match_ends(&self.rows, &self.marks) else { return };
        if std::mem::take(&mut find.across)
            && let TextEnd::Chars { row, .. } = start
        {
            self.across_to = Some((row, Across::Match));
        }
        // A match cut over rows may have one part only among these.
        find.ends = Some(find.ends.map_or((start, end), |(from, to)| {
            (std::cmp::min_by_key(from, start, |&at| key(at)), std::cmp::max_by_key(to, end, |&at| key(at)))
        }));
    }

    /// The user's own selection is not replaced by the close.
    pub(super) fn selected_by_hand(&mut self) {
        if let Some(find) = &mut self.find {
            (find.selects, find.kept) = (false, None);
        }
    }

    /// The file is another version than the rows and the search were of.
    pub(super) fn find_in_changed(&mut self, refresh: Refresh, cx: &mut App) {
        let rebuilt = refresh == Refresh::Rebuilt;
        let Some(find) = &mut self.find else { return };
        if rebuilt {
            (find.origin, find.kept) = (None, None);
        }
        if !find.open {
            return;
        }
        // A search that has answered does not move the view again because the file changed; a step still does.
        let answered = matches!(&find.found, Some(Ok(found)) if found.done || found.current.is_some());
        find.follows &= !answered || (find.steps > find.answered_steps() && !rebuilt);
        if rebuilt {
            (find.found, find.ends) = (None, None);
            find.show_status(cx);
            self.forget_match();
        }
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.open_bar() else { return };
        find.open = false;
        find.filling = None;
        find.seq += 1;
        let (seq, ends) = (find.seq, find.ends.take().filter(|_| find.selects));
        if ends.is_some() {
            find.kept = find.current().map(|current| current.bytes.start);
        }
        find.bar.update(cx, |bar, _| bar.closed());
        if let Some(thread) = &self.thread {
            thread.request(Request::Find { seq, query: None, top: 0 });
        }
        if let Some((from, to)) = ends {
            self.select.set(from, to);
        }
        self.drop_marks();
        self.focus.focus(window, cx);
        cx.notify();
    }
}

#[cfg(feature = "test-support")]
impl LargeView {
    /// What the open bar's status shows, for the behaviour tests: `status_words` of the status given to the bar,
    /// `None` while no bar is open.
    pub(crate) fn find_status(&self, cx: &App) -> Option<StatusWords> {
        Some(status_words(self.shown_bar()?.read(cx).status()))
    }
}
