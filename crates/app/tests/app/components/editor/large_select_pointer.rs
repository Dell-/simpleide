//! The selection of the large view by the pointer, and its marks in the last frame.

use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, point, px};

use super::large::{BLOCK, CAP, Release, folder_with, large_setup, numbered_lines, size_limit};
use super::large_select::{KEPT, clipboard, keep_clipboard, large_tab, mark_colors};
use super::large_support::{NOTCH_DOWN, SMALL_BLOCK};
use super::*;

/// Three rows with a tab, a word and a letter of two bytes, then enough lines to scroll.
fn sample() -> String {
    "alpha beta_2.gamma\n\tab\tcd\nhéllo wörld\nlast line\n".to_string() + &numbered_lines(200)
}

/// The longest held drag here takes 116.
const TURNS: usize = 1_000;

impl Fixture {
    /// The width of a character: the font has one.
    pub(super) fn char_width(&self, cx: &mut TestAppContext) -> f32 {
        let row = self.large_drawn(cx).rows.into_iter().find(|row| row.text.is_ascii() && !row.text.contains('\t'));
        let row = row.expect("a plain row");
        f32::from(row.width) / row.text.len() as f32
    }

    /// Where the pointer selects from or to column `column` (tabs filled) of the drawn row `row`.
    pub(super) fn column_at(&self, row: usize, column: usize, cx: &mut TestAppContext) -> (Pixels, Pixels) {
        self.frame(cx);
        let (drawn, advance) = (self.large_drawn(cx), self.char_width(cx));
        let x = drawn.text_x - drawn.scroll_x + px((column as f32 + 0.2) * advance);
        (x, drawn.rows[row].bounds.center().y)
    }

    /// The marks drawn: the row's place in the view, and the columns the mark runs from and to.
    fn marks(&self, cx: &mut TestAppContext) -> Vec<(usize, i64, i64)> {
        self.frame(cx);
        let (drawn, advance) = (self.large_drawn(cx), self.char_width(cx));
        let column = |x: Pixels| {
            let column = f32::from(x - drawn.text_x + drawn.scroll_x) / advance;
            assert!((column - column.round()).abs() < 0.1, "a mark inside a character: column {column}");
            column.round() as i64
        };
        let marks = drawn.rows.iter().enumerate().filter_map(|(index, row)| {
            let mark = row.selection?;
            assert_eq!(mark.bounds.origin.y, row.bounds.origin.y, "row {index}");
            assert_eq!(mark.bounds.size.height, row.bounds.size.height, "row {index}");
            Some((index, column(mark.bounds.left()), column(mark.bounds.right())))
        });
        marks.collect()
    }

    /// The press number `count` of a series of clicks.
    fn press_count(&self, (x, y): (Pixels, Pixels), count: usize, modifiers: Modifiers, cx: &mut TestAppContext) {
        let position = point(x, y);
        let mut window = self.window_context(cx);
        window.simulate_mouse_move(position, None, modifiers);
        self.frame(cx);
        let button = MouseButton::Left;
        window.simulate_event(MouseDownEvent { button, position, modifiers, click_count: count, first_mouse: false });
        window.simulate_event(MouseUpEvent { button, position, modifiers, click_count: count });
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Drags from `from` to the height `y` outside the view and keeps the button down, the pointer moving a little, until
    /// the top row's byte is as `done` says.
    fn drag_past(
        &self,
        from: (Pixels, Pixels),
        y: Pixels,
        what: &str,
        cx: &mut TestAppContext,
        done: impl Fn(u64) -> bool,
    ) {
        let mut window = self.window_context(cx);
        let start = point(from.0, from.1);
        window.simulate_mouse_move(start, None, Modifiers::default());
        self.frame(cx);
        window.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        let mut side = px(0.);
        self.wait_within(CAP, what, cx, |app, cx| {
            side = px(1.) - side;
            window.simulate_mouse_move(point(from.0 + side, y), Some(MouseButton::Left), Modifiers::default());
            cx.executor().advance_clock(Duration::from_millis(100));
            done(app.large_top(cx))
        });
        window.simulate_mouse_up(point(from.0 + side, y), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    pub(super) fn click_times(&self, at: (Pixels, Pixels), times: usize, cx: &mut TestAppContext) {
        for count in 1..=times {
            self.press_count(at, count, Modifiers::default(), cx);
        }
    }
}

// Breaks (bug): tab columns off by the expansion; a column taken for a byte; a drag backwards that selects nothing; a
// selected line end not drawn, or drawn otherwise than the text tab draws it; the focused colour kept without the keys.
#[gpui_kit::test]
fn a_drag_selects_by_character_and_marks_it_as_a_text_tab_does(cx: &mut TestAppContext) {
    let (_guard, app, _) = large_tab(cx, "p.log", &sample(), BLOCK);
    // A selected line end takes one column more than the line's text.
    let marks = [(0, 6, 19), (1, 0, 11), (2, 0, 5)];
    for (from, to) in [((0, 6), (2, 5)), ((2, 5), (0, 6))] {
        app.drag(app.column_at(from.0, from.1, cx), app.column_at(to.0, to.1, cx), cx);
        assert_eq!(app.marks(cx), marks, "from {from:?}");
        assert_eq!(app.copied_text(cx), "beta_2.gamma\n\tab\tcd\nhéllo", "from {from:?}");
    }
    // "    ab  cd": from before the a to before the d.
    app.drag(app.column_at(1, 4, cx), app.column_at(1, 9, cx), cx);
    assert_eq!(app.marks(cx), [(1, 4, 9)]);
    assert_eq!(app.copied_text(cx), "ab\tc");

    let (focused, unfocused) = mark_colors();
    assert_eq!(app.large_drawn(cx).rows[1].selection.map(|mark| mark.color), Some(focused));
    app.tree_row(0, cx);
    app.frame(cx);
    assert_eq!(app.large_drawn(cx).rows[1].selection.map(|mark| mark.color), Some(unfocused));
}

// Breaks (bug): a double or triple click that selects otherwise than a text tab; a Shift+click that moves the near end;
// a click that keeps the old selection; a copy with no selection that empties the clipboard.
#[gpui_kit::test]
fn clicks_select_the_word_and_the_line_and_move_the_far_end(cx: &mut TestAppContext) {
    let (_guard, app, _) = large_tab(cx, "p.log", &sample(), BLOCK);
    app.click_times(app.column_at(0, 8, cx), 2, cx);
    app.wait_within(CAP, "the word", cx, |app, cx| app.marks(cx) == [(0, 6, 12)]);
    assert_eq!(app.copied_text(cx), "beta_2");
    app.click_times(app.column_at(0, 8, cx), 3, cx);
    app.wait_within(CAP, "the line without its end", cx, |app, cx| app.marks(cx) == [(0, 0, 18)]);
    assert_eq!(app.copied_text(cx), "alpha beta_2.gamma");

    app.click_times(app.column_at(0, 2, cx), 1, cx);
    assert_eq!(app.marks(cx), [], "a click clears");
    app.press_count(app.column_at(3, 4, cx), 1, Modifiers::shift(), cx);
    assert_eq!(app.copied_text(cx), "pha beta_2.gamma\n\tab\tcd\nhéllo wörld\nlast");
    app.press_count(app.column_at(0, 0, cx), 1, Modifiers::shift(), cx);
    assert_eq!(app.copied_text(cx), "al", "the near end stays");

    app.click_times(app.column_at(2, 1, cx), 1, cx);
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    app.round_trips(cx);
    assert_eq!((clipboard(cx).as_str(), app.marks(cx)), (KEPT, vec![]));
}

// Breaks (bug): a selection held by the rows of the view, lost or moved on a scroll; one that waits for the scan.
#[gpui_kit::test]
fn a_selection_survives_scrolling_and_does_not_wait_for_the_scan(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    let held = 8 * SMALL_BLOCK as u64;
    probe.hold(held, 0);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().contains(&held));
    keep_clipboard(cx);
    app.drag(app.column_at(1, 2, cx), app.column_at(3, 4, cx), cx);
    app.view_key("ctrl-c", cx);
    // The scan goes on by a few blocks and waits again.
    probe.hold(held + 4 * SMALL_BLOCK as u64, 0);
    probe.release(held);
    app.wait_within(CAP, "the copy", cx, |_, cx| clipboard(cx) != KEPT);
    assert_eq!(clipboard(cx), "ne 0002\nline 0003\nline");
    assert_eq!(app.large_lines(cx), None, "the scan still runs");
    probe.release_all();
    app.wait_for_scan(cx);

    let marks = app.marks(cx);
    assert_eq!(marks, [(1, 2, 10), (2, 0, 10), (3, 0, 4)]);
    app.wheel(NOTCH_DOWN, cx);
    app.wheel(NOTCH_DOWN, cx);
    app.wait_within(CAP, "the scroll", cx, |app, cx| app.large_drawn(cx).rows[0].number == Some(7));
    assert_eq!(app.marks(cx), [], "scrolled past");
    assert_eq!(app.copied_text(cx), "ne 0002\nline 0003\nline");
    app.wheel((0., 6.), cx);
    app.wait_for_first(1, cx);
    assert_eq!(app.marks(cx), marks);
}

// Breaks (bug): the columns of a continuation row counted from the row's or the view's start after a sideways scroll; a
// line end put between the rows of one line; a word cut at the row's edge.
#[gpui_kit::test]
fn a_line_cut_into_rows_is_selected_across_them_as_one_line(cx: &mut TestAppContext) {
    // The second row starts at character 4,096.
    let words = "a ".repeat(2_045) + "wordacross a b";
    let digits = "0123456789".repeat(600);
    let (_guard, app, _) = large_tab(cx, "p.log", &format!("{words}\n{digits}\n"), BLOCK);
    app.click_times(app.column_at(1, 1, cx), 2, cx);
    assert_eq!(app.copied_text(cx), "wordacross");

    app.wheel((-30., 0.), cx);
    let drawn = app.large_drawn(cx);
    assert!(drawn.scroll_x > px(0.), "scrolled sideways");
    let first = (f32::from(drawn.scroll_x) / app.char_width(cx)).ceil() as usize + 3;
    assert_eq!(drawn.rows[3].text.len(), 6_000 - 4_096);
    app.drag(app.column_at(3, first, cx), app.column_at(3, first + 5, cx), cx);
    assert_eq!(app.marks(cx), [(3, first as i64, first as i64 + 5)]);
    assert_eq!(app.copied_text(cx), digits[4_096 + first..4_096 + first + 5]);

    app.drag(app.column_at(2, first, cx), app.column_at(3, first + 5, cx), cx);
    assert_eq!(app.marks(cx), [(2, first as i64, 4_096), (3, 0, first as i64 + 5)], "no line end at the cut");
    assert_eq!(app.copied_text(cx), digits[first..4_096 + first + 5]);
}

// Breaks (bug): a selection that stops at the view's edge.
#[gpui_kit::test]
fn a_drag_past_the_top_or_the_bottom_scrolls(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, app, _) = large_tab(cx, "big.log", &text, SMALL_BLOCK);
    let full = app.full(cx);
    let bottom = app.large_drawn(cx).area.bottom();
    let from = app.column_at(2, 2, cx);
    app.drag_past(from, bottom + px(60.), "the scroll down", cx, |top| top >= 100);
    let copied = app.copied_text(cx);
    assert!(copied.starts_with("ne 0003\n"), "{copied:?}");
    assert!(copied.contains(&format!("line {:04}\n", full + 5)), "{} bytes", copied.len());

    let top = app.large_top(cx);
    let above = app.large_drawn(cx).area.top() - px(20.);
    let number = app.large_drawn(cx).rows[2].number.expect("numbered");
    let from = app.column_at(2, 4, cx);
    app.drag_past(from, above, "the scroll up", cx, |now| now + 50 <= top);
    let copied = app.copied_text(cx);
    assert!(copied.ends_with(&format!("line {:04}\nline", number - 1)), "{} bytes", copied.len());
    assert!(copied.lines().count() > 5, "{copied:?}");
}

impl Fixture {
    /// Presses at `from`, moves once to `to` and leaves the button down.
    fn drag_to_and_hold(&self, from: (Pixels, Pixels), to: (Pixels, Pixels), cx: &mut TestAppContext) {
        let mut window = self.window_context(cx);
        let (from, to) = (point(from.0, from.1), point(to.0, to.1));
        window.simulate_mouse_move(from, None, Modifiers::default());
        self.frame(cx);
        window.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        window.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        cx.run_until_parked();
        self.frame(cx);
    }

    fn let_go(&self, (x, y): (Pixels, Pixels), cx: &mut TestAppContext) {
        self.window_context(cx).simulate_mouse_up(point(x, y), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    /// Lets the time pass with no event, until `done`. Bounded by the turns of the drag's timer, not by the clock on the
    /// wall: on a busy machine a turn takes longer, and as many are needed.
    fn wait_holding(&self, what: &str, cx: &mut TestAppContext, done: impl Fn(&Self, &mut TestAppContext) -> bool) {
        for _ in 0..TURNS {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
            self.frame(cx);
            if done(self, cx) {
                return;
            }
            // The rows come from the tab's thread.
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("{what}: not after {TURNS} turns of the timer");
    }

    /// The top row stays where it is put: nothing scrolls by itself.
    fn assert_scroll_stopped(&self, what: &str, cx: &mut TestAppContext) {
        self.view_key("ctrl-home", cx);
        self.wait_for_top(0, cx);
        for _ in 0..10 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
        }
        // Rows asked for are answered before the copy.
        self.copied_text(cx);
        assert_eq!(self.large_top(cx), 0, "{what}");
    }
}

// Breaks (bug): a drag that scrolls only while the mouse moves, or goes on scrolling after it ends.
#[gpui_kit::test]
fn a_drag_held_still_past_the_edge_goes_on_scrolling(cx: &mut TestAppContext) {
    let (_guard, app, _) = large_tab(cx, "big.log", &numbered_lines(2_000), SMALL_BLOCK);
    let full = app.full(cx) as usize;
    let area = app.large_drawn(cx).area;
    let from = app.column_at(2, 2, cx);
    let past = (from.0, area.bottom() + px(20.));
    app.drag_to_and_hold(from, past, cx);
    app.wait_holding("the scroll down", cx, |app, cx| app.large_top(cx) >= 1_000);
    app.let_go(past, cx);
    let copied = app.copied_text(cx);
    assert!(copied.starts_with("ne 0003\n") && copied.lines().count() > full + 50, "{} bytes", copied.len());
    app.assert_scroll_stopped("after the release", cx);

    let inside = app.column_at(3, 2, cx);
    app.drag_to_and_hold(app.column_at(2, 2, cx), past, cx);
    app.wait_holding("the scroll down again", cx, |app, cx| app.large_top(cx) >= 300);
    app.window_context(cx).simulate_mouse_move(
        point(inside.0, inside.1),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    cx.run_until_parked();
    app.assert_scroll_stopped("with the pointer back inside", cx);
    app.let_go(inside, cx);
}

// Breaks (bug): a tab switched by a key during a drag, so that no release reaches the view, which scrolls on unseen.
#[gpui_kit::test]
fn a_drag_ends_when_its_tab_leaves_the_screen(cx: &mut TestAppContext) {
    let (guard, app, _) = large_tab(cx, "big.log", &numbered_lines(2_000), SMALL_BLOCK);
    std::fs::write(guard.path().join("a.txt"), "a\n").unwrap();
    let view = app.large(cx).expect("a large view");
    let from = app.column_at(2, 2, cx);
    let past = (from.0, app.large_drawn(cx).area.bottom() + px(20.));
    app.drag_to_and_hold(from, past, cx);
    app.wait_holding("the scroll down", cx, |app, cx| app.large_top(cx) >= 300);
    app.open_kept(&guard.path().join("a.txt"), cx);
    app.wait_for_editor_text("a\n", cx);
    let turns = |cx: &mut TestAppContext| {
        for _ in 0..20 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
            app.frame(cx);
            std::thread::sleep(Duration::from_millis(1));
        }
        cx.update(|cx| view.read(cx).top())
    };
    let top = turns(cx);
    assert_eq!(turns(cx), top, "the hidden view goes on scrolling");
}

// Breaks (bug): the hidden part of a long row out of a drag's reach.
#[gpui_kit::test]
fn a_drag_past_the_right_or_the_left_edge_scrolls_sideways(cx: &mut TestAppContext) {
    let digits = "0123456789".repeat(100);
    let (_guard, app, _) = large_tab(cx, "p.log", &format!("{digits}\n{}", numbered_lines(50)), BLOCK);
    let from = app.column_at(0, 2, cx);
    let right = (app.large_drawn(cx).area.right() + px(200.), from.1);
    app.drag_to_and_hold(from, right, cx);
    app.wait_holding("the row's end", cx, |app, cx| {
        let drawn = app.large_drawn(cx);
        drawn.text_x - drawn.scroll_x + drawn.rows[0].width <= drawn.area.right()
    });
    app.let_go(right, cx);
    assert_eq!(app.copied_text(cx), digits[2..]);

    let from = app.column_at(0, 999, cx);
    let left = (app.large_drawn(cx).text_x - px(200.), from.1);
    app.drag_to_and_hold(from, left, cx);
    app.wait_holding("the row's start", cx, |app, cx| app.large_drawn(cx).scroll_x == px(0.));
    app.let_go(left, cx);
    assert_eq!(app.copied_text(cx), digits[..999]);
}

// Breaks (bug): a view that waits for the whole of a long line before it shows anything else.
#[gpui_kit::test]
fn a_triple_click_on_a_line_of_many_blocks_answers_rows_before_it_ends(cx: &mut TestAppContext) {
    let long = "0123456789".repeat(104_858);
    let text = format!("{long}\n{}", numbered_lines(200));
    let (_guard, app, probe) = large_tab(cx, "big.log", &text, BLOCK);
    let _release = Release(probe.clone());
    let held = 8 * BLOCK as u64;
    let before = probe.reads().len();
    probe.hold(held, 0);
    app.click_times(app.column_at(0, 3, cx), 3, cx);
    app.wait_within(CAP, "the line's end being looked for", cx, |_, _| probe.reads()[before..].contains(&held));
    app.view_key("ctrl-end", cx);
    probe.hold(held + 2 * BLOCK as u64, 0);
    probe.release(held);
    app.wait_for_row("the end of the file", cx, |row| row.text == "line 0200");
    probe.release_all();
    app.view_key("ctrl-home", cx);
    app.wait_for_top(0, cx);
    let copied = app.copied_text(cx);
    assert!(copied == long, "{} bytes, expected {}", copied.len(), long.len());
}
