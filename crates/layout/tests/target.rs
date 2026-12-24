//! The target panel and the last active panel per kind.
use layout::{Axis, Home, Layout, SavedNode, SavedPanel, Target};

mod common;
use common::*;

// Breaks: focused_before pruned wrongly, so the answer is a closed panel; a hidden panel dropped from the answer
// before it closes. Bugs.
#[test]
fn the_last_active_panel_of_a_kind() {
    let mut l = Layout::new();
    assert_eq!(l.last_active(EDIT), None);
    let a = l.open_at(EDIT, i(1), Home::Below);
    let b = l.open_at(TERM, i(2), Home::Below);
    let c = l.open_at(EDIT, i(3), Home::Below);
    assert_eq!((l.last_active(EDIT), l.last_active(TERM)), (Some(c), Some(b)));
    assert!(l.close_item(i(3)).unwrap().panel_removed);
    assert_eq!(l.last_active(EDIT), Some(a), "the closed panel is gone from the answer");
    l.hide(a);
    assert_eq!(l.last_active(EDIT), Some(a), "a hidden panel stays the answer");
    l.close_item(i(1)).unwrap();
    assert_eq!(l.last_active(EDIT), None);
}

// Breaks: the first panel of the kind taken instead of the one active last. Bug.
#[test]
fn another_kind_active_gives_the_kind_s_panel_active_last() {
    let mut l = Layout::new();
    let e1 = l.open_at(EDIT, i(1), Home::Below);
    let e2 = l.open_at(EDIT, i(2), Home::Below);
    l.open_at(TERM, i(3), Home::Below);
    assert_eq!(l.target(EDIT, Home::Above), Target::Panel(e2));
    l.focus_item(e1, i(1));
    l.open_at(TERM, i(4), Home::Below);
    assert_eq!(l.target(EDIT, Home::Above), Target::Panel(e1));
}

// Breaks: a new Editor panel made while a hidden one exists (a second Editor panel after Hide). Bug.
#[test]
fn a_hidden_panel_is_named_as_hidden_not_replaced_by_a_new_one() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    let e = l.open_at(EDIT, i(2), Home::Above);
    l.hide(e);
    assert_eq!(l.target(EDIT, Home::Above), Target::Hidden(e));
    assert!(l.show(e));
    assert_eq!(l.target(EDIT, Home::Above), Target::Panel(e), "shown again: the panel itself");
}

// Breaks: the home the caller names lost (a New target carrying the wrong or a default side); no panel at all
// answering a panel or no room. Bugs.
#[test]
fn no_panel_of_the_kind_gives_a_new_one_at_the_callers_home() {
    let mut l = Layout::new();
    assert_eq!(l.target(EDIT, Home::Above), Target::New { home: Home::Above });
    assert_eq!(l.target(EDIT, Home::Below), Target::New { home: Home::Below });
    l.open_at(TERM, i(1), Home::Below);
    assert_eq!(l.target(EDIT, Home::Above), Target::New { home: Home::Above });
    assert_eq!(l.target(EDIT, Home::Below), Target::New { home: Home::Below });
}

// Breaks: hide moving the focus to the successor without recording it, so a hidden panel stays the
// last active one and the target names it while a shown panel of the kind exists. Bug.
#[test]
fn the_successor_of_a_hidden_panel_becomes_the_last_active() {
    let mut l = Layout::new();
    let e1 = l.open_at(EDIT, i(1), Home::Below);
    let e2 = l.open_at(EDIT, i(2), Home::Below);
    assert!(l.hide(e2));
    l.open_at(TERM, i(3), Home::Below);
    assert_eq!(l.target(EDIT, Home::Above), Target::Panel(e1), "E1 took the focus when E2 hid");
}

// Breaks (bug): after a restart an item opens a second panel of its kind beside the one that came back without the focus.
#[test]
fn a_panel_that_came_back_without_the_focus_is_the_target() {
    let panel = |kind, item, hidden, focused| {
        SavedNode::Panel(SavedPanel { kind, items: vec![i(item)], active: 0, hidden, focused })
    };
    for hidden in [false, true] {
        let children = vec![(panel(EDIT, 1, false, true), 0.5), (panel(TERM, 2, hidden, false), 0.5)];
        let l = Layout::rebuild(&SavedNode::Split { axis: Axis::Column, children });
        let there = l.panels_of(TERM)[0];
        let wanted = if hidden { Target::Hidden(there) } else { Target::Panel(there) };
        assert_eq!(l.target(TERM, Home::Below), wanted);
    }
}
