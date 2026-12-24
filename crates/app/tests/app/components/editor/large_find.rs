//! The find bar of the large view: its marks, its count, its keys and the close.

use std::time::Instant;

use editor_component::test_support::LargeSetup;
use gpui_kit::{BorrowAppContext as _, ClipboardItem, Hsla, Keystroke, Pixels, px, rgb, rgba};

use super::large::{BLOCK, CAP, Probe, Release, folder_with, large_setup, numbered_lines, size_limit};
use super::large_select::mark_colors;
use super::large_support::{SMALL_BLOCK, step};
use super::*;

mod changes;
mod long_rows;
mod place;

/// A drawn find mark: the line's number, its first and end column, and whether it has the current match's colour.
type Marked = (u64, i64, i64, bool);

/// `count` lines of ten bytes, so that line n starts at byte 10 (n - 1); a line of `words` holds that word, padded.
fn ten_byte_lines(count: usize, words: &[(usize, &str)]) -> String {
    let line = |n| match words.iter().find(|(at, _)| *at == n) {
        Some((_, word)) => format!("{word:<9}\n"),
        None => format!("line {n:04}\n"),
    };
    (1..=count).map(line).collect()
}

/// The large tab of `text` with its rows drawn, keeping at most `cap` places of a search.
fn large_tab(
    cx: &mut TestAppContext,
    text: &str,
    block: usize,
    cap: Option<usize>,
) -> (tempfile::TempDir, Fixture, std::sync::Arc<Probe>) {
    let (guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), block);
    if let Some(cap) = cap {
        cx.update(|cx| cx.update_global::<LargeSetup, _>(|setup, _| setup.thread.find_cap = cap));
    }
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    (guard, app, probe)
}

impl Fixture {
    /// Ctrl+F: the bar is there at once.
    fn open_bar(&self, cx: &mut TestAppContext) {
        self.type_key("ctrl-f", None, cx);
        assert!(self.shows("find-bar", cx), "Ctrl+F opens the bar in the large view");
    }

    /// The count, or the message in its place; empty without a bar.
    fn bar_status(&self, cx: &mut TestAppContext) -> String {
        self.text_view(cx, |view, cx| view.find_status(cx)).flatten().map(|words| words.text).unwrap_or_default()
    }

    fn wait_for_status(&self, expected: &str, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("the status {expected:?}"), cx, |app, cx| app.bar_status(cx) == expected);
    }

    /// The find marks of the last frame, each on its row's height.
    fn found_marks(&self, cx: &mut TestAppContext) -> Vec<Marked> {
        let (drawn, advance) = (self.large_drawn(cx), self.char_width(cx));
        let column = |x: Pixels| (f32::from(x - drawn.text_x + drawn.scroll_x) / advance).round() as i64;
        let (current, other): (Hsla, Hsla) = (rgb(theme::FIND_MATCH).into(), rgba(theme::FIND_OTHER).into());
        let mut marks = Vec::new();
        for row in &drawn.rows {
            for mark in &row.marks {
                assert!(mark.color == current || mark.color == other, "a mark of another colour: {:?}", mark.color);
                assert_eq!(mark.bounds.origin.y, row.bounds.origin.y, "line {:?}", row.number);
                assert_eq!(mark.bounds.size.height, row.bounds.size.height, "line {:?}", row.number);
                let number = row.number.expect("a numbered row");
                let (left, right) = (column(mark.bounds.left()), column(mark.bounds.right()));
                marks.push((number, left, right, mark.color == current));
            }
        }
        marks
    }

    fn wait_for_found_marks(&self, expected: &[Marked], cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("the marks {expected:?}"), cx, |app, cx| app.found_marks(cx) == expected);
    }

    /// The current match's mark is wholly inside the text's part of the view.
    fn current_on_screen(&self, cx: &mut TestAppContext) -> bool {
        let drawn = self.large_drawn(cx);
        let current: Hsla = rgb(theme::FIND_MATCH).into();
        drawn.rows.iter().flat_map(|row| &row.marks).any(|mark| {
            mark.color == current
                && mark.bounds.left() >= drawn.text_x - px(1.)
                && mark.bounds.right() <= drawn.area.right()
                && mark.bounds.top() >= drawn.area.top()
                && mark.bounds.bottom() <= drawn.area.bottom()
        })
    }

    /// The status, and the current match on the screen on line `line`.
    fn wait_for_current(&self, status: &str, line: u64, cx: &mut TestAppContext) {
        self.wait_for_status(status, cx);
        self.wait_within(CAP, &format!("the current match on line {line}"), cx, |app, cx| {
            app.current_on_screen(cx) && app.found_marks(cx).iter().any(|mark| mark.0 == line && mark.3)
        });
    }

    /// Shows the rows from the row start `byte`; the keys stay where they are.
    fn show_row_at(&self, byte: u64, cx: &mut TestAppContext) {
        let view = self.large(cx).expect("a large view");
        cx.update(|cx| view.update(cx, |view, cx| view.show_from(byte, cx)));
        self.wait_for_top(byte, cx);
    }

    /// Two places shown one after the other: the thread has had its turns for what was asked before.
    fn show_away_and_back(&self, away: u64, cx: &mut TestAppContext) {
        self.show_row_at(away, cx);
        self.show_row_at(0, cx);
    }

    /// The view has had the thread's answers to all it asked before this.
    fn wait_for_reads(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        self.wait_within(CAP, "nothing left to read", cx, |app, cx| !app.shows("large-loading", cx));
    }

    /// Waits for the field to hold `expected`.
    fn wait_for_field(&self, expected: &str, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("{expected:?} in the field"), cx, |app, cx| app.field(cx) == expected);
    }
}

// Breaks (bug): no marks past the places kept, or marks taken from them; a number shown for a place that has none; the
// current match's colour left behind by a step; marks that stay where the view was.
#[gpui_kit::test]
fn the_marks_are_those_of_the_rows_shown_also_past_the_places_kept(cx: &mut TestAppContext) {
    let needles = [2, 4, 6, 8, 10, 500].map(|line| (line, "needle"));
    let (_guard, app, _) = large_tab(cx, &ten_byte_lines(1_000, &needles), SMALL_BLOCK, Some(3));
    app.open_bar(cx);
    app.paste("needle", cx);
    let marks_with = |current: u64| [2, 4, 6, 8, 10].map(|line| (line, 0, 6, line == current));
    for (status, line) in [("1/6", 2), ("2/6", 4), ("3/6", 6), ("6", 8), ("6", 10)] {
        if line != 2 {
            app.type_key("enter", None, cx);
        }
        app.wait_for_status(status, cx);
        app.wait_for_found_marks(&marks_with(line), cx);
    }
    app.type_key("enter", None, cx);
    app.wait_for_current("6", 500, cx);
    assert_eq!(app.found_marks(cx), [(500, 0, 6, true)]);
    app.type_key("enter", None, cx);
    app.wait_for_current("1/6", 2, cx);
    app.wait_for_found_marks(&marks_with(2), cx);
}

// Breaks (bug): a count without "+" while the file is read, so that it claims the end; "0/0" before the end is reached;
// rows that do not move while the search reads.
#[gpui_kit::test]
fn the_count_has_a_plus_while_the_file_is_read_and_the_rows_scroll(cx: &mut TestAppContext) {
    let words = [(2, "needle"), (3, "needle"), (5, "needle"), (2_500, "needle"), (2_600, "needle"), (2_900, "zebra")];
    let (_guard, app, probe) = large_tab(cx, &ten_byte_lines(3_000, &words), SMALL_BLOCK, None);
    let _release = Release(probe.clone());
    let held = 10 * SMALL_BLOCK as u64;
    app.open_bar(cx);
    probe.hold(held, 0);
    app.paste("needle", cx);
    app.wait_for_status("1/3+", cx);

    let view = app.large(cx).unwrap();
    cx.update(|cx| view.update(cx, |view, cx| view.show_from(300, cx)));
    let next = held + SMALL_BLOCK as u64;
    step(&probe, held);
    app.wait_for_first(31, cx);
    app.wait_within(CAP, "the search's next read", cx, |_, _| probe.reads().contains(&next));
    assert_eq!(app.bar_status(cx), "1/3+");
    probe.release_all();
    app.wait_for_status("1/5", cx);

    // A search from the file's top, so that nothing is found before the held block.
    app.show_row_at(0, cx);
    probe.hold(held, 0);
    app.refill("zebra", cx);
    app.wait_for_status("0+", cx);
    probe.release_all();
    app.wait_for_status("1/1", cx);
    app.refill("haddock", cx);
    app.wait_for_status("0/0", cx);
    let words = app.text_view(cx, |view, cx| view.find_status(cx)).flatten().expect("the bar's status");
    assert!(words.muted, "{words:?}");
}

// Breaks (bug): a view that waits for the count or the line scan before it moves to the match; a match left out of view
// to the side or at the edge.
#[gpui_kit::test]
fn a_far_match_is_shown_in_the_middle_before_the_lines_to_it_are_counted(cx: &mut TestAppContext) {
    let far = "a".repeat(600) + "needle";
    let text = ten_byte_lines(4_000, &[]) + &far + "\n" + &ten_byte_lines(4_000, &[]);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    let mut held = SMALL_BLOCK as u64;
    // The scan stops at its second block.
    probe.hold(held, 0);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_within(CAP, "the scan's held block", cx, |_, _| probe.reads().contains(&held));
    app.open_bar(cx);
    let (bar, notice) = (app.bounds_of("find-bar", cx), app.bounds_of("notice-bar", cx));
    assert!(bar.top() >= notice.bottom(), "the bar {bar:?} under the notice {notice:?}");
    app.paste("needle", cx);

    // One block at a time: the thread answers what the view asks between two of them.
    while !app.current_on_screen(cx) {
        assert!(held < 60 * SMALL_BLOCK as u64, "not shown with 60 blocks read: {:?}", app.bar_status(cx));
        let before = probe.reads().len();
        step(&probe, held);
        held += SMALL_BLOCK as u64;
        app.wait_within(CAP, "the next read", cx, |_, _| probe.reads()[before..].contains(&held));
    }
    let drawn = app.large_drawn(cx);
    let row = drawn.rows.iter().find(|row| !row.marks.is_empty()).expect("the match's row");
    let off = f32::from(row.bounds.center().y - drawn.area.center().y).abs();
    assert!(off <= theme::EDITOR_LINE_HEIGHT, "{off} px from the middle");
    assert!(drawn.scroll_x > px(0.), "column 600 is past the right edge without a scroll sideways");
    assert_eq!((row.number, app.large_lines(cx)), (None, None), "the scan has not reached the match");
    assert_eq!(app.bar_status(cx), "1/1+");
    probe.release_all();
    app.wait_for_status("1/1", cx);
}

// Breaks (bug): a view thrown back to the file's first match by a new query; no wrap to the last match; a step key or
// button that does nothing or stops at an end; the keys left in the closed bar.
#[gpui_kit::test]
fn a_query_starts_at_the_views_top_and_the_steps_go_round(cx: &mut TestAppContext) {
    let needles = [10, 500, 520, 1_000].map(|line| (line, "needle"));
    let (_guard, app, _) = large_tab(cx, &ten_byte_lines(2_000, &needles), SMALL_BLOCK, None);
    app.show_row_at(399 * 10, cx);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("2/4", 500, cx);
    for (key, status, line) in
        [("enter", "3/4", 520), ("enter", "4/4", 1_000), ("enter", "1/4", 10), ("shift-enter", "4/4", 1_000)]
    {
        app.type_key(key, None, cx);
        app.wait_for_current(status, line, cx);
    }
    for (button, status, line) in [("find-previous", "3/4", 520), ("find-next", "4/4", 1_000)] {
        app.click(button, cx);
        app.wait_for_current(status, line, cx);
    }

    app.show_row_at(1_499 * 10, cx);
    app.refill("needl", cx);
    app.wait_for_current("4/4", 1_000, cx);

    app.type_key("escape", None, cx);
    assert!(!app.shows("find-bar", cx));
    let top = app.large_top(cx);
    app.view_key("pagedown", cx);
    app.wait_within(CAP, "the page", cx, |app, cx| app.large_top(cx) > top);
}

// Breaks (bug): a match stepped to or searched for that is not selected at the close; a close that selects the match
// although nothing was typed; the user's own selection replaced by the match.
#[gpui_kit::test]
fn the_close_selects_the_match_only_after_a_query_and_keeps_the_users_selection(cx: &mut TestAppContext) {
    let needles = [(3, "a needle"), (8, "needle")];
    let (_guard, app, _) = large_tab(cx, &ten_byte_lines(20, &needles), BLOCK, None);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_status("1/2", cx);
    app.type_key("escape", None, cx);
    app.wait_within(CAP, "the match selected", cx, |app, cx| app.selected_rows(cx) == [2]);
    let (drawn, advance) = (app.large_drawn(cx), app.char_width(cx));
    let mark = drawn.rows[2].selection.expect("the selection's mark").bounds;
    let column = |x: Pixels| (f32::from(x - drawn.text_x + drawn.scroll_x) / advance).round() as i64;
    assert_eq!((column(mark.left()), column(mark.right())), (2, 8), "the match alone is marked");
    assert_eq!(app.copied_text(cx), "needle");

    // "ne" of line 6. It goes into the field, which is not typing: the close leaves it selected.
    app.drag(app.column_at(5, 2, cx), app.column_at(5, 4, cx), cx);
    app.open_bar(cx);
    app.wait_for_field("ne", cx);
    app.wait_for_status("1/20", cx);
    app.click("find-close", cx);
    app.frame(cx);
    assert_eq!(app.selected_rows(cx), [5]);
    assert_eq!(app.copied_text(cx), "ne");

    // The same query opened again starts from the user's selection.
    app.open_bar(cx);
    app.wait_for_status("6/20", cx);
    app.refill("needle", cx);
    app.wait_for_status("1/2", cx);
    app.drag(app.column_at(9, 0, cx), app.column_at(9, 4, cx), cx);
    app.click("find-close", cx);
    app.frame(cx);
    assert!(!app.shows("find-bar", cx));
    assert_eq!(app.selected_rows(cx), [9]);
    assert_eq!(app.copied_text(cx), "line");
}

// Breaks (bug, MC-24): Ctrl+F bound outside the large view's context, which takes it from a shell or from the tree.
#[gpui_kit::test]
fn ctrl_f_belongs_to_the_large_view_only(cx: &mut TestAppContext) {
    let components: &[contract::Component] =
        &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(200).as_bytes())]);
    std::fs::write(folder.join("raw"), "stty raw -echo\nprintf READY\ncat -v\n").unwrap();
    let app = open_list(cx, components, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.open_bar(cx);
    app.type_key("escape", None, cx);
    assert!(!app.shows("find-bar", cx), "precondition");

    app.drag(app.column_at(1, 0, cx), app.column_at(1, 4, cx), cx);
    app.click_file("big.log", cx);
    app.frame(cx);
    let (_, unfocused) = mark_colors();
    let mark = app.large_drawn(cx).rows[1].selection.map(|mark| mark.color);
    assert_eq!(mark, Some(unfocused), "precondition: the tree has the keys");
    app.type_key("ctrl-f", None, cx);
    assert!(!app.shows("find-bar", cx), "from the tree");

    assert_eq!(app.panels(cx).len(), 2, "precondition: the terminal beside the large tab");
    app.select_tab("sh 1", cx);
    app.run("sh raw", cx);
    app.wait_for_text("READY", cx);
    app.keys("ctrl-f", cx);
    app.wait_until("the byte in the shell", cx, |app, cx| app.terminal_text(cx).contains("^F"));
    app.frame(cx);
    assert!(!app.shows("find-bar", cx), "from the terminal");
}

// Breaks (bug): no selection in the field; a selection read as an expression; a text of two lines or of kilobytes put
// into a field of one line; a late answer that overwrites what the user has typed; a field whose text is not selected.
#[gpui_kit::test]
fn ctrl_f_takes_a_short_selection_of_one_line_into_the_field(cx: &mut TestAppContext) {
    let long = "l".repeat(5 * 1024);
    let text = format!("alpha beta\nx a.b aXb\n{long}\n{}", numbered_lines(200));
    let (_guard, app, probe) = large_tab(cx, &text, BLOCK, None);
    let _release = Release(probe.clone());
    // A row past the long line, to show and come back from.
    let away = (text.len() - 1_000) as u64;

    app.click_times(app.column_at(0, 8, cx), 2, cx);
    app.open_bar(cx);
    app.wait_for_status("1/1", cx);
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.field(cx), "z", "the word was in the field and selected");
    app.wait_for_status("0/0", cx);
    app.click("find-expression", cx);
    app.type_key("escape", None, cx);

    app.drag(app.column_at(1, 2, cx), app.column_at(1, 5, cx), cx);
    assert_eq!(app.copied_text(cx), "a.b", "precondition");
    app.open_bar(cx);
    app.wait_for_field(r"a\.b", cx);
    app.wait_for_status("1/1", cx);
    app.type_key("escape", None, cx);

    app.drag(app.column_at(0, 6, cx), app.column_at(1, 3, cx), cx);
    assert!(app.copied_text(cx).contains('\n'), "precondition: two lines");
    app.open_bar(cx);
    app.show_away_and_back(away, cx);
    assert_eq!(app.field(cx), r"a\.b", "two lines leave the field");
    app.type_key("escape", None, cx);

    app.drag(app.column_at(2, 0, cx), app.column_at(2, 0, cx), cx);
    app.view_key("shift-end", cx);
    assert_eq!(app.copied_text(cx).len(), 5 * 1024, "precondition: one line of 5 KiB");
    app.open_bar(cx);
    app.show_away_and_back(away, cx);
    assert_eq!(app.field(cx), r"a\.b", "a long line leaves the field");
    app.type_key("escape", None, cx);
}

// Breaks (bug): a selection that arrives late and overwrites what the user has typed meanwhile.
#[gpui_kit::test]
fn a_selection_read_late_leaves_what_was_typed_meanwhile(cx: &mut TestAppContext) {
    let (_guard, app, probe) = large_tab(cx, &numbered_lines(2_000), SMALL_BLOCK, None);
    let _release = Release(probe.clone());
    let held = 10 * SMALL_BLOCK as u64;
    app.open_bar(cx);
    // The thread stands in the count's read, so the selection asked for next cannot be read before the typing.
    probe.hold(held, 0);
    app.paste("line", cx);
    app.wait_within(CAP, "the held read", cx, |app, cx| {
        probe.reads().contains(&held) && app.bar_status(cx).ends_with('+')
    });
    app.drag(app.column_at(2, 1, cx), app.column_at(2, 4, cx), cx);
    app.open_bar(cx);
    app.type_key("q", Some("q"), cx);
    probe.release_all();
    app.wait_for_status("0/0", cx);
    app.show_away_and_back(1_000, cx);
    assert_eq!(app.field(cx), "q", "what was typed stays");
}

// Breaks (bug): a toggle drawn pressed that the search on the thread never hears.
#[gpui_kit::test]
fn each_toggle_reaches_the_search_of_the_thread(cx: &mut TestAppContext) {
    let (_guard, app, _) = large_tab(cx, &format!("Foo foo foobar foods f.o fXo\n{}", numbered_lines(20)), BLOCK, None);
    app.open_bar(cx);
    app.paste("foo", cx);
    app.wait_for_status("1/4", cx);
    for (toggle, status) in [("find-case", "1/3"), ("find-word", "1/2")] {
        app.click(toggle, cx);
        app.wait_for_status(status, cx);
        app.click(toggle, cx);
        app.wait_for_status("1/4", cx);
    }
    app.type_key("ctrl-f", None, cx);
    app.refill("f.o", cx);
    app.wait_for_status("1/1", cx);
    app.click("find-expression", cx);
    app.wait_for_status("1/6", cx);
}

// Breaks (bug): a count that does not grow with the file, appended rows without marks, marks at the places of the file
// that was there before.
#[gpui_kit::test]
fn a_changed_file_is_searched_again_with_the_bar_open(cx: &mut TestAppContext) {
    let text = ten_byte_lines(10, &[(2, "needle"), (4, "needle")]);
    let (guard, app, _) = large_tab(cx, &text, BLOCK, None);
    let path = guard.path().join("big.log");
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_status("1/2", cx);
    app.wait_for_found_marks(&[(2, 0, 6, true), (4, 0, 6, false)], cx);

    let more = ten_byte_lines(3, &[(1, "needle"), (3, "needle")]);
    std::fs::write(&path, text + &more).unwrap();
    app.wait_for_status("1/4", cx);
    app.wait_for_found_marks(&[(2, 0, 6, true), (4, 0, 6, false), (11, 0, 6, false), (13, 0, 6, false)], cx);

    std::fs::write(&path, "other\nother\nxx needle\nother\n").unwrap();
    app.wait_for_status("1/1", cx);
    app.wait_for_found_marks(&[(3, 3, 9, true)], cx);
}

impl Fixture {
    /// Replaces the field's text without letting anything run before it has changed: replies of the thread that are on
    /// their way reach the view after the change.
    fn refill_before_any_reply(&self, text: &str, cx: &mut TestAppContext) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
        cx.update_window(self.window.into(), |_, window, cx| {
            for key in ["ctrl-a", "ctrl-v"] {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
            }
        })
        .unwrap();
    }
}

/// Waits for the thread to reach a read at `offset` after the first `before`, running nothing of the window.
fn wait_for_read(probe: &Probe, before: usize, offset: u64) {
    let started = Instant::now();
    while !probe.reads()[before..].contains(&offset) {
        assert!(started.elapsed() < CAP, "no read at {offset}");
        std::thread::yield_now();
    }
}

// Breaks (bug): an answer to a step asked during a search, on its way when the query changes, that still moves the view
// to the old query's match or puts the old count back; a step done again on the next query's matches.
#[gpui_kit::test]
fn a_step_asked_during_a_search_does_not_move_the_view_after_the_query_changed(cx: &mut TestAppContext) {
    let words = [(1, "alpha"), (3, "beta"), (3_000, "alpha"), (3_500, "beta")];
    // The first "alpha" ends at byte 1024: a step past it reads whole blocks from there, as the count does from 0.
    let text = "x".repeat(1_018) + "\n" + &ten_byte_lines(4_000, &words);
    // One place kept: the step past it has to read the file.
    let (_guard, app, probe) = large_tab(cx, &text, SMALL_BLOCK, Some(1));
    let _release = Release(probe.clone());
    let block = SMALL_BLOCK as u64;
    app.open_bar(cx);
    probe.hold(10 * block, 0);
    app.paste("alpha", cx);
    app.wait_for_status("1/1+", cx);
    app.type_key("enter", None, cx);
    let before = probe.reads().len();
    probe.hold(20 * block, 0);
    probe.release(10 * block);
    wait_for_read(&probe, before, 20 * block);
    // The count went on from block 11: a read of block 1 is the step's.
    assert!(probe.reads()[before..].contains(&block), "precondition: the step is the search held");

    // The step finds its match and the count goes on to block 35: the step's answer is sent and not yet heard.
    let before = probe.reads().len();
    probe.hold(35 * block, 0);
    probe.release(20 * block);
    wait_for_read(&probe, before, 35 * block);
    app.refill_before_any_reply("beta", cx);
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(app.bar_status(cx), "", "no count of the old query");

    // The thread takes what was asked and stops at the new search's first read.
    let before = probe.reads().len();
    probe.hold(0, 0);
    probe.release(35 * block);
    app.wait_within(CAP, "the new search's read", cx, |_, _| probe.reads()[before..].contains(&0));
    assert_eq!(app.large_top(cx), 0, "the view has not gone to the old query's match");
    probe.release_all();
    app.wait_for_status("1/2", cx);
    app.wait_within(CAP, "nothing left to read", cx, |app, cx| !app.shows("large-loading", cx));
    app.wait_for_found_marks(&[(4, 0, 4, true)], cx);
    assert_eq!(app.large_top(cx), 0);
}

// Breaks (bug): marks that blink at each letter typed, gone from the change of the query to the new search's first
// rows; marks that stay for an emptied field.
#[gpui_kit::test]
fn the_marks_stay_until_the_rows_of_the_new_search(cx: &mut TestAppContext) {
    let needles = [2, 900].map(|line| (line, "needle"));
    // One place kept: the step past it has to read the file.
    let (_guard, app, probe) = large_tab(cx, &ten_byte_lines(1_000, &needles), SMALL_BLOCK, Some(1));
    let _release = Release(probe.clone());
    app.open_bar(cx);
    app.paste("need", cx);
    app.wait_for_current("1/2", 2, cx);

    let before = probe.reads().len();
    probe.hold_all();
    app.type_key("enter", None, cx);
    app.wait_within(CAP, "the step's read", cx, |_, _| probe.reads().len() > before);
    app.refill("needle", cx);
    app.frame(cx);
    assert_eq!(app.bar_status(cx), "", "the new query has no count yet");
    assert_eq!(app.found_marks(cx), [(2, 0, 4, true)], "the marks before the new search's rows");

    app.type_key("ctrl-a", None, cx);
    app.type_key("backspace", None, cx);
    app.frame(cx);
    assert_eq!(app.found_marks(cx), [], "an emptied field");

    app.paste("needle", cx);
    probe.release_all();
    app.wait_for_status("1/2", cx);
    app.wait_for_found_marks(&[(2, 0, 6, true)], cx);
}

// Breaks (bug): a search that stops at a disk error without a word, or claims that its count is the whole file's.
#[gpui_kit::test]
fn a_failed_read_of_the_search_says_so_once_and_the_count_keeps_its_plus(cx: &mut TestAppContext) {
    let needles = [2, 4, 900].map(|line| (line, "needle"));
    let (guard, app, probe) = large_tab(cx, &ten_byte_lines(1_000, &needles), SMALL_BLOCK, Some(1));
    let path = guard.path().canonicalize().unwrap().join("big.log");
    *probe.fail_from.lock().unwrap() = Some(5 * SMALL_BLOCK as u64);
    app.open_bar(cx);
    app.paste("needle", cx);
    let notices = app.wait_for_toast(cx);
    assert_eq!(notices, [format!("Cannot read {}: an unexpected error.", below_folder(&path))]);
    app.wait_for_status("1/2+", cx);
    // Past the place kept: a step that reads the failing part again.
    app.type_key("enter", None, cx);
    app.type_key("enter", None, cx);
    app.wait_for_current("2+", 4, cx);
    app.type_key("enter", None, cx);
    app.show_away_and_back(1_000, cx);
    assert_eq!(app.wait_for_toast(cx).len(), 1);
}

// Breaks (bug): a replace row, or a bar, for a view that cannot replace; Ctrl+F in the bar that leaves the field's text
// unselected, or takes the view's selection anew.
#[gpui_kit::test]
fn ctrl_h_opens_nothing_and_ctrl_f_in_the_bar_selects_the_field(cx: &mut TestAppContext) {
    let (_guard, app, _) = large_tab(cx, &numbered_lines(200), BLOCK, None);
    app.drag(app.column_at(2, 0, cx), app.column_at(2, 4, cx), cx);
    app.type_key("ctrl-h", None, cx);
    assert!(!app.shows("find-bar", cx), "Ctrl+H from the view");

    app.open_bar(cx);
    app.wait_for_field("line", cx);
    app.type_key("ctrl-h", None, cx);
    assert!(!app.shows("find-replace-one", cx) && !app.shows("find-replace-toggle", cx), "nothing to replace");
    app.refill("00", cx);
    app.type_key("ctrl-f", None, cx);
    app.show_away_and_back(1_000, cx);
    assert_eq!(app.field(cx), "00", "the selection of the view stays out of the open bar's field");

    // Reading the field selects it, so the text is put in anew, which leaves nothing selected.
    app.refill("00", cx);
    app.type_key("ctrl-f", None, cx);
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.field(cx), "z", "the field's text was selected");
}
