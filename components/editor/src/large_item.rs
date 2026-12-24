//! The large file view: the rows of the viewport, read in parts by a thread of the tab's own, with the
//! gutter of a text tab. It is shown inside the file's text tab, which keeps its place, preview state and focus.

mod bar;
mod disk;
mod find;
pub(crate) mod keys;
mod paint;
mod select;

use std::rc::Rc;

use contract::{Ports, TextPosition};
use editor::highlight::Span;
use editor::large::scroll::{self, Thumb};
use editor::large::{self, Anchor, LargeThread, Mark, Place, Reply, Request, Row, What};
use editor::text;
use gpui_kit::base::Scrollbar;
use gpui_kit::base::async_util::unbounded;
use gpui_kit::*;

use crate::documents::{LargeSetup, SharedPath};
use crate::highlighter::Picked;
use bar::Bar;
use disk::{Wrap, opening};
use find::Find;
#[cfg(feature = "test-support")]
pub use select::DrawnMark;
use select::Select;

/// What the thread is asked to bring into the middle.
#[derive(Clone, Copy)]
enum Reveal {
    /// A line (0-based) and column.
    Line(u64, u64),
    /// The match that starts at this byte.
    Match(u64),
}

/// What is to be brought into view sideways.
#[derive(Clone, Copy)]
enum Across {
    Column(u64),
    /// The current match, once its mark is here.
    Match,
}

pub struct LargeView {
    /// `None` when the thread could not be started; dropping it ends the thread.
    thread: Option<LargeThread>,
    path: SharedPath,
    wrap: Wrap,
    ports: Ports,
    gutter_digits: usize,
    /// The file's length, once the thread has it open.
    len: u64,
    /// The number of the latest request, and of the latest one answered.
    seq: u64,
    answered: u64,
    /// The view wanted: `move_by` rows from `at`, until the thread names the row it is.
    at: Anchor,
    move_by: i64,
    /// The rows of the viewport, the last one cut included, and those that fit wholly; 0 before the first draw.
    count: usize,
    full: usize,
    /// Waits until the thread has reached it.
    reveal: Option<Reveal>,
    /// To bring into view sideways, in the row starting at the place.
    across_to: Option<(Place, Across)>,
    top: Place,
    top_line: Option<u64>,
    rows: Rc<Vec<Row>>,
    spans: Vec<Vec<Span>>,
    /// The find's marks of each row; rows asked for before `marks_from` carry those of a search since replaced.
    marks: Vec<Vec<Mark>>,
    marks_from: u64,
    find: Option<Find>,
    lines: Option<u64>,
    cut_lines: bool,
    /// Nothing more can be read: the open failed or the thread is gone.
    dead: bool,
    /// The file was deleted or moved: nothing is asked of the thread, which holds no handle.
    gone: bool,
    /// A read that stopped short, said only if the look finds no new version.
    doubt: Option<std::io::ErrorKind>,
    scan_failed: bool,
    told: bool,
    /// How far the rows are scrolled sideways, and the widest row seen, which sets how far they can be.
    scroll_x: Pixels,
    widest: Pixels,
    view_width: Pixels,
    text_left: Pixels,
    /// What the wheel turned that is not yet a whole row.
    wheel: Pixels,
    select: Select,
    /// What the view is focused by, inside the tab's.
    focus: FocusHandle,
    down: Bar,
    across: Bar,
    _replies: Task<()>,
    #[cfg(feature = "test-support")]
    draws: usize,
    #[cfg(feature = "test-support")]
    drawn: LargeDrawn,
}

impl LargeView {
    pub(crate) fn new(
        path: SharedPath,
        bytes: u64,
        setup: LargeSetup,
        ports: Ports,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let (sent, replies) = unbounded();
        let LargeSetup { thread: sizes, wrap, .. } = setup;
        let target = path.borrow().clone();
        let name = crate::documents::file_name(&target);
        let open = opening(target, wrap.clone());
        let picked = crate::highlighter::pick(&name, &ports.contributions);
        let highlighter = Box::new(move || picked.map(Picked::make));
        let spawned = LargeThread::spawn(open, sizes, highlighter, move |reply| {
            let _ = sent.try_send(reply);
        });
        let replies = cx.spawn(async move |this, cx| {
            while let Ok(reply) = replies.recv().await {
                if this.update(cx, |this, cx| this.take(reply, cx)).is_err() {
                    return;
                }
            }
            // The thread is gone while the view is not.
            let _ = this.update(cx, |this, cx| {
                if this.reading() {
                    this.dead = true;
                    this.tell(std::io::ErrorKind::Other, cx);
                }
            });
        });
        let mut this = Self {
            thread: None,
            path,
            wrap,
            ports,
            gutter_digits: large::gutter_digits(bytes),
            len: bytes,
            seq: 0,
            answered: 0,
            at: Anchor::Byte(0),
            move_by: 0,
            count: 0,
            full: 0,
            reveal: None,
            across_to: None,
            top: Place { byte: 0, continuation: false },
            top_line: None,
            rows: Rc::default(),
            spans: Vec::new(),
            marks: Vec::new(),
            marks_from: 0,
            find: None,
            lines: None,
            cut_lines: false,
            dead: false,
            gone: false,
            doubt: None,
            scan_failed: false,
            told: false,
            scroll_x: px(0.),
            widest: px(0.),
            view_width: px(0.),
            text_left: px(0.),
            wheel: px(0.),
            select: Select::default(),
            focus,
            down: Bar::default(),
            across: Bar::default(),
            _replies: replies,
            #[cfg(feature = "test-support")]
            draws: 0,
            #[cfg(feature = "test-support")]
            drawn: LargeDrawn::default(),
        };
        match spawned {
            Ok(thread) => this.thread = Some(thread),
            Err(error) => {
                this.dead = true;
                this.tell(error.kind(), cx);
            }
        }
        this
    }

    /// Whether a part of the file is still being read: the rows asked for, or the lines the scan counts.
    pub(crate) fn reading(&self) -> bool {
        !self.dead && !self.gone && (self.count == 0 || self.answered != self.seq || (self.lines.is_none() && !self.scan_failed))
    }

    fn take(&mut self, reply: Reply, cx: &mut Context<Self>) {
        match reply {
            Reply::Opened { len } => self.len = len,
            Reply::Rows { seq, top, top_line, rows, spans, revealed, marks } => {
                self.answered = self.answered.max(seq);
                // Moves made since the request are counted from the place it was counted from.
                if seq == self.seq {
                    self.at = Anchor::Row(top);
                    self.move_by = 0;
                }
                if seq == self.seq
                    && let (Some(row), Some(reveal)) = (revealed, self.reveal)
                {
                    self.reveal = None;
                    let across = match reveal {
                        Reveal::Line(_, column) => Across::Column(column),
                        Reveal::Match(_) => Across::Match,
                    };
                    self.across_to = Some((row, across));
                }
                (self.top, self.top_line, self.rows, self.spans) = (top, top_line, Rc::new(rows), spans);
                contract::probe::stamp("large_rows", cx);
                self.marks = if seq < self.marks_from { Vec::new() } else { marks };
                self.take_match_ends(seq);
                cx.notify();
            }
            // Only the end of the scan changes what is drawn.
            Reply::Scanned { lines, cut_lines, .. } => {
                if lines.is_some() {
                    (self.lines, self.cut_lines) = (lines, cut_lines);
                    cx.notify();
                }
            }
            Reply::Looked(looked) => self.looked(looked, cx),
            Reply::Copied { seq, copied } => self.copied(seq, copied, cx),
            Reply::Found { seq, found } => self.found(seq, found, cx),
            Reply::Failed(what, kind) => {
                match what {
                    What::Open => self.dead = true,
                    What::Scan => self.scan_failed = true,
                    What::Rows(seq) if seq == self.seq => self.give_up(),
                    // A `Reveal` may wait long for the scan: nothing else would say that the rows under it fail.
                    What::Rows(_) if self.reveal.is_some() => {}
                    // The newer request is answered by itself, maybe by a version of the file this one does not fit.
                    What::Rows(_) => return,
                    // A copy replaced or dropped meanwhile says nothing.
                    What::Copy(seq) if self.take_copy(seq).is_none() => return,
                    What::Copy(_) => {}
                    What::Find(seq) if !self.searching(seq) => return,
                    What::Find(_) => self.search_failed(),
                }
                if kind == std::io::ErrorKind::UnexpectedEof && what != What::Open {
                    self.doubt(kind);
                    cx.notify();
                } else {
                    self.tell(kind, cx);
                }
            }
        }
    }

    /// The rows of the latest request will not come: what is shown is what the next move starts from.
    fn give_up(&mut self) {
        self.drop_old_marks();
        self.answered = self.seq;
        self.at = Anchor::Row(self.top);
        self.move_by = 0;
        self.reveal = None;
    }

    /// Says once that the file cannot be read; the rows shown stay.
    fn tell(&mut self, kind: std::io::ErrorKind, cx: &mut Context<Self>) {
        if !self.told {
            self.told = true;
            let shown = self.path.borrow().display().to_string();
            crate::post(&self.ports, text::read_failed(&shown, kind), cx);
        }
        cx.notify();
    }

    fn want(&mut self, count: usize, full: usize) {
        if (count, full) == (self.count, self.full) {
            return;
        }
        (self.count, self.full) = (count, full);
        self.request_rows();
        self.request_reveal();
    }

    fn request_rows(&mut self) {
        let Some(thread) = &self.thread else { return };
        if self.count == 0 {
            return;
        }
        self.seq += 1;
        let (seq, at, move_by, count, full) = (self.seq, self.at, self.move_by, self.count, self.full);
        thread.request(Request::Rows { seq, at, move_by, count, full });
    }

    fn request_reveal(&mut self) {
        let (Some(thread), Some(reveal)) = (&self.thread, self.reveal) else { return };
        if self.count == 0 {
            return;
        }
        self.seq += 1;
        let (seq, count, full) = (self.seq, self.count, self.full);
        thread.request(match reveal {
            Reveal::Line(line, column) => Request::Reveal { seq, line, column, count, full },
            Reveal::Match(byte) => Request::RevealByte { seq, byte, count, full },
        });
    }

    /// Brings the line of `at` into the middle, unless it is on screen, and its column into view.
    pub(crate) fn reveal(&mut self, at: TextPosition, cx: &mut Context<Self>) {
        if self.gone {
            return;
        }
        let line = u64::from(at.line.max(1)) - 1;
        let column = u64::from(at.column.max(1)) - 1;
        let shown = self.rows.iter().take(self.full).find(|row| row.line == Some(line));
        if let Some(row) = shown {
            self.across_to = Some((Place { byte: row.bytes.start, continuation: false }, Across::Column(column)));
            if self.reveal.take().is_some() {
                self.request_rows();
            }
        } else {
            self.reveal = Some(Reveal::Line(line, column));
            self.request_reveal();
        }
        self.moved_by_hand();
        cx.notify();
    }

    pub(crate) fn scroll(&mut self, rows: i64, cx: &mut Context<Self>) {
        if self.gone {
            return;
        }
        self.reveal = None;
        self.moved_by_hand();
        self.move_by = self.move_by.saturating_add(rows);
        self.request_rows();
        cx.notify();
    }

    /// A viewport less a row, down for 1 and up for -1.
    pub(crate) fn page(&mut self, direction: i64, cx: &mut Context<Self>) {
        self.scroll(direction * self.full.saturating_sub(1).max(1) as i64, cx);
    }

    fn jump(&mut self, to: Anchor, move_by: i64, cx: &mut Context<Self>) {
        if self.gone {
            return;
        }
        self.reveal = None;
        self.moved_by_hand();
        (self.at, self.move_by) = (to, move_by);
        self.request_rows();
        cx.notify();
    }

    pub(crate) fn first(&mut self, cx: &mut Context<Self>) {
        self.scroll_x = px(0.);
        self.jump(Anchor::Byte(0), 0, cx);
    }

    pub(crate) fn last(&mut self, cx: &mut Context<Self>) {
        self.scroll_x = px(0.);
        self.jump(Anchor::End, 0, cx);
    }

    fn turn_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let line_height = px(theme::EDITOR_LINE_HEIGHT);
        let delta = event.delta.pixel_delta(line_height);
        if delta.x != px(0.) {
            self.scroll_x = (self.scroll_x - delta.x).clamp(px(0.), self.max_scroll_x());
            cx.notify();
        }
        self.turn_down(-delta.y, cx);
    }

    /// Scrolls by the whole rows in what has been turned down so far; the rest waits.
    fn turn_down(&mut self, by: Pixels, cx: &mut Context<Self>) {
        let line_height = px(theme::EDITOR_LINE_HEIGHT);
        self.wheel += by;
        let rows = (self.wheel / line_height).trunc();
        if rows != 0. {
            self.wheel -= line_height * rows;
            self.scroll(rows as i64, cx);
        }
    }

    /// The line count the scroll bar goes by: none until it is known, and none when the rows outnumber the lines.
    fn bar_lines(&self) -> Option<u64> {
        self.lines.filter(|_| !self.cut_lines)
    }

    fn thumb_now(&self) -> Thumb {
        match (self.bar_lines(), self.top_line) {
            (Some(lines), Some(line)) => scroll::thumb_by_lines(line, self.full as u64, lines),
            _ => {
                let shown = self.rows.last().map_or(0, |row| row.bytes.end.saturating_sub(self.top.byte));
                scroll::thumb_by_bytes(self.top.byte, shown, self.len)
            }
        }
    }

    /// Called before each frame: takes what was dragged and puts the view's place into the sliders.
    fn set_sliders(&mut self, area: Bounds<Pixels>, cx: &mut Context<Self>) {
        let thumb = self.thumb_now();
        if let Some(position) = self.down.dragged_down() {
            self.jump(scroll::drag_to(position, thumb.size, self.len, self.bar_lines()), 0, cx);
        }
        if let Some(x) = self.across.dragged_across() {
            self.scroll_x = x.clamp(px(0.), self.max_scroll_x());
            cx.notify();
        }
        self.down.show_down(area, thumb);
        let text = Bounds::from_corners(point(area.left() + self.text_left, area.top()), area.bottom_right());
        self.across.show_across(text, self.scroll_x, self.max_scroll_x());
    }
}

impl Render for LargeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "test-support")]
        {
            self.draws += 1;
        }
        release_off_screen(window, cx);
        let (view, painted) = (cx.entity(), cx.entity());
        let measure = move |area: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let height = f32::from(area.size.height) / theme::EDITOR_LINE_HEIGHT;
            view.update(cx, |view, cx| {
                view.want(height.ceil() as usize, (height.floor() as usize).max(1));
                view.set_sliders(area, cx);
            });
        };
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            follow_drag(&painted, window);
            painted.update(cx, |view, cx| view.paint(area, window, cx));
        };
        let slider = |bar: Scrollbar| bar.viewport_from_layout().styles(theme::slider_styles);
        div()
            .relative()
            .size_full()
            .on_scroll(cx.listener(|view, event, _, cx| view.turn_wheel(event, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|view, event, _, cx| view.press(event, cx)))
            .child(canvas(measure, paint).size_full())
            // The I-beam is over the text alone, under the sliders.
            .child(div().absolute().top_0().bottom_0().right_0().left(self.text_left).cursor_text())
            .child(div().absolute().inset_0().child(slider(Scrollbar::vertical(&self.down))))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .left(self.text_left)
                    .child(slider(Scrollbar::horizontal(&self.across))),
            )
    }
}

/// Ends a drag with the last frame that draws the view: the release of one whose tab a key switched away from is not
/// heard, and the scrolling would go on.
fn release_off_screen(window: &mut Window, cx: &mut Context<LargeView>) {
    let view = cx.weak_entity();
    window.use_keyed_state(("large-on-screen", cx.entity_id()), cx, move |_, cx| {
        let gone = move |_: &mut OnScreen, cx: &mut App| {
            let _ = view.update(cx, |view, _| view.release());
        };
        cx.on_release(gone).detach();
        OnScreen
    });
}

/// Kept for as long as the view is drawn in every frame.
struct OnScreen;

/// A drag goes on outside the view: the window's own events carry it.
fn follow_drag(view: &Entity<LargeView>, window: &mut Window) {
    let (moved, released) = (view.clone(), view.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase.bubble() {
            moved.update(cx, |view, cx| view.drag(event, cx));
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() && event.button == MouseButton::Left {
            released.update(cx, |view, _| view.release());
        }
    });
}

/// What the last paint drew, for the behaviour tests.
#[cfg(feature = "test-support")]
#[derive(Clone, Default)]
pub struct LargeDrawn {
    pub rows: Vec<DrawnRow>,
    /// The right edge of the line numbers.
    pub gutter_right: Pixels,
    pub text_x: Pixels,
    pub font_size: Pixels,
    pub number_color: Hsla,
    pub area: Bounds<Pixels>,
    pub scroll_x: Pixels,
}

#[cfg(feature = "test-support")]
#[derive(Clone)]
pub struct DrawnRow {
    pub number: Option<u64>,
    pub text: String,
    pub bounds: Bounds<Pixels>,
    pub width: Pixels,
    pub colors: Vec<(String, Hsla)>,
    pub selection: Option<DrawnMark>,
    /// The find's marks painted on the row, left to right; the colour tells the current match from the others.
    pub marks: Vec<DrawnMark>,
}

#[cfg(feature = "test-support")]
impl LargeView {
    pub fn drawn(&self) -> LargeDrawn {
        self.drawn.clone()
    }

    pub fn lines(&self) -> Option<u64> {
        self.lines
    }

    pub fn show_from(&mut self, top: u64, cx: &mut Context<Self>) {
        self.jump(Anchor::Byte(top), 0, cx);
    }

    pub fn top(&self) -> u64 {
        self.top.byte
    }

    pub fn thumb(&self) -> Thumb {
        self.thumb_now()
    }

    pub fn draws(&self) -> usize {
        self.draws
    }
}
