//! The search behind the bar: off the UI thread, the newest query only, the toggles, the marks' bounds.

use std::sync::atomic::Ordering;

use gpui_kit::{EntityInputHandler as _, rgb};

use super::*;

// Breaks (bug): a search on the UI thread, so that each letter holds the window in a long text; or the count of an older
// query shown for the newer one.
#[gpui_kit::test]
fn the_window_is_not_held_by_a_search_and_an_older_querys_count_is_never_shown(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.type_key("ctrl-f", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("needle", cx);
    assert_eq!((hold.arrived(), hold.ran_on_ui_thread()), (1, false));
    assert_eq!(app.status(cx), "", "drawn while the search is held, with no count yet");
    hold.release_one();
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "1/3");

    app.refill("one", cx);
    assert_eq!((hold.arrived(), app.status(cx).as_str()), (2, ""), "the old count goes with its query");
    app.type_key("!", Some("!"), cx);
    hold.release_one();
    app.run_and_draw(cx);
    assert_eq!((hold.arrived(), app.status(cx).as_str()), (3, ""), "`one` has a match, `one!` is not answered yet");
    hold.release_one();
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "0/0");
}

// Breaks (bug): a worker of the shared pool taken for every key press, or a query between the first and the last
// searched.
#[gpui_kit::test]
fn a_tab_has_one_search_at_a_time_and_only_the_newest_query_waits(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.type_key("ctrl-f", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("one", cx);
    for query in ["two", "three", "needle"] {
        app.refill(query, cx);
    }
    assert_eq!(hold.arrived(), 1, "no second search beside the held one");
    hold.release_one();
    app.run_and_draw(cx);
    assert_eq!((hold.arrived(), app.status(cx).as_str()), (2, ""));
    hold.release_one();
    app.run_and_draw(cx);
    assert_eq!((hold.arrived(), app.status(cx).as_str()), (2, "1/3"), "the queries between were dropped");
}

// Breaks (bug, the user's text damaged without a sign): a step or a replacement that uses the places of the text as it
// was before an edit.
#[gpui_kit::test]
fn a_step_and_a_replacement_wait_for_the_search_of_the_edited_text(cx: &mut TestAppContext) {
    let text = "keep\nneedle one\nneedle two\n";
    let (_guard, _, app) = active_text(text, cx);
    app.type_key("ctrl-h", None, cx);
    app.paste("needle", cx);
    app.type_key("tab", None, cx);
    app.paste("pin", cx);
    app.type_key("shift-tab", None, cx);
    assert_eq!(app.status(cx), "1/2", "precondition: matches shown");

    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("q\n", cx);
    assert_eq!(hold.arrived(), 1, "the edit searches again");
    app.type_key("ctrl-f", None, cx);
    app.type_key("enter", None, cx);
    app.click("find-replace-one", cx);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx), Some(format!("q\n{text}")), "nothing is replaced before the answer");
    assert_eq!(app.selection_string(cx), "", "and nothing is stepped to");

    drop(hold);
    app.run_and_draw(cx);
    let after = app.editor_text(cx).unwrap();
    let one_replaced = ["q\nkeep\npin one\nneedle two\n", "q\nkeep\nneedle one\npin two\n"];
    assert!(one_replaced.contains(&after.as_str()), "{after:?}");
    assert_eq!(app.selection_string(cx), "needle");
}

// Breaks (bug): a toggle drawn pressed that the search ignores; an error that leaves the marks of the query before it,
// or previous and next to be pressed with nothing to go to; a line end that is not said.
#[gpui_kit::test]
fn each_toggle_and_each_message_reaches_the_bar(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text("Été été\nstatus=200 status=x\nstatuses\n(open\na\nb\n", cx);
    app.type_key("ctrl-f", None, cx);
    app.paste("été", cx);
    assert_eq!(app.status(cx), "1/2", "small and capital letters are the same, of every alphabet");
    app.click("find-case", cx);
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "1/1");
    assert_eq!(app.find_marks(cx), (vec![6..11], vec![]));
    app.click("find-case", cx);
    app.type_key("ctrl-f", None, cx);
    app.refill(r"status=(\d+)", cx);
    assert_eq!(app.status(cx), "0/0", "a literal without the expression toggle");
    assert!(app.status_shown(cx).muted);
    app.click("find-expression", cx);
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "1/1");
    app.click("find-expression", cx);

    app.type_key("ctrl-f", None, cx);
    app.refill("status", cx);
    assert_eq!(app.status(cx), "1/3");
    app.click("find-word", cx);
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "1/2", "whole words only");
    app.click("find-word", cx);

    app.click("find-expression", cx);
    app.type_key("ctrl-f", None, cx);
    app.refill("status", cx);
    assert_ne!(app.find_marks(cx), (vec![], vec![]), "precondition: marks to be taken away");
    assert!(!app.disabled("find-next", cx) && !app.disabled("find-previous", cx), "precondition");
    app.refill("(", cx);
    assert_eq!(app.status(cx), "Invalid expression");
    let shown = app.status_shown(cx);
    assert!(shown.tooltip.is_some_and(|reason| !reason.is_empty()), "the reason is the tooltip");
    assert_eq!(app.find_marks(cx), (vec![], vec![]));
    assert!(app.disabled("find-next", cx) && app.disabled("find-previous", cx));

    app.refill(r"a\nb", cx);
    let shown = app.status_shown(cx);
    assert_eq!((shown.text.as_str(), shown.note), ("0/0", Some("A match stays within one line.")));
}

// Breaks (bug): a wrong word, a message that keeps the count's colour, a note lost in a narrow bar (no tooltip), or a
// note about line ends shown although something was found.
#[test]
fn the_status_words_of_every_form() {
    let full = |current, total, more, cut, line_end| FindStatus::Count { current, total, more, cut, line_end };
    let count = |current: u64, total, cut, line_end| {
        full((current > 0).then_some(Current::Numbered(current)), total, false, cut, line_end)
    };
    for (status, text, note) in [
        (FindStatus::Blank, "", None),
        (count(3, 7, false, false), "3/7", None),
        (count(0, 0, false, false), "0/0", None),
        (count(1, 2, true, false), "1/2", Some("Matches over 64 KB are cut.")),
        (count(0, 0, false, true), "0/0", Some("A match stays within one line.")),
        (count(1, 2, false, true), "1/2", None),
        (full(Some(Current::Numbered(3)), 7, true, false, false), "3/7+", None),
        (full(Some(Current::Unnumbered), 7, false, false, false), "7", None),
        (full(Some(Current::Unnumbered), 7, true, false, false), "7+", None),
        (full(None, 7, false, false, false), "7", None),
        (full(None, 0, true, false, true), "0+", None),
        (FindStatus::Invalid("unclosed group".into()), "Invalid expression", None),
        (FindStatus::TooLarge, "Expression too large", None),
    ] {
        let words = status_words(&status);
        assert_eq!((words.text.as_str(), words.note), (text, note), "{status:?}");
        if let Some(note) = note {
            assert!(words.tooltip.as_ref().is_some_and(|tooltip| tooltip.contains(note)), "{status:?}: the note whole");
        }
        match status {
            FindStatus::Invalid(reason) => assert_eq!((words.tooltip, words.muted), (Some(reason), true)),
            FindStatus::TooLarge | FindStatus::Count { total: 0, more: false, .. } => assert!(words.muted, "{status:?}"),
            _ => assert!(!words.muted || words.text.is_empty(), "{status:?}"),
        }
    }
}

// Breaks (bug): a count cut in a narrow bar with no way to read it whole; a tooltip on a count that fits.
#[test]
fn a_count_too_long_for_a_narrow_bar_is_its_own_tooltip() {
    for (number, total, tooltip) in [(1_234, 5_678, None), (10_000, 35_000, Some("10000/35000"))] {
        let current = Some(Current::Numbered(number));
        let status = FindStatus::Count { current, total, more: false, cut: false, line_end: false };
        assert_eq!(status_words(&status).tooltip.as_deref(), tooltip);
    }
}

// Breaks (bug): every match of a long text handed to the kit, or no mark after a step far from the marked part.
#[gpui_kit::test]
fn the_marks_hold_the_part_on_screen_and_one_view_each_side(cx: &mut TestAppContext) {
    const LINES: usize = 60_000;
    let (_guard, _, app) = active_text(&"a\n".repeat(LINES), cx);
    app.type_key("ctrl-f", None, cx);
    app.paste("a", cx);
    app.frame(cx);
    assert_eq!(app.status(cx), "1/60000");
    let area = app.text_view(cx, |view, cx| view.text_bounds(cx)).flatten().expect("a text");
    // One extra row for a row cut at an edge.
    let rows = (f32::from(area.size.height) / theme::EDITOR_LINE_HEIGHT).ceil() as usize + 1;
    let lines_marked = |app: &Fixture, cx: &mut TestAppContext| {
        let (current, others) = app.find_marks(cx);
        assert!(current.len() + others.len() <= 20_000, "{}", others.len());
        others.iter().map(|range| range.start / 2).collect::<Vec<_>>()
    };
    let marked = lines_marked(&app, cx);
    assert!(marked.len() >= rows - 3, "the part on screen is marked: {}", marked.len());
    assert!(marked.iter().all(|&line| line < 3 * rows), "{:?} of {rows} rows", marked.last());

    app.type_key("shift-enter", None, cx);
    app.frame(cx);
    assert_eq!(app.status(cx), "60000/60000");
    let last = 2 * (LINES - 1)..2 * (LINES - 1) + 1;
    assert_eq!(app.find_marks(cx).0, std::slice::from_ref(&last));
    let marked = lines_marked(&app, cx);
    assert!(marked.len() >= rows - 3, "{}", marked.len());
    assert!(marked.iter().all(|&line| line >= LINES - 3 * rows), "{:?}", marked.first());
    let at = app.drawn_at(&last, cx);
    let painted = app.paths(rgb(theme::FIND_MATCH), cx);
    assert!(painted.len() == 1 && same_place(painted[0], at), "{painted:?}, the match {at:?}");
}

// Breaks (bug): an answer that comes late selects a match over what the user has typed since, so that the next letter
// replaces it, also by a step or a "Replace" asked before the typing; an input method's composition in the text sends no
// change of its own.
#[gpui_kit::test]
fn an_edit_in_the_text_while_a_search_runs_moves_nothing(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.type_key("ctrl-f", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("needle", cx);
    app.type_key("enter", None, cx);
    app.ask(TextView::ask_replace, cx);
    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("q", Some("q"), cx);
    drop(hold);
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "1/3", "precondition: answered");
    assert_eq!((app.cursor_at(cx), app.selection_string(cx).as_str()), (Some((0, 1)), ""));
    app.type_key("r", Some("r"), cx);
    assert_eq!(app.editor_text(cx), Some(format!("qr{THREE}")));

    app.type_key("ctrl-f", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.refill("two", cx);
    app.type_key("enter", None, cx);
    app.compose_in_text("k", cx);
    drop(hold);
    app.run_and_draw(cx);
    assert_eq!((app.status(cx).as_str(), app.selection_string(cx).as_str()), ("1/1", ""), "a composition");
}

// Breaks (bug): a step asked after the typing, while its search still runs, thrown away with the older ones.
#[gpui_kit::test]
fn a_step_asked_after_an_edit_waits_for_the_answer(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.type_key("ctrl-f", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("needle", cx);
    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("q", Some("q"), cx);
    app.type_key("ctrl-f", None, cx);
    app.type_key("enter", None, cx);
    drop(hold);
    app.run_and_draw(cx);
    assert_eq!((app.status(cx).as_str(), app.selection_string(cx).as_str()), ("2/3", "needle"));
}

// Breaks (bug): each Enter starting the search anew, so that repeated Enter keeps the answer away.
#[gpui_kit::test]
fn a_step_asked_while_a_search_runs_does_not_start_it_again(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.type_key("ctrl-f", None, cx);
    let hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("needle", cx);
    app.type_key("enter", None, cx);
    app.type_key("enter", None, cx);
    hold.release_one();
    app.run_and_draw(cx);
    assert_eq!((hold.arrived(), app.status(cx).as_str()), (1, "3/3"));
}

impl Fixture {
    /// Starts an input method's composition of `text` at the text's cursor.
    fn compose_in_text(&self, text: &str, cx: &mut TestAppContext) {
        let editor = self.text_view(cx, |view, _| view.editor_state()).flatten().expect("a text");
        cx.update_window(self.window.into(), |_, window, cx| {
            editor.update(cx, |state, cx| state.replace_and_mark_text_in_range(None, text, None, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }
}

// Breaks (bug): a closed tab whose search keeps a worker of the shared pool to its end.
#[gpui_kit::test]
fn closing_the_tab_ends_its_search(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.type_key("ctrl-f", None, cx);
    let _hold = cx.update(|cx| Hold::new(Step::Find, cx));
    app.paste("needle", cx);
    let cancel = app.text_view(cx, |view, _| view.find_search_flag()).flatten().expect("a running search");
    assert!(!cancel.load(Ordering::Relaxed), "precondition: it is wanted");
    app.close_tab("a.txt", cx);
    app.run_and_draw(cx);
    assert!(cancel.load(Ordering::Relaxed));
}

// Breaks (bug): over 20,000 matches in the three views, so that the marks all fall in the view above the screen.
#[gpui_kit::test]
fn the_marks_that_are_left_out_are_not_those_on_screen(cx: &mut TestAppContext) {
    const WIDE: usize = 300;
    let line = format!("{}\n", "a".repeat(WIDE));
    let (_guard, _, app) = active_text(&line.repeat(600), cx);
    app.type_key("ctrl-f", None, cx);
    app.paste("a", cx);
    app.frame(cx);
    let editor = app.text_view(cx, |view, _| view.editor_state()).flatten().expect("a text");
    // Far from the current match at the start of the text.
    let offset = -300. * f64::from(theme::EDITOR_LINE_HEIGHT);
    cx.update(|cx| editor.update(cx, |state, cx| state.set_scroll_y_f64(offset, cx)));
    app.frame(cx);
    app.frame(cx);
    let area = app.text_view(cx, |view, cx| view.text_bounds(cx)).flatten().expect("a text");
    let rows = (f32::from(area.size.height) / theme::EDITOR_LINE_HEIGHT) as usize;
    let (current, others) = app.find_marks(cx);
    assert!(current.len() + others.len() <= 20_000, "{}", others.len());
    assert!((rows * 3) * WIDE > 20_000, "precondition: {rows} rows");
    let marked: std::collections::HashSet<usize> = others.iter().map(|range| range.start / (WIDE + 1)).collect();
    let missing: Vec<_> = (300..300 + rows).filter(|line| !marked.contains(line)).collect();
    assert!(missing.is_empty(), "lines on screen with no mark: {missing:?} of {rows} rows");
}
