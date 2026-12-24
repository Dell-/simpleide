use layout::{ItemId, Layout};

mod common;
use common::*;

#[test]
fn closing_the_last_item_removes_the_panel_and_leaves_the_empty_state() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    let out = l.close_item(i(1)).unwrap();
    assert!(out.panel_removed);
    assert_eq!(out.focus, None);
    assert_eq!(l.shown_tree(), None);
    assert_eq!(l.kind_state(TERM), layout::KindState::Absent);
    assert_eq!(l.item_count(TERM), 0);
    assert_eq!(l.focus(), None);
}

#[test]
fn closing_the_focused_tab_focuses_the_one_to_its_right_else_left() {
    let mut l = Layout::new();
    let p = l.open_at(TERM, i(1), Home::Below);
    l.add_item(p, i(2));
    l.add_item(p, i(3));
    assert!(l.focus_item(p, i(2)));
    let out = l.close_item(i(2)).unwrap();
    assert!(!out.panel_removed);
    assert_eq!(out.focus, Some((p, i(3))));
    assert_eq!(l.close_item(i(3)).unwrap().focus, Some((p, i(1))));
    assert_eq!(l.focus(), Some((p, i(1))));
}

#[test]
fn a_shell_ending_in_an_unfocused_panel_keeps_the_focus() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), layout::Axis::Row).unwrap();
    l.add_item(a, i(3));
    assert!(l.focus_item(b, i(2)));
    let out = l.close_item(i(1)).unwrap();
    assert_eq!(out.focus, Some((b, i(2))));
    assert_eq!(l.panel(a).unwrap().active_item(), i(3));
}

#[test]
fn removing_the_focused_panel_focuses_the_next_shown_panel_else_the_previous() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), layout::Axis::Row).unwrap();
    let c = l.split(b, i(3), layout::Axis::Row).unwrap();
    assert!(l.focus_item(b, i(2)));
    assert_eq!(l.close_item(i(2)).unwrap().focus, Some((c, i(3))));
    assert_eq!(l.close_item(i(3)).unwrap().focus, Some((a, i(1))));
}

#[test]
fn removing_a_panel_skips_hidden_neighbours_when_moving_focus() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), layout::Axis::Row).unwrap();
    let c = l.split(b, i(3), layout::Axis::Row).unwrap();
    assert!(l.hide(c));
    assert!(l.focus_item(b, i(2)));
    assert_eq!(l.close_item(i(2)).unwrap().focus, Some((a, i(1))));
}

#[test]
fn closing_an_unknown_item_is_none() {
    let mut l = Layout::new();
    l.open_at(TERM, ItemId(1), Home::Below);
    assert_eq!(l.close_item(ItemId(9)), None);
    assert!(!l.add_item(unknown_panel(), ItemId(5)));
    let only = l.panels_of(TERM)[0];
    assert!(!l.add_item(only, ItemId(1)), "an item lives in one panel");
}

// Break (bug): append a pin to ordinary items, or insert an ordinary item between already pinned items.
#[test]
fn pinned_items_keep_the_first_prefix_even_when_the_first_pin_is_active() {
    let mut l = Layout::new();
    let p = l.open_pinned(TERM, i(1), Home::Below);
    assert!(l.add_item(p, i(3)));
    assert!(l.insert_pinned(p, i(2)));
    assert!(l.set_active(p, i(1)));
    assert!(l.insert_item(p, i(4)));
    assert_eq!(l.panel(p).unwrap().items(), [i(1), i(2), i(4), i(3)]);
}

// Break (bug): a move accepts a pinned source or inserts an ordinary item before a pinned destination item.
#[test]
fn a_move_protects_pins_and_clamps_the_destination_index() {
    let mut l = Layout::new();
    let to = l.open_pinned(TERM, i(1), Home::Below);
    assert!(l.insert_pinned(to, i(2)));
    let from = l.open_pinned(TERM, i(3), Home::Below);
    let ordinary = l.open_at(TERM, i(4), Home::Below);
    let focus = l.focus();
    assert!(!l.move_item(i(3), to, 0));
    assert_eq!(l.focus(), focus);
    assert_eq!(l.panel(from).unwrap().items(), [i(3)]);
    assert!(l.move_item(i(4), to, 0));
    assert_eq!(l.panel(to).unwrap().items(), [i(1), i(2), i(4)]);
    assert!(l.panel(ordinary).is_none(), "ordinary empty source panel closes");
}

// Break (bug): a tab moved right lands one place off, or the active or preview mark stays on a place and not on its item.
#[test]
fn a_move_inside_a_panel_takes_each_item_to_each_place_and_its_marks_go_with_it() {
    for from in 0..4 {
        for to in 0..=5 {
            let mut l = Layout::new();
            let p = l.open_at(TERM, i(1), Home::Below);
            l.add_item(p, i(2));
            l.add_item(p, i(3));
            l.replace_preview(p, i(4));
            let mut expected = vec![i(4), i(1), i(2), i(3)];
            let moved = expected.remove(from);
            // The preview stays first: another tab goes no further left, and the preview moved away is one no more.
            let at = to.clamp(usize::from(moved != i(4)), expected.len());
            expected.insert(at, moved);
            let preview = (moved != i(4) || at == 0).then_some(i(4));
            assert!(l.move_item(moved, p, to));
            let panel = l.panel(p).unwrap();
            assert_eq!(panel.items(), expected, "{from} to {to}");
            assert_eq!((panel.active_item(), panel.preview()), (moved, preview), "{from} to {to}");
        }
    }
}
