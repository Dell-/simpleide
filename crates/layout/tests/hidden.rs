use layout::{Axis, KindState, Layout};

mod common;
use common::*;

#[test]
fn hiding_keeps_the_items_and_drops_the_view() {
    let mut l = Layout::new();
    let p = l.open_at(TERM, i(1), Home::Below);
    l.add_item(p, i(2));
    assert!(l.hide(p));
    assert!(l.is_hidden(p));
    assert_eq!(l.kind_state(TERM), KindState::Hidden);
    assert_eq!(l.item_count(TERM), 2);
    assert_eq!(l.shown_tree(), None);
    assert_eq!(l.focus(), None);
    assert!(!l.hide(p), "already hidden");
}

#[test]
fn showing_returns_the_panel_focused() {
    let mut l = Layout::new();
    let p = l.open_at(TERM, i(1), Home::Below);
    l.hide(p);
    assert!(l.show(p));
    assert_eq!(l.kind_state(TERM), KindState::Focused);
    assert_eq!(l.focus(), Some((p, i(1))));
    assert!(!l.show(p), "already shown");
}

#[test]
fn kind_state_tells_absent_shown_focused_hidden() {
    let mut l = Layout::new();
    assert_eq!(l.kind_state(TERM), KindState::Absent);
    let t = l.open_at(TERM, i(1), Home::Below);
    let e = l.open_at(EDIT, i(2), Home::Below);
    assert_eq!(l.kind_state(EDIT), KindState::Focused);
    assert_eq!(l.kind_state(TERM), KindState::Shown);
    l.hide(t);
    assert_eq!(l.kind_state(TERM), KindState::Hidden);
    assert_eq!(l.kind_state(EDIT), KindState::Focused);
    l.hide(e);
    assert_eq!(l.kind_state(EDIT), KindState::Hidden);
}

#[test]
fn a_kind_with_one_shown_and_one_hidden_panel_is_shown() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    l.hide(b);
    assert_eq!(l.kind_state(TERM), KindState::Focused);
    l.open_at(EDIT, i(3), Home::Below);
    assert_eq!(l.kind_state(TERM), KindState::Shown);
}

#[test]
fn panels_of_lists_shown_in_reading_order_then_hidden_in_hide_order() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let c = l.split(b, i(3), Axis::Row).unwrap();
    let d = l.split(a, i(4), Axis::Column).unwrap();
    assert_eq!(l.panels_of(TERM), vec![a, d, b, c]);
    l.hide(c);
    l.hide(a);
    assert_eq!(l.panels_of(TERM), vec![d, b, c, a]);
    assert!(l.panels_of(EDIT).is_empty());
}

#[test]
fn hide_all_and_show_all_act_on_one_kind() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let e = l.open_at(EDIT, i(3), Home::Below);
    l.hide_all(TERM);
    assert!(l.is_hidden(a) && l.is_hidden(b) && !l.is_hidden(e));
    assert_eq!(l.focus(), Some((e, i(3))));
    l.show_all(TERM);
    assert!(!l.is_hidden(a) && !l.is_hidden(b));
    assert_eq!(l.focus(), Some((b, i(2))), "the last focused panel of the kind");
}

#[test]
fn show_all_focuses_the_last_focused_panel_of_the_kind() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    assert!(l.focus_item(a, i(1)));
    l.hide_all(TERM);
    assert_eq!(l.focus(), None);
    l.show_all(TERM);
    assert_eq!(l.focus(), Some((a, i(1))));
    l.hide_all(TERM);
    assert!(l.show(b));
    l.hide_all(TERM);
    l.show_all(TERM);
    assert_eq!(l.focus(), Some((b, i(2))));
}

#[test]
fn show_all_of_a_kind_with_nothing_hidden_keeps_the_focus() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    let e = l.open_at(EDIT, i(2), Home::Below);
    l.show_all(TERM);
    assert_eq!(l.focus(), Some((e, i(2))), "nothing was hidden, nothing comes back");
}

#[test]
fn hiding_or_removing_a_nested_panel_focuses_the_sibling_that_takes_its_space() {
    let build = || {
        let mut l = Layout::new();
        let a = l.open_at(TERM, i(1), Home::Below);
        let b = l.split(a, i(2), Axis::Row).unwrap();
        l.split(b, i(3), Axis::Row).unwrap();
        let d = l.split(a, i(4), Axis::Column).unwrap(); // Row[Column[a, d], b, c]
        (l, a, d)
    };
    let (mut l, a, d) = build();
    assert_eq!(l.focus(), Some((d, i(4))));
    l.hide(d);
    assert_eq!(l.focus(), Some((a, i(1))));
    let (mut l, a, _) = build();
    assert_eq!(l.close_item(i(4)).unwrap().focus, Some((a, i(1))));
}

#[test]
fn closing_the_last_item_of_a_hidden_panel_removes_it_and_the_kind_is_absent() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    l.hide(a);
    let out = l.close_item(i(1)).unwrap();
    assert!(out.panel_removed);
    assert_eq!(l.kind_state(TERM), KindState::Absent);
    assert!(!l.is_hidden(a));
    assert_eq!(l.panel(a), None);
}

#[test]
fn focus_item_needs_a_shown_panel() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    l.add_item(a, i(2));
    l.hide(a);
    assert!(!l.focus_item(a, i(1)));
    assert!(l.set_active(a, i(1)), "active tab may change while hidden");
    assert_eq!(l.panel(a).unwrap().active_item(), i(1));
}

// Breaks: `all_panels` groups by kind (the restart's rows would list every Terminal before every Editor), or lists the
// hidden panels first. A bug (panel order, whatever the kind).
#[test]
fn all_panels_are_the_shown_ones_in_reading_order_then_the_hidden_ones_across_kinds() {
    let mut l = Layout::new();
    let term = l.open_at(TERM, i(1), Home::Below);
    let edit = l.open_at(EDIT, i(2), Home::Below);
    let term_two = l.open_at(TERM, i(3), Home::Below);
    assert_eq!(l.all_panels(), vec![term, edit, term_two]);
    l.hide(edit);
    assert_eq!(l.all_panels(), vec![term, term_two, edit]);
}
