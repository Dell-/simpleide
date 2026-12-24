//! Opening and closing levels, the highlight: the pointer rests 250 ms, a click and the keys
//! open at once.

use super::*;

// Break: no delay (opens at once) or a delay other than 250 ms (a bug: VS Code's delay).
#[gpui_kit::test]
fn resting_on_a_row_with_children_opens_its_level_after_250_ms_and_not_at_200(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    assert_eq!(fix.shown(cx).len(), 1);
    fix.move_to(100., 135., cx);
    fix.rest(200, cx);
    assert_eq!(fix.shown(cx).len(), 1, "200 ms: not yet");
    fix.rest(60, cx);
    let shown = fix.shown(cx);
    assert_eq!(shown.len(), 2, "260 ms: open");
    assert_eq!(fix.labels(1, cx), ["New Window", "Claude"]);
    assert!(shown[1].iter().all(|row| !row.highlighted), "a pointer opening highlights nothing in the new level");
}

// Break: a click that waits for the rest, or that opens the level with a row highlighted (a pointer opening).
#[gpui_kit::test]
fn a_click_on_a_row_with_children_opens_its_level_at_once_with_nothing_highlighted(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.click(100., 135., cx);
    let shown = fix.shown(cx);
    assert_eq!(shown.len(), 2);
    assert!(shown[1].iter().all(|row| !row.highlighted));
    assert!(fix.used(cx).is_empty(), "a row with children is never used");
    assert!(fix.is_open(cx));
}

// Break: Right, Enter or Space not opening the level, or opening it without highlighting its first enabled row.
#[gpui_kit::test]
fn right_enter_and_space_open_a_level_at_once_highlighting_its_first_enabled_row(cx: &mut TestAppContext) {
    for key in ["right", "enter", "space"] {
        let rows = vec![
            MenuRow::new("Terminal")
                .with_children(vec![MenuRow::new("gone").disabled("no"), MenuRow::new("New Window")]),
        ];
        let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, rows, cx);
        assert_eq!(fix.highlighted(cx), [(0, 0)], "a keyboard opening highlights the first enabled row");
        fix.key(key, cx);
        assert_eq!(fix.shown(cx).len(), 2, "{key}");
        assert_eq!(fix.highlighted(cx), [(1, 1)], "{key}: the first enabled row, the disabled one skipped");
    }
}

// Break: a level that opens or closes on the way of a diagonal move (a bug: flicker).
#[gpui_kit::test]
fn a_pass_over_another_row_shorter_than_250_ms_closes_nothing(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.click(100., 135., cx);
    fix.move_to(300., 163., cx);
    fix.rest(260, cx);
    assert_eq!(fix.shown(cx).len(), 3, "Claude's level is open");
    fix.move_to(300., 135., cx);
    fix.rest(100, cx);
    assert_eq!(fix.shown(cx).len(), 3, "100 ms over New Window changes nothing");
    fix.move_to(500., 163., cx);
    fix.rest(400, cx);
    assert_eq!(fix.shown(cx).len(), 3, "arrived in the level: still open");
}

// Break: a deeper level kept open when the pointer rests on a row without children of its parent (a bug).
#[gpui_kit::test]
fn resting_250_ms_on_a_row_without_children_closes_the_deeper_levels(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.click(100., 135., cx);
    fix.move_to(300., 163., cx);
    fix.rest(260, cx);
    assert_eq!(fix.shown(cx).len(), 3);
    fix.move_to(300., 135., cx);
    fix.rest(260, cx);
    assert_eq!(fix.shown(cx).len(), 2);
    assert!(fix.shown(cx)[1].iter().all(|row| !row.open), "no row of level 2 has an open level any more");
}

// Break: the old level kept (or the new one not opened) when the pointer rests on another row with children.
#[gpui_kit::test]
fn resting_250_ms_on_another_row_with_children_swaps_the_level(cx: &mut TestAppContext) {
    let rows = vec![
        MenuRow::new("A")
            .with_children(vec![MenuRow::new("a1"), MenuRow::new("a2").with_children(vec![MenuRow::new("a21")])]),
        MenuRow::new("B").with_children(vec![MenuRow::new("b1")]),
    ];
    let fix = menu_at(CLICK_AT, rows, cx);
    fix.click(100., 135., cx);
    fix.move_to(300., 163., cx);
    fix.rest(260, cx);
    assert_eq!(fix.shown(cx).len(), 3);
    fix.move_to(100., 163., cx);
    fix.rest(260, cx);
    assert_eq!(fix.shown(cx).len(), 2, "A's deeper levels went");
    assert_eq!(fix.labels(1, cx), ["b1"], "B's level replaced A's");
}

// Break: two accent rows after a move between levels (a bug), or `open` not set on the rows of the open path.
#[gpui_kit::test]
fn exactly_one_row_is_highlighted_and_each_row_with_an_open_level_is_marked_open(cx: &mut TestAppContext) {
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, terminal_rows(), cx);
    assert_eq!(fix.highlighted(cx), [(0, 0)]);
    fix.key("right", cx);
    assert_eq!(fix.highlighted(cx), [(1, 0)]);
    fix.keys(&["down", "right"], cx);
    assert_eq!(fix.highlighted(cx), [(2, 0)], "Continue");
    let shown = fix.shown(cx);
    assert!(shown[0][0].open && shown[1][1].open, "Terminal and Claude have their levels open");
    assert!(!shown[1][0].open && !shown[2][0].open && !shown[2][1].open);
    fix.move_to(100., 135., cx);
    assert_eq!(fix.highlighted(cx), [(0, 0)], "the pointer takes the one accent back to the row under it");
    assert_eq!(fix.shown(cx).len(), 3, "and closes nothing at once");
}

// Break: a rest that survives the pointer leaving its row for no row (outside the menu, or a gap between levels), so
// a level closes 250 ms after a pass shorter than 250 ms (a bug: "faster than 250 ms changes nothing").
#[gpui_kit::test]
fn a_pass_over_a_row_that_ends_on_no_row_changes_nothing_250_ms_later(cx: &mut TestAppContext) {
    // (480,125) is in no level: level 3 starts at y 144; (900,600) is outside the menu.
    for stop in [(480., 125.), (900., 600.)] {
        let fix = menu_at(CLICK_AT, terminal_rows(), cx);
        fix.click(100., 135., cx);
        fix.move_to(300., 163., cx);
        fix.rest(260, cx);
        assert_eq!(fix.shown(cx).len(), 3);
        fix.move_to(300., 135., cx);
        fix.rest(100, cx);
        fix.move_to(stop.0, stop.1, cx);
        fix.rest(400, cx);
        assert_eq!(fix.shown(cx).len(), 3, "stopped at {stop:?}: nothing closed");
    }
}
