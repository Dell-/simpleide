//! The keys of every level and the focus.

use super::*;

// Break: Enter on a leaf of level 3 not emitting, emitting twice, or a path that is not the indices from level 1.
#[gpui_kit::test]
fn right_down_right_enter_uses_the_row_with_its_path_exactly_once(cx: &mut TestAppContext) {
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, terminal_rows(), cx);
    fix.keys(&["right", "down", "right", "enter"], cx);
    assert_eq!(fix.used(cx), [vec![0, 1, 0]]);
    assert!(!fix.is_open(cx), "every level closed");
}

// Break: Left closing every level, not highlighting the parent row again, or acting on level 1 (closing the menu).
#[gpui_kit::test]
fn left_closes_the_deepest_level_and_highlights_its_parent_row(cx: &mut TestAppContext) {
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, terminal_rows(), cx);
    fix.keys(&["right", "down", "right"], cx);
    assert_eq!(fix.shown(cx).len(), 3);
    fix.key("left", cx);
    assert_eq!(fix.shown(cx).len(), 2);
    assert_eq!(fix.highlighted(cx), [(1, 1)], "Claude again");
    fix.key("left", cx);
    assert_eq!(fix.shown(cx).len(), 1);
    assert_eq!(fix.highlighted(cx), [(0, 0)], "Terminal again");
    fix.key("left", cx);
    assert!(fix.is_open(cx), "Left on level 1 does nothing");
    assert_eq!(fix.shown(cx).len(), 1);
    assert!(fix.events(cx).is_empty());
}

// Break: Escape closing every level at once, or on level 1 not closing / not returning the focus (a bug).
#[gpui_kit::test]
fn escape_closes_one_level_and_on_level_one_the_menu_with_the_focus_back(cx: &mut TestAppContext) {
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, terminal_rows(), cx);
    assert!(!fix.owner_has_focus(cx), "the menu took the focus");
    fix.keys(&["right", "down", "right"], cx);
    fix.key("escape", cx);
    assert_eq!(fix.shown(cx).len(), 2, "one level only");
    assert_eq!(fix.highlighted(cx), [(1, 1)]);
    fix.key("escape", cx);
    assert_eq!(fix.shown(cx).len(), 1);
    assert!(fix.events(cx).is_empty() && fix.is_open(cx));
    fix.key("escape", cx);
    assert!(!fix.is_open(cx));
    assert_eq!(fix.events(cx), [MenuEvent::Closed]);
    assert!(fix.owner_has_focus(cx), "the focus is back where it was");
}

// Break (bug): Tab takes the focus out of the open menu, and then no key, Escape included, reaches it.
#[gpui_kit::test]
fn tab_does_not_take_the_focus_out_of_the_menu(cx: &mut TestAppContext) {
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, terminal_rows(), cx);
    fix.keys(&["tab", "shift-tab", "tab"], cx);
    assert!(!fix.owner_has_focus(cx), "the owner is a tab stop");
    fix.key("escape", cx);
    assert!(!fix.is_open(cx), "the menu still gets the keys");
}

// Break: a disabled row reached by Down / Up; the cursor wrapping at an end; Down / Up with none highlighted wrong.
#[gpui_kit::test]
fn down_and_up_skip_disabled_rows_and_stay_at_the_ends(cx: &mut TestAppContext) {
    let rows = || {
        vec![MenuRow::new("a"), MenuRow::new("b").disabled("no"), MenuRow::new("c"), MenuRow::new("d").disabled("no")]
    };
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, rows(), cx);
    assert_eq!(fix.highlighted(cx), [(0, 0)]);
    fix.key("down", cx);
    assert_eq!(fix.highlighted(cx), [(0, 2)], "b skipped");
    fix.key("down", cx);
    assert_eq!(fix.highlighted(cx), [(0, 2)], "d is dead and c is the end");
    fix.key("up", cx);
    assert_eq!(fix.highlighted(cx), [(0, 0)]);
    fix.key("up", cx);
    assert_eq!(fix.highlighted(cx), [(0, 0)]);
    let first = menu_with((1280., 800.), CLICK_AT, Opening::Pointer, rows(), cx);
    assert!(first.highlighted(cx).is_empty());
    first.key("down", cx);
    assert_eq!(first.highlighted(cx), [(0, 0)], "none highlighted: Down the first");
    let last = menu_with((1280., 800.), CLICK_AT, Opening::Pointer, rows(), cx);
    last.key("up", cx);
    assert_eq!(last.highlighted(cx), [(0, 2)], "none highlighted: Up the last enabled");
}

// Break: the keys going to level 1 (or to nothing) when the pointer opened the deeper level (a bug).
#[gpui_kit::test]
fn the_keys_act_on_the_deepest_level_also_when_the_pointer_opened_it(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.click(100., 135., cx);
    fix.move_to(300., 163., cx);
    fix.rest(260, cx);
    assert_eq!(fix.shown(cx).len(), 3);
    assert!(fix.shown(cx)[2].iter().all(|row| !row.highlighted));
    fix.key("down", cx);
    assert_eq!(fix.highlighted(cx), [(2, 0)]);
    fix.key("enter", cx);
    assert_eq!(fix.used(cx), [vec![0, 1, 0]]);
}
