//! The preview tab: one per panel, the first after the pinned ones, replaced there,
//! cleared by `keep` and by its close; a new tab goes right of the active one, never before the preview.
use layout::Layout;

mod common;
use common::*;

/// Panel with tabs 1, 2, 3 whose active tab is 1 (index 0).
fn abc_active_first() -> (Layout, layout::PanelId) {
    let mut l = Layout::new();
    let p = l.open_at(EDIT, i(1), Home::Below);
    l.add_item(p, i(2));
    l.add_item(p, i(3));
    assert!(l.set_active(p, i(1)));
    (l, p)
}

// Breaks: the preview put beside the active tab instead of first (a bug); no activation (a bug).
#[test]
fn the_first_preview_goes_first_and_is_active() {
    let (mut l, p) = abc_active_first();
    assert_eq!(l.replace_preview(p, i(10)), None, "nothing to replace");
    let panel = l.panel(p).unwrap();
    assert_eq!(panel.items(), &[i(10), i(1), i(2), i(3)]);
    assert_eq!(panel.preview(), Some(i(10)));
    assert_eq!(panel.active_item(), i(10));
    check_invariants(&l);
}

// Breaks: a second preview added beside the first (two preview tabs); the replacement jumping to the end; the
// replaced item left in `items`; the replaced item not returned (the frame could not close it). All bugs.
#[test]
fn a_second_preview_replaces_the_first_at_its_index_and_returns_it() {
    let (mut l, p) = abc_active_first();
    l.replace_preview(p, i(10));
    l.set_active(p, i(3));
    assert_eq!(l.replace_preview(p, i(11)), Some(i(10)));
    let panel = l.panel(p).unwrap();
    assert_eq!(panel.items(), &[i(11), i(1), i(2), i(3)], "first, others in order, the old one gone");
    assert_eq!(panel.preview(), Some(i(11)));
    assert_eq!(panel.active_item(), i(11));
    assert_eq!(l.item_count(EDIT), 4);
}

// Breaks: the preview kept as an index, so closing an earlier tab moves the replacement onto the wrong tab (bug).
#[test]
fn the_replacement_follows_the_preview_when_tabs_before_it_close() {
    let (mut l, p) = abc_active_first();
    l.replace_preview(p, i(10));
    l.close_item(i(1)).unwrap();
    assert_eq!(l.panel(p).unwrap().preview(), Some(i(10)), "closing another tab keeps the preview");
    assert_eq!(l.replace_preview(p, i(11)), Some(i(10)));
    assert_eq!(l.panel(p).unwrap().items(), &[i(11), i(2), i(3)]);
}

// Breaks: `keep` not clearing the mark (a later click would replace a kept tab); `keep` of an ordinary tab or an
// unknown item answering true. Bugs.
#[test]
fn keep_turns_the_preview_into_an_ordinary_tab() {
    let (mut l, p) = abc_active_first();
    l.replace_preview(p, i(10));
    assert!(!l.keep(i(2)), "an ordinary tab is no preview");
    assert!(!l.keep(i(99)), "an unknown item");
    assert!(l.keep(i(10)));
    assert_eq!(l.panel(p).unwrap().preview(), None);
    assert!(!l.keep(i(10)), "already kept");
    assert_eq!(l.replace_preview(p, i(11)), None, "no preview to replace: the kept tab stays");
    assert_eq!(l.panel(p).unwrap().items(), &[i(11), i(10), i(1), i(2), i(3)], "the next preview at the left of the kept one");
}

// Breaks: a stale mark after the preview closes, so the next preview removes an ordinary tab (bug).
#[test]
fn closing_the_preview_clears_the_mark() {
    let (mut l, p) = abc_active_first();
    l.replace_preview(p, i(10));
    l.close_item(i(10)).unwrap();
    assert_eq!(l.panel(p).unwrap().preview(), None);
    assert_eq!(l.panel(p).unwrap().items(), &[i(1), i(2), i(3)]);
    assert_eq!(l.replace_preview(p, i(11)), None);
    assert_eq!(l.panel(p).unwrap().items().len(), 4, "nothing was replaced");
}

// Breaks: no validation of an item that exists (a duplicate id in two tabs) or of an unknown panel. Bug.
#[test]
fn replace_preview_refuses_an_existing_item_or_an_unknown_panel() {
    let (mut l, p) = abc_active_first();
    l.replace_preview(p, i(10));
    assert_eq!(l.replace_preview(p, i(2)), None);
    assert_eq!(l.replace_preview(unknown_panel(), i(50)), None);
    let panel = l.panel(p).unwrap();
    assert_eq!(panel.items(), &[i(10), i(1), i(2), i(3)], "nothing changed");
    assert_eq!(panel.preview(), Some(i(10)));
    assert_eq!(l.item_count(EDIT), 4);
}

// Breaks: insertion at the end (append), or the active index not following the insertion (wrong tab active). Bugs.
#[test]
fn insert_item_puts_the_tab_right_of_the_active_one_and_focuses_it() {
    let (mut l, p) = abc_active_first();
    assert!(l.insert_item(p, i(9)));
    let panel = l.panel(p).unwrap();
    assert_eq!(panel.items(), &[i(1), i(9), i(2), i(3)]);
    assert_eq!(panel.active_item(), i(9));
    assert_eq!(l.focus(), Some((p, i(9))));
    assert!(l.insert_item(p, i(8)), "right of the new active tab");
    assert_eq!(l.panel(p).unwrap().items(), &[i(1), i(9), i(8), i(2), i(3)]);
    assert!(!l.insert_item(p, i(2)), "an existing item");
    assert!(!l.insert_item(unknown_panel(), i(70)));
    assert_eq!(l.item_count(EDIT), 5);
    check_invariants(&l);
}

// Breaks: an off-by-one when the active tab is the last (the tab lost or placed before it). Bug.
#[test]
fn insert_item_after_the_last_active_tab_is_an_append() {
    let mut l = Layout::new();
    let p = l.open_at(EDIT, i(1), Home::Below);
    l.add_item(p, i(2));
    assert!(l.insert_item(p, i(3)));
    assert_eq!(l.panel(p).unwrap().items(), &[i(1), i(2), i(3)]);
}

// Breaks: insert_item stealing the focus for a hidden panel (a hidden panel takes no focus). Bug.
#[test]
fn insert_item_in_a_hidden_panel_leaves_the_focus() {
    let mut l = Layout::new();
    let t = l.open_at(TERM, i(1), Home::Below);
    let e = l.open_at(EDIT, i(2), Home::Below);
    l.hide(e);
    assert!(l.insert_item(e, i(3)));
    assert_eq!(l.focus(), Some((t, i(1))));
    assert_eq!(l.panel(e).unwrap().items(), &[i(2), i(3)]);
}

// Breaks: add_item changed to insert (add_item keeps appending). Bug.
#[test]
fn add_item_still_appends_after_an_earlier_active_tab() {
    let (mut l, p) = abc_active_first();
    assert!(l.add_item(p, i(9)));
    assert_eq!(l.panel(p).unwrap().items(), &[i(1), i(2), i(3), i(9)]);
}

// Breaks: `mark_preview` marking nothing (a panel opened for a preview would hold an ordinary tab, so
// the next preview lands beside it); answering true for an unknown or already marked item. Bugs.
#[test]
fn mark_preview_makes_an_item_of_a_new_panel_the_preview_that_the_next_one_replaces() {
    let mut l = Layout::new();
    let p = l.open_at(EDIT, i(1), Home::Below);
    assert!(!l.mark_preview(i(99)), "an unknown item");
    assert!(l.mark_preview(i(1)));
    assert_eq!(l.panel(p).unwrap().preview(), Some(i(1)));
    assert!(!l.mark_preview(i(1)), "already the preview");
    assert_eq!(l.replace_preview(p, i(2)), Some(i(1)));
    assert_eq!(l.panel(p).unwrap().items(), &[i(2)]);
}

// Break (bug): mark a pin as the replaceable preview, or allow an ordinary close to remove the last pin.
#[test]
fn pinned_items_survive_preview_replacement_and_the_last_ordinary_close() {
    let mut l = Layout::new();
    let p = l.open_pinned(EDIT, i(1), Home::Below);
    assert!(l.insert_pinned(p, i(2)));
    assert!(!l.mark_preview(i(2)));
    assert!(l.set_active(p, i(1)));
    assert_eq!(l.replace_preview(p, i(3)), None);
    assert_eq!(l.replace_preview(p, i(4)), Some(i(3)));
    assert_eq!(l.panel(p).unwrap().items(), [i(1), i(2), i(4)]);
    assert!(l.close_item(i(4)).is_some());
    assert!(l.close_item(i(1)).is_none());
    assert!(l.close_item(i(2)).is_none());
    assert_eq!(l.panel(p).unwrap().items(), [i(1), i(2)]);
}

/// Tabs 1, 2, 3 (after a pinned 50 when `pinned`), with 10 as the preview when `previewed`; `active` is active.
fn tabs(pinned: bool, previewed: bool, active: u32) -> (Layout, layout::PanelId) {
    let mut l = Layout::new();
    let p = l.open_at(EDIT, i(1), Home::Below);
    l.add_item(p, i(2));
    l.add_item(p, i(3));
    if pinned {
        l.insert_pinned(p, i(50));
    }
    if previewed {
        l.replace_preview(p, i(10));
    }
    assert!(l.set_active(p, i(active)));
    (l, p)
}

/// `[50?, first.., rest..]` as item ids.
fn order(pinned: bool, rest: &[u32]) -> Vec<layout::ItemId> {
    pinned.then_some(50).into_iter().chain(rest.iter().copied()).map(i).collect()
}

// Breaks (bug): the preview or the active mark left on a place instead of its item; an ordinary tab before the preview.
#[test]
fn every_operation_keeps_the_preview_first_after_the_pinned_tabs() {
    for pinned in [false, true] {
        for active in [1, 2, 3, 10, 50] {
            let what = format!("pinned {pinned}, active {active}");
            if active == 50 && !pinned {
                continue;
            }

            if active != 10 {
                let (mut l, p) = tabs(pinned, false, active);
                l.replace_preview(p, i(11));
                let panel = l.panel(p).unwrap();
                assert_eq!(panel.items(), order(pinned, &[11, 1, 2, 3]), "replace without one: {what}");
                assert_eq!((panel.preview(), panel.active_item()), (Some(i(11)), i(11)), "{what}");

                let (mut l, p) = tabs(pinned, false, active);
                assert!(l.mark_preview(i(2)));
                let panel = l.panel(p).unwrap();
                assert_eq!(panel.items(), order(pinned, &[2, 1, 3]), "mark: {what}");
                assert_eq!((panel.preview(), panel.active_item()), (Some(i(2)), i(active)), "{what}");
            }

            let (mut l, p) = tabs(pinned, true, active);
            l.replace_preview(p, i(11));
            let panel = l.panel(p).unwrap();
            assert_eq!(panel.items(), order(pinned, &[11, 1, 2, 3]), "replace: {what}");
            assert_eq!((panel.preview(), panel.active_item()), (Some(i(11)), i(11)), "{what}");

            let (mut l, p) = tabs(pinned, true, active);
            assert!(l.insert_item(p, i(9)));
            let panel = l.panel(p).unwrap();
            let expected: &[u32] = match active {
                2 => &[10, 1, 2, 9, 3],
                3 => &[10, 1, 2, 3, 9],
                1 => &[10, 1, 9, 2, 3],
                _ => &[10, 9, 1, 2, 3],
            };
            assert_eq!(panel.items(), order(pinned, expected), "insert: {what}");
            assert_eq!((panel.preview(), panel.active_item()), (Some(i(10)), i(9)), "{what}");

            let (mut l, p) = tabs(pinned, true, active);
            assert!(l.add_item(p, i(9)));
            assert_eq!(l.panel(p).unwrap().items(), order(pinned, &[10, 1, 2, 3, 9]), "open: {what}");

            let (mut l, p) = tabs(pinned, true, active);
            assert!(l.move_item(i(3), p, 0));
            let panel = l.panel(p).unwrap();
            assert_eq!(panel.items(), order(pinned, &[10, 3, 1, 2]), "move to the start: {what}");
            assert_eq!((panel.preview(), panel.active_item()), (Some(i(10)), i(3)), "{what}");

            let (mut l, p) = tabs(pinned, true, active);
            assert!(l.move_item(i(10), p, 0));
            assert_eq!(l.panel(p).unwrap().preview(), Some(i(10)), "a preview moved onto its own place: {what}");
            assert_eq!(l.panel(p).unwrap().items(), order(pinned, &[10, 1, 2, 3]), "{what}");

            let (mut l, p) = tabs(pinned, true, active);
            assert!(l.move_item(i(10), p, 2 + usize::from(pinned)));
            let panel = l.panel(p).unwrap();
            assert_eq!(panel.items(), order(pinned, &[1, 2, 10, 3]), "the preview moved elsewhere: {what}");
            assert_eq!((panel.preview(), panel.active_item()), (None, i(10)), "it is ordinary there: {what}");
        }
    }
}

// Breaks (bug): a pinned tab added to a panel with a preview goes behind it.
#[test]
fn a_pinned_tab_added_later_goes_before_the_preview() {
    let (mut l, p) = tabs(false, true, 10);
    assert!(l.insert_pinned(p, i(50)));
    assert_eq!(l.panel(p).unwrap().items(), order(true, &[10, 1, 2, 3]));
}

// Breaks (bug): a tab moved from another panel lands before the preview of the one it comes to.
#[test]
fn a_tab_from_another_panel_lands_after_the_preview() {
    let (mut l, p) = tabs(false, true, 10);
    l.open_at(EDIT, i(20), Home::Below);
    assert!(l.move_item(i(20), p, 0));
    assert_eq!(l.panel(p).unwrap().items(), order(false, &[10, 20, 1, 2, 3]));
}
