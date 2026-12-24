//! Where the large view goes for a match, and where its find starts from.

use super::*;

/// The byte of line 1,000 in a file of ten-byte lines, the top the tests start at.
const TOP: u64 = 999 * 10;

impl Fixture {
    fn type_letter(&self, letter: &'static str, cx: &mut TestAppContext) {
        self.type_key(letter, Some(letter), cx);
    }

    /// Escape, once the bar is gone and the view has drawn what the close left.
    fn close_bar(&self, cx: &mut TestAppContext) {
        self.type_key("escape", None, cx);
        assert!(!self.shows("find-bar", cx));
        self.frame(cx);
    }
}

// Breaks (bug): a view moved for a match that is on screen, so that every letter and every toggle searches from a
// higher top and finds a match further up.
#[gpui_kit::test]
fn typing_and_toggles_leave_a_match_on_screen_where_it_is(cx: &mut TestAppContext) {
    let text: String = (1..=2_000).map(|n| format!("sky {n:05}\n")).collect();
    let (_guard, app, _) = large_tab(cx, &text, BLOCK, None);
    app.show_row_at(TOP, cx);
    app.open_bar(cx);
    for letter in ["s", "k", "y"] {
        app.type_letter(letter, cx);
        app.wait_for_current("1000/2000", 1_000, cx);
        assert_eq!(app.large_top(cx), TOP, "after {letter:?}");
    }
    for _ in 0..2 {
        app.click("find-case", cx);
        app.wait_for_current("1000/2000", 1_000, cx);
        assert_eq!(app.large_top(cx), TOP, "after the toggle");
    }
}

// Breaks (bug): a step that scrolls to a match already on screen; one that leaves a match off screen at an edge.
#[gpui_kit::test]
fn a_step_moves_the_view_only_to_a_match_off_screen(cx: &mut TestAppContext) {
    let needles = [1_005, 1_010, 1_500].map(|line| (line, "needle"));
    let (_guard, app, _) = large_tab(cx, &ten_byte_lines(3_000, &needles), BLOCK, None);
    app.show_row_at(TOP, cx);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/3", 1_005, cx);
    assert_eq!(app.large_top(cx), TOP);
    app.type_key("enter", None, cx);
    app.wait_for_current("2/3", 1_010, cx);
    assert_eq!(app.large_top(cx), TOP);

    app.type_key("enter", None, cx);
    app.wait_for_current("3/3", 1_500, cx);
    let drawn = app.large_drawn(cx);
    let row = drawn.rows.iter().find(|row| !row.marks.is_empty()).expect("the match's row");
    let off = f32::from(row.bounds.center().y - drawn.area.center().y).abs();
    assert!(off <= theme::EDITOR_LINE_HEIGHT, "{off} px from the middle");
}

// Breaks (bug): a match on a row on screen but past its edge that stays out of view, or the old match's mark taken for
// the new one's.
#[gpui_kit::test]
fn a_step_along_a_row_on_screen_scrolls_sideways_alone(cx: &mut TestAppContext) {
    let long = format!("needle{}needle\n", " ".repeat(600));
    let text = ten_byte_lines(1_004, &[]) + &long + &ten_byte_lines(100, &[]);
    let (_guard, app, _) = large_tab(cx, &text, BLOCK, None);
    app.show_row_at(TOP, cx);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/2", 1_005, cx);
    assert_eq!((app.large_top(cx), app.large_drawn(cx).scroll_x), (TOP, px(0.)));
    app.type_key("enter", None, cx);
    app.wait_for_current("2/2", 1_005, cx);
    assert_eq!(app.large_top(cx), TOP);
    assert!(app.large_drawn(cx).scroll_x > px(0.));
    app.type_key("enter", None, cx);
    app.wait_for_current("1/2", 1_005, cx);
    assert_eq!(app.large_top(cx), TOP);
}

// Breaks (bug): a query that searches from a top the last answer moved; one that still searches from there after a step
// has taken the view away.
#[gpui_kit::test]
fn a_query_searches_from_where_its_typing_began(cx: &mut TestAppContext) {
    let words = [(1_050, "x"), (1_100, "xy")];
    let (_guard, app, _) = large_tab(cx, &ten_byte_lines(3_000, &words), BLOCK, None);
    app.show_row_at(TOP, cx);
    app.open_bar(cx);
    app.paste("xy", cx);
    app.wait_for_current("1/1", 1_100, cx);
    assert!(app.large_top(cx) > 1_050 * 10, "precondition: the view has passed line 1050");
    app.type_key("backspace", None, cx);
    app.wait_for_current("1/2", 1_050, cx);

    app.type_key("enter", None, cx);
    app.wait_for_current("2/2", 1_100, cx);
    app.click("find-case", cx);
    app.wait_for_current("2/2", 1_100, cx);
}

// Breaks (bug): a bar opened again that starts from the view's top and loses the place; one that takes the match before
// an adjacent one; a place kept over a click or over a rewritten file.
#[gpui_kit::test]
fn a_bar_opened_again_takes_the_match_it_was_closed_on(cx: &mut TestAppContext) {
    let words = [(2, "needle"), (4, "needle"), (6, "needle"), (8, "needle"), (10, "needle"), (12, "xx")];
    let (guard, app, _) = large_tab(cx, &ten_byte_lines(200, &words), BLOCK, None);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/5", 2, cx);
    for (status, line) in [("2/5", 4), ("3/5", 6)] {
        app.type_key("enter", None, cx);
        app.wait_for_current(status, line, cx);
    }
    app.close_bar(cx);
    app.open_bar(cx);
    app.wait_for_current("3/5", 6, cx);
    assert_eq!(app.large_top(cx), 0);
    app.type_key("enter", None, cx);
    app.wait_for_current("4/5", 8, cx);

    app.close_bar(cx);
    app.drag(app.column_at(0, 0, cx), app.column_at(0, 0, cx), cx);
    app.open_bar(cx);
    app.wait_for_current("1/5", 2, cx);

    app.refill("x", cx);
    app.wait_for_current("1/2", 12, cx);
    app.type_key("enter", None, cx);
    app.wait_for_current("2/2", 12, cx);
    for _ in 0..2 {
        app.close_bar(cx);
        app.open_bar(cx);
        app.wait_for_current("2/2", 12, cx);
        // The selection has been read into the field by now.
        app.show_away_and_back(1_000, cx);
    }

    app.close_bar(cx);
    let rewritten = "other\n".to_string() + &ten_byte_lines(40, &[(3, "x"), (30, "x")]);
    std::fs::write(guard.path().join("big.log"), rewritten).unwrap();
    app.wait_for_row("the rewritten file", cx, |row| row.text == "other");
    app.open_bar(cx);
    app.wait_for_status("1/2", cx);
}
