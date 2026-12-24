//! Rows that change, disabled rows, using a row, the depth, the press rule of the menu's owner.

use super::*;

fn three(second: MenuRow) -> Vec<MenuRow> {
    vec![MenuRow::new("x"), second, MenuRow::new("z")]
}

// Break: a stale highlight on a row that became disabled; the pointer resting on a dead row highlighting it; Down
// then not starting from the first enabled row.
#[gpui_kit::test]
fn a_highlighted_row_that_becomes_disabled_loses_the_highlight_and_down_goes_to_the_first_enabled(
    cx: &mut TestAppContext,
) {
    let fix = menu_with((1280., 800.), CLICK_AT, Opening::Keyboard, three(MenuRow::new("y")), cx);
    fix.key("down", cx);
    assert_eq!(fix.highlighted(cx), [(0, 1)]);
    fix.set_rows(three(MenuRow::new("y").disabled("claude not found")), cx);
    let shown = fix.shown(cx);
    assert_eq!(shown[0][1].reason.as_deref(), Some("claude not found"), "changed in place");
    assert!(!shown[0][1].enabled);
    assert!(fix.highlighted(cx).is_empty(), "nothing is highlighted");
    fix.move_to(100., 163., cx);
    assert!(fix.highlighted(cx).is_empty(), "the pointer resting on the dead row gives none");
    fix.key("down", cx);
    assert_eq!(fix.highlighted(cx), [(0, 0)], "the first enabled row, not the next after y");
}

// Break: a disabled row's children opened, or its reason not shown (a bug).
#[gpui_kit::test]
fn a_disabled_row_with_children_shows_its_reason_and_opens_nothing(cx: &mut TestAppContext) {
    let rows = vec![MenuRow::new("P").disabled("not here").with_children(vec![MenuRow::new("c")]), MenuRow::new("Q")];
    let fix = menu_at(CLICK_AT, rows, cx);
    let row = fix.shown(cx)[0][0].clone();
    assert_eq!((row.reason.as_deref(), row.enabled, row.has_children), (Some("not here"), false, true));
    fix.click(100., 135., cx);
    fix.rest(400, cx);
    assert_eq!(fix.shown(cx).len(), 1, "a click and a rest open nothing");
    assert!(fix.events(cx).is_empty() && fix.is_open(cx));
    let keyed = menu_with(
        (1280., 800.),
        CLICK_AT,
        Opening::Keyboard,
        vec![MenuRow::new("P").disabled("not here").with_children(vec![MenuRow::new("c")]), MenuRow::new("Q")],
        cx,
    );
    assert_eq!(keyed.highlighted(cx), [(0, 1)], "the keyboard skips it");
    keyed.key("up", cx);
    keyed.key("right", cx);
    assert_eq!(keyed.shown(cx).len(), 1);
}

// Break: a click on a leaf not closing every level or emitting twice; a path from a snapshot taken at the open
// (a row inserted since is now above the clicked one).
#[gpui_kit::test]
fn using_a_leaf_closes_the_menu_and_emits_its_path_against_the_rows_given_now(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.click(100., 135., cx);
    let inserted = vec![MenuRow::new("Terminal").with_children(vec![
        MenuRow::new("Inserted"),
        MenuRow::new("New Window"),
        MenuRow::new("Claude").with_children(vec![MenuRow::new("Continue"), MenuRow::new("New")]),
    ])];
    fix.set_rows(inserted, cx);
    fix.click(300., 163., cx);
    assert_eq!(fix.used(cx), [vec![0, 1]], "the row now second is New Window");
    assert!(!fix.is_open(cx));
}

// Break: an act on a disabled row, or the menu closing on its click (a bug).
#[gpui_kit::test]
fn a_click_on_a_disabled_row_emits_nothing_and_the_menu_stays(cx: &mut TestAppContext) {
    let rows = vec![MenuRow::new("a").disabled("why"), MenuRow::new("b")];
    let fix = menu_at(CLICK_AT, rows, cx);
    assert_eq!(fix.shown(cx)[0][0].reason.as_deref(), Some("why"));
    fix.click(100., 135., cx);
    fix.key("enter", cx);
    assert!(fix.events(cx).is_empty());
    assert!(fix.is_open(cx));
    assert!(fix.highlighted(cx).is_empty());
}

// Break: MAX_DEPTH not enforced: a fourth level opening (a bug: the view takes 3).
#[gpui_kit::test]
fn a_fourth_level_never_opens(cx: &mut TestAppContext) {
    let deep = vec![MenuRow::new("A").with_children(vec![MenuRow::new("B").with_children(vec![
        MenuRow::new("C").with_children(vec![MenuRow::new("D").with_children(vec![MenuRow::new("E")])]),
    ])])];
    let fix = menu_at(CLICK_AT, deep, cx);
    fix.click(100., 135., cx);
    fix.click(300., 135., cx);
    assert_eq!(fix.shown(cx).len(), 3);
    fix.click(500., 135., cx);
    fix.rest(400, cx);
    assert_eq!(fix.shown(cx).len(), 3, "C has children and stays closed");
    fix.keys(&["right", "enter"], cx);
    assert_eq!(fix.shown(cx).len(), 3);
    assert!(fix.events(cx).is_empty());
}

// Break: the view closing itself on a press outside, where the owner decides (a bug: the strip's reopen).
#[gpui_kit::test]
fn the_owner_decides_a_press_outside_every_level(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.click(100., 135., cx);
    assert_eq!(fix.asked(), 0, "a press inside a level is not asked");
    fix.answer_outside(Outside::Stay);
    fix.press(900., 600., cx);
    assert_eq!(fix.asked(), 1);
    assert!(fix.is_open(cx) && fix.events(cx).is_empty(), "the menu's owner answered stay");
    fix.answer_outside(Outside::Close);
    fix.press(900., 600., cx);
    assert_eq!(fix.asked(), 2);
    assert_eq!(fix.events(cx), [MenuEvent::Closed]);
    assert!(!fix.is_open(cx));
    assert!(fix.owner_has_focus(cx), "the focus is back");
}

// Break: a menu that stays open when the window loses its activation (a bug).
#[gpui_kit::test]
fn losing_the_windows_activation_closes_the_menu(cx: &mut TestAppContext) {
    let fix = menu_at(CLICK_AT, terminal_rows(), cx);
    fix.deactivate(cx);
    assert_eq!(fix.events(cx), [MenuEvent::Closed]);
}

// Break: a level that widens while open re-decides its side (flips to the left) or is left crossing the margin
// (a bug: the menu keeps the anchored edge and pushes it 8 px inside). Window 1000, level 1 at 500..700, level 2 opens
// on the right at 699..899. A label of 40 to 60 characters makes it about 320 to 440 wide: it no longer fits on the
// right (needs <= 293) but would fit on the left (<= 493). Flipped, it would cover x 350 (about 100..501) and the
// pointer there would highlight its first row; kept on the right and pushed inside it ends at 992 and covers x 950.
#[gpui_kit::test]
fn a_level_that_widens_while_open_stays_on_its_side_and_is_pushed_inside(cx: &mut TestAppContext) {
    let rows =
        |first: String| vec![MenuRow::new("Terminal").with_children(vec![MenuRow::new(first), MenuRow::new("Claude")])];
    for length in [40, 50, 60] {
        let fix = menu_with((1000., 800.), (500., 116.), Opening::Pointer, rows("New Window".into()), cx);
        fix.click(600., 135., cx);
        assert_eq!(fix.shown(cx).len(), 2);
        fix.move_to(750., 163., cx);
        assert_eq!(fix.highlighted(cx), [(1, 1)]);
        fix.set_rows(rows("n".repeat(length)), cx);
        fix.move_to(350., 135., cx);
        assert_eq!(fix.highlighted(cx), [(1, 1)], "{length} characters: nothing of level 2 is at x 350");
        if length == 60 {
            fix.move_to(950., 135., cx);
            assert_eq!(fix.highlighted(cx), [(1, 0)], "pushed inside on the right");
        }
    }
}
