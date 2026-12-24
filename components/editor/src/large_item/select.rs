//! The selection of the large view: the pointer, its keys, the copy request and its answer.

use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;

use editor::large::{Anchor, Copied, Place, Reach, Request, Row, TextEnd};
use gpui_kit::base::AutoScroll;
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::*;

use super::disk::opening;
use super::paint::chars_at;
use super::{Across, LargeView};

/// The mark of the selection painted on one row, in the window, before clipping.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnMark {
    pub bounds: Bounds<Pixels>,
    pub color: Hsla,
}

/// The most a sideways drag moves the rows in one turn of its timer, as much as a drag up or down moves them.
const MOST_ACROSS: Pixels = px(64.);
/// Ends whose rows start farther apart than this hold more than the find's field takes: a row is 4,096 characters.
const FIELD_ROWS_APART: u64 = 32 * 1024;

/// An action that goes by the selection's moving end.
enum Then {
    Reach(Reach),
    Copy,
    /// The selection's text, for the find's query field.
    Field(Sender<String>),
}

/// Where the answer of a copy goes.
pub(super) enum CopyFor {
    Clipboard,
    Field(Sender<String>),
}

#[derive(Default)]
pub(super) struct Select {
    /// The end that stays and the end that moves. Kept by keys that close it up, gone after a click.
    ends: Option<(TextEnd, TextEnd)>,
    /// Where the last click was: the end a drag or a Shift+click selects from.
    clicked: Option<TextEnd>,
    drag: Option<Point<Pixels>>,
    /// Goes on scrolling while the pointer of a drag is held past an edge.
    auto: AutoScroll,
    /// The ends asked of the thread and not yet answered, and what waits for them.
    reaching: Option<Task<()>>,
    waiting: VecDeque<Then>,
    /// The number of the latest question about ends, and of an earlier one a Ctrl+C still waits for.
    asked: u64,
    owed: Option<u64>,
    /// A question about ends not yet sent: the thread answers one at a time, and sending it would drop the one `owed`.
    /// No Ctrl+C waits for it, so what one waits for is always with the thread.
    held: Option<Request>,
    copies: u64,
    copying: Option<CopyFor>,
    cut: bool,
    /// Where the last frame put the text, and its rows as shaped.
    pub(super) area: Bounds<Pixels>,
    pub(super) text_x: Pixels,
    pub(super) rows: Rc<Vec<Row>>,
    pub(super) lines: Vec<ShapedLine>,
    #[cfg(feature = "test-support")]
    pub(super) marks: Vec<Option<DrawnMark>>,
}

pub(super) fn key(end: TextEnd) -> (u64, usize) {
    match end {
        TextEnd::Byte(byte) => (byte, 0),
        TextEnd::Chars { row, chars } => (row.byte, chars),
    }
}

/// The two ends, the earlier one first; none when nothing lies between them.
fn ordered(anchor: TextEnd, head: TextEnd) -> Option<(TextEnd, TextEnd)> {
    let (from, to) = if key(anchor) <= key(head) { (anchor, head) } else { (head, anchor) };
    (key(from) != key(to)).then_some((from, to))
}

impl Select {
    pub(super) fn span(&self) -> Option<(TextEnd, TextEnd)> {
        self.ends.and_then(|(anchor, head)| ordered(anchor, head))
    }

    /// The start of the row the selection starts in, or the byte it starts at.
    pub(super) fn start(&self) -> Option<u64> {
        self.span().map(|(from, _)| key(from).0)
    }

    /// The ends a Shift key or a Shift+click moves: the selection's, or both at the last click.
    fn ends_or_click(&self) -> Option<(TextEnd, TextEnd)> {
        self.ends.or(self.clicked.map(|at| (at, at)))
    }

    /// Where the selection starts and ends on the row holding the file's `bytes` and `chars` characters; the flag says
    /// that it goes on past the row's end.
    pub(super) fn on_row(&self, bytes: &Range<u64>, chars: usize) -> Option<(usize, usize, bool)> {
        let (from, to) = self.span()?;
        let (from, to) = (key(from), key(to));
        if from.0 > bytes.start || to.0 < bytes.start {
            return None;
        }
        let start = if from.0 == bytes.start { from.1 } else { 0 };
        // An end at a byte can lie inside a row that has grown since.
        Some(if to.0 == bytes.start { (start, to.1, false) } else { (start, chars, to.0 > bytes.end) })
    }

    /// The file's bytes are others now: no offset of the version before means anything.
    pub(super) fn forget(&mut self) {
        (self.ends, self.clicked) = (None, None);
        self.stop_dragging();
        self.waiting.clear();
        self.stop_reaching();
        (self.owed, self.copying, self.cut) = (None, None, false);
    }

    fn stop_dragging(&mut self) {
        self.drag = None;
        self.auto.stop();
    }

    /// Gives up the ends asked for. A Ctrl+C waiting for them is still made, of what is answered.
    fn stop_reaching(&mut self) {
        if self.waiting.iter().any(|then| matches!(then, Then::Copy))
            && let Some(reaching) = self.reaching.take()
        {
            self.owed = Some(self.asked);
            reaching.detach();
        } else {
            self.held = None;
        }
        self.asked += 1;
        self.reaching = None;
        self.waiting.clear();
    }

    pub(super) fn set(&mut self, anchor: TextEnd, head: TextEnd) {
        self.ends = Some((anchor, head));
        self.clicked = Some(anchor);
    }
}

impl LargeView {
    pub(crate) fn copy_cut(&self) -> bool {
        self.select.cut
    }

    /// The end under `position`, the nearest one for a position outside the rows.
    fn end_at(&self, position: Point<Pixels>) -> Option<TextEnd> {
        let row_height = px(theme::EDITOR_LINE_HEIGHT);
        let index = ((position.y - self.select.area.top()) / row_height).floor().max(0.) as usize;
        // The rows as painted: newer ones may have arrived and not been drawn.
        let index = index.min(self.select.rows.len().checked_sub(1)?);
        let (row, line) = (&self.select.rows[index], &self.select.lines[index]);
        let x = position.x - self.select.text_x + self.scroll_x;
        let mut index = line.closest_index_for_x(x);
        // Past the start of the last character the shaping answers the text's end, also from that character's left half.
        let last = line.len() - row.text.chars().next_back().map_or(0, |c| if c == '\t' { 1 } else { c.len_utf8() });
        if index == line.len() && x < (line.x_for_index(last) + line.width) / 2. {
            index = last;
        }
        let chars = chars_at(&row.text, index);
        Some(TextEnd::Chars { row: Place { byte: row.bytes.start, continuation: row.continuation }, chars })
    }

    pub(super) fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(at) = self.end_at(event.position) else { return };
        self.selected_by_hand();
        self.select.stop_reaching();
        self.select.stop_dragging();
        match event.click_count {
            1 => {
                if event.modifiers.shift {
                    let anchor = self.select.ends_or_click().map_or(at, |(anchor, _)| anchor);
                    self.select.set(anchor, at);
                } else {
                    (self.select.ends, self.select.clicked) = (None, Some(at));
                }
                self.select.drag = Some(event.position);
            }
            2 => self.reach(at, Reach::Word, cx),
            _ => self.reach(at, Reach::Line, cx),
        }
        cx.notify();
    }

    /// A pointer held past an edge of the text scrolls, by the rule of the kit's text tab up and down.
    pub(super) fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.select.drag.is_none() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.release();
            return;
        }
        let position = event.position;
        self.select.drag = Some(position);
        let down = AutoScroll::compute_delta(position.y, self.select.area);
        let delta = down.or((self.past_sides(position.x) != px(0.)).then_some(px(0.)));
        self.select.auto.set(delta, cx, |down, view, cx| view.drag_on(down, cx));
        cx.notify();
    }

    /// How far `x` lies past the right edge of the text, or (negative) past its left one.
    fn past_sides(&self, x: Pixels) -> Pixels {
        (x - self.select.area.right()).max(px(0.)) + (x - self.select.text_x).min(px(0.))
    }

    /// A turn of the drag's timer: the far end follows at the next paint.
    fn drag_on(&mut self, down: Pixels, cx: &mut Context<Self>) {
        let Some(position) = self.select.drag else { return };
        let across = self.past_sides(position.x).clamp(-MOST_ACROSS, MOST_ACROSS);
        self.scroll_x = (self.scroll_x + across).clamp(px(0.), self.max_scroll_x());
        self.turn_down(down, cx);
        cx.notify();
    }

    pub(super) fn release(&mut self) {
        self.select.stop_dragging();
    }

    /// Takes the moving end to the pointer of a drag, over the rows now shown.
    pub(super) fn follow_pointer(&mut self) {
        let Some(head) = self.select.drag.and_then(|position| self.end_at(position)) else { return };
        let Some(anchor) = self.select.clicked else { return };
        if self.select.ends.is_some() || key(head) != key(anchor) {
            self.select.set(anchor, head);
        }
    }

    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_by_hand();
        self.select.stop_reaching();
        // Up to the length now: what is appended later is not part of it.
        self.select.set(TextEnd::Byte(0), TextEnd::Byte(self.len));
        cx.notify();
    }

    /// A key that moves the far end of a selection there is; it waits its turn behind one not yet answered.
    pub(crate) fn extend(&mut self, what: Reach, cx: &mut Context<Self>) {
        self.selected_by_hand();
        self.act(Then::Reach(what), cx);
    }

    pub(crate) fn extend_page(&mut self, direction: i64, cx: &mut Context<Self>) {
        self.extend(Reach::Rows(direction * self.full.saturating_sub(1).max(1) as i64), cx);
    }

    /// Takes the far end to the start of the file or to its end, and the view with it.
    pub(crate) fn extend_to_edge(&mut self, end: bool, cx: &mut Context<Self>) {
        let Some((anchor, _)) = self.select.ends_or_click() else { return };
        self.selected_by_hand();
        self.select.stop_reaching();
        // As Ctrl+A: what is appended later is not part of it.
        self.select.set(anchor, TextEnd::Byte(if end { self.len } else { 0 }));
        if end {
            self.last(cx);
        } else {
            self.first(cx);
        }
    }

    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        self.act(Then::Copy, cx);
    }

    pub(super) fn read_selection(&mut self, field: Sender<String>, cx: &mut Context<Self>) {
        self.act(Then::Field(field), cx);
    }

    fn act(&mut self, then: Then, cx: &mut Context<Self>) {
        if self.select.reaching.is_some() {
            if matches!(then, Then::Copy)
                && let (Some(thread), Some(request)) = (&self.thread, self.select.held.take())
            {
                // The later Ctrl+C: the copy owed before it is given up.
                self.select.owed = None;
                thread.request(request);
            }
            self.select.waiting.push_back(then);
            return;
        }
        match then {
            Then::Reach(what) => {
                if let Some((_, head)) = self.select.ends_or_click() {
                    self.reach(head, what, cx);
                }
            }
            Then::Copy => self.request_copy(self.select.span(), CopyFor::Clipboard, cx),
            Then::Field(field) => {
                let short = |(from, to)| key(to).0.saturating_sub(key(from).0) <= FIELD_ROWS_APART;
                let span = self.select.span().filter(|&span| short(span));
                // A copy the user is waiting for is not replaced by this one.
                if !matches!(self.select.copying, Some(CopyFor::Clipboard)) {
                    self.request_copy(span, CopyFor::Field(field), cx);
                }
            }
        }
    }

    fn reach(&mut self, from: TextEnd, what: Reach, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else { return };
        let (sent, answers) = unbounded();
        let answer = Box::new(move |start, end| {
            let _ = sent.try_send((start, end));
        });
        let request = Request::Reach { from, what, answer };
        if self.select.owed.is_some() {
            self.select.held = Some(request);
        } else {
            thread.request(request);
        }
        self.select.asked += 1;
        let asked = self.select.asked;
        let anchor = self.select.ends_or_click().map(|(anchor, _)| anchor);
        self.select.reaching = Some(cx.spawn(async move |this, cx| {
            let answer = answers.recv().await.ok();
            let _ = this.update(cx, |this, cx| {
                if asked == this.select.asked {
                    this.reached(what, answer, cx);
                } else if this.select.owed == Some(asked) {
                    this.select.owed = None;
                    if let (Some(thread), Some(request)) = (&this.thread, this.select.held.take()) {
                        thread.request(request);
                    }
                    this.copy_overtaken(what, anchor, answer, cx);
                }
            });
        }));
    }

    /// The Ctrl+C that waited for ends a click has since given up: of what was asked for, else of what is marked.
    fn copy_overtaken(
        &mut self,
        what: Reach,
        anchor: Option<TextEnd>,
        answer: Option<(TextEnd, TextEnd)>,
        cx: &mut Context<Self>,
    ) {
        let asked = answer.and_then(|(start, end)| match what {
            Reach::Word | Reach::Line => ordered(start, end),
            Reach::LineStart | Reach::LineEnd | Reach::Rows(_) => ordered(anchor?, end),
        });
        self.request_copy(asked.or_else(|| self.select.span()), CopyFor::Clipboard, cx);
    }

    /// `None`: the thread dropped the question.
    fn reached(&mut self, what: Reach, answer: Option<(TextEnd, TextEnd)>, cx: &mut Context<Self>) {
        self.select.reaching = None;
        let Some((start, end)) = answer else {
            // A Ctrl+C that waited takes what is marked.
            if self.select.waiting.drain(..).any(|then| matches!(then, Then::Copy)) {
                self.request_copy(self.select.span(), CopyFor::Clipboard, cx);
            }
            return;
        };
        match what {
            Reach::Word | Reach::Line => self.select.set(start, end),
            Reach::LineStart | Reach::LineEnd | Reach::Rows(_) => {
                if let Some((anchor, _)) = self.select.ends_or_click() {
                    self.select.set(anchor, end);
                    self.show_end(end, cx);
                }
            }
        }
        cx.notify();
        while self.select.reaching.is_none()
            && let Some(then) = self.select.waiting.pop_front()
        {
            self.act(then, cx);
        }
    }

    /// Scrolls no further than it takes to show `end` among the rows that fit wholly, and its column sideways.
    fn show_end(&mut self, end: TextEnd, cx: &mut Context<Self>) {
        let TextEnd::Chars { row, chars } = end else { return };
        // A column at a cut row's end is the next row's first.
        self.across_to = Some((row, Across::Column(chars.min(editor::large::ROW_CHARS - 1) as u64)));
        if self.rows.iter().take(self.full).any(|shown| shown.bytes.start == row.byte) {
            return;
        }
        let above = if row.byte < self.top.byte { 0 } else { self.full.saturating_sub(1) as i64 };
        self.jump(Anchor::Row(row), -above, cx);
    }

    /// The clipboard is left alone without a selection, and by a file that is gone.
    fn request_copy(&mut self, span: Option<(TextEnd, TextEnd)>, goes: CopyFor, cx: &mut Context<Self>) {
        let (Some(thread), Some((from, to)), false) = (&self.thread, span, self.gone) else { return };
        if matches!(goes, CopyFor::Clipboard) {
            (self.select.owed, self.select.cut) = (None, false);
        }
        self.select.copies += 1;
        self.select.copying = Some(goes);
        let open = opening(self.path.borrow().clone(), self.wrap.clone());
        thread.request(Request::Copy { seq: self.select.copies, from, to, open });
        cx.notify();
    }

    /// Where the answer of the copy `seq` goes, when it is the one waited for, which it then no longer is.
    pub(super) fn take_copy(&mut self, seq: u64) -> Option<CopyFor> {
        if seq != self.select.copies {
            return None;
        }
        self.select.copying.take()
    }

    /// The thread's answer to the copy `seq`; `None`: the copy was dropped.
    pub(super) fn copied(&mut self, seq: u64, copied: Option<Copied>, cx: &mut Context<Self>) {
        let (Some(goes), Some(copied)) = (self.take_copy(seq), copied) else { return };
        match goes {
            CopyFor::Clipboard => {
                self.select.cut = copied.cut;
                cx.write_to_clipboard(ClipboardItem::new_string(copied.text));
                cx.notify();
            }
            CopyFor::Field(field) => {
                if !copied.cut {
                    let _ = field.try_send(copied.text);
                }
            }
        }
    }

    /// The mark painted on the row `row` in the last frame.
    #[cfg(feature = "test-support")]
    pub(super) fn drawn_mark(&self, row: usize) -> Option<DrawnMark> {
        self.select.marks.get(row).copied().flatten()
    }
}
