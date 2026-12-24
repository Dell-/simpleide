use layout::{Axis, Layout, Shown};

mod common;
use common::*;

fn vec_approx(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| approx(*x, *y))
}

#[test]
fn a_second_panel_opens_below_with_a_third_of_the_height() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.open_at(EDIT, i(2), Home::Below);
    match l.shown_tree().unwrap() {
        Shown::Split { axis, children, .. } => {
            assert_eq!(axis, Axis::Column);
            assert_eq!(children[0].node, Shown::Panel(a));
            assert_eq!(children[1].node, Shown::Panel(b));
        }
        other => panic!("{other:?}"),
    }
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0, 1.0 / 3.0]));
    assert_eq!(l.focus(), Some((b, i(2))));
}

#[test]
fn a_third_panel_opened_below_scales_the_others() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    l.open_at(EDIT, i(2), Home::Below);
    l.open_at(TERM, i(3), Home::Below);
    let shares = root_shares(&l);
    assert_eq!(shares.len(), 3);
    assert!(approx(shares[2], 1.0 / 3.0) && approx(shares.iter().sum::<f32>(), 1.0));
}

#[test]
fn split_puts_a_same_kind_panel_after_the_source_with_half_its_share_and_focuses_it() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    assert_eq!(l.panel(b).unwrap().kind(), TERM);
    assert_eq!(l.focus(), Some((b, i(2))));
    assert_eq!(l.panels_of(TERM), vec![a, b]);
    assert!(vec_approx(&root_shares(&l), &[0.5, 0.5]));
    assert!(matches!(l.shown_tree(), Some(Shown::Split { axis: Axis::Row, .. })));
}

#[test]
fn split_along_the_parents_axis_halves_only_the_source_share() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    l.open_at(EDIT, i(2), Home::Below);
    l.split(a, i(3), Axis::Column).unwrap();
    assert!(vec_approx(&root_shares(&l), &[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0]));
}

#[test]
fn split_across_the_parents_axis_nests_a_split() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    l.open_at(EDIT, i(2), Home::Below);
    let c = l.split(a, i(3), Axis::Row).unwrap();
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0, 1.0 / 3.0]));
    let Some(Shown::Split { children, .. }) = l.shown_tree() else { panic!() };
    let Shown::Split { axis, children: inner, .. } = &children[0].node else { panic!("not nested") };
    assert_eq!(*axis, Axis::Row);
    assert_eq!((&inner[0].node, &inner[1].node), (&Shown::Panel(a), &Shown::Panel(c)));
}

#[test]
fn split_refuses_unknown_source_and_existing_item() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    assert_eq!(l.split(a, i(1), Axis::Row), None);
    assert_eq!(l.split(unknown_panel(), i(2), Axis::Row), None);
}

fn three_columns() -> (Layout, [layout::PanelId; 3]) {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let c = l.split(b, i(3), Axis::Row).unwrap();
    // shares .5 .25 .25
    (l, [a, b, c])
}

#[test]
fn hiding_gives_the_share_to_the_siblings_in_proportion_and_showing_takes_it_back() {
    let (mut l, [a, b, _]) = three_columns();
    assert!(vec_approx(&root_shares(&l), &[0.5, 0.25, 0.25]));
    l.hide(a);
    assert!(vec_approx(&root_shares(&l), &[0.5, 0.5]));
    l.show(a);
    assert!(vec_approx(&root_shares(&l), &[0.5, 0.25, 0.25]));
    l.hide(b);
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0, 1.0 / 3.0]));
}

#[test]
fn a_split_with_one_shown_child_is_replaced_by_it() {
    let (mut l, [a, b, c]) = three_columns();
    l.hide(b);
    l.hide(c);
    assert_eq!(l.shown_tree(), Some(Shown::Panel(a)));
    l.show(c);
    let Some(Shown::Split { children, .. }) = l.shown_tree() else { panic!() };
    assert_eq!(children.iter().map(|c| c.index).collect::<Vec<_>>(), vec![0, 2], "full-split indexes");
}

#[test]
fn removing_a_panel_gives_its_share_away_and_forgets_its_place() {
    let (mut l, [_, b, _]) = three_columns();
    assert!(l.close_item(i(2)).unwrap().panel_removed);
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0, 1.0 / 3.0]));
    assert_eq!(l.panel(b), None);
}

#[test]
fn removing_a_hidden_leaf_hands_its_share_to_all_siblings() {
    let (mut l, [_, b, _]) = three_columns();
    l.hide(b);
    l.close_item(i(2));
    l.show_all(TERM);
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0, 1.0 / 3.0]));
}

#[test]
fn a_reopened_kind_takes_the_default_place_not_the_old_one() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    let e = l.open_at(EDIT, i(2), Home::Below);
    l.close_item(i(2));
    assert_eq!(l.panel(e), None);
    let e2 = l.open_at(EDIT, i(3), Home::Below);
    assert_ne!(e, e2, "panel ids are not reused");
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0, 1.0 / 3.0]));
}

fn dividers(l: &Layout) -> Vec<layout::Divider> {
    placed(l, 1000.0, 800.0).dividers.into_iter().map(|d| d.divider).collect()
}

#[test]
fn resize_moves_share_between_the_two_neighbours_only() {
    let (mut l, _) = three_columns();
    let d = dividers(&l);
    l.resize(&d[0], 0.1);
    assert!(vec_approx(&root_shares(&l), &[0.6, 0.15, 0.25]));
    l.resize(&d[0], -0.2);
    assert!(vec_approx(&root_shares(&l), &[0.4, 0.35, 0.25]));
}

#[test]
fn resize_keeps_both_neighbours_positive() {
    let (mut l, _) = three_columns();
    let d = dividers(&l);
    l.resize(&d[0], 5.0);
    let shares = root_shares(&l);
    assert!(shares.iter().all(|s| *s > 0.0));
    assert!(approx(shares.iter().sum::<f32>(), 1.0));
    assert!(approx(shares[2], 0.25));
}

#[test]
fn resize_across_a_hidden_child_moves_share_between_the_shown_neighbours() {
    let (mut l, [_, b, _]) = three_columns();
    l.hide(b);
    let d = dividers(&l);
    assert_eq!((d[0].before, d[0].after), (0, 2));
    l.resize(&d[0], 0.1);
    assert!(vec_approx(&root_shares(&l), &[2.0 / 3.0 + 0.1, 1.0 / 3.0 - 0.1]), "a fraction of the shown extent");
    l.show(b);
    assert!(approx(root_shares(&l)[1], 0.25), "the hidden share is untouched");
}

#[test]
fn equalize_gives_the_shown_children_equal_shares() {
    let (mut l, [_, b, _]) = three_columns();
    let d = dividers(&l);
    l.equalize(&d[0].path);
    assert!(vec_approx(&root_shares(&l), &[1.0 / 3.0; 3]));
    l.hide(b);
    l.resize(&dividers(&l)[0], 0.2);
    l.equalize(&dividers(&l)[0].path);
    assert!(vec_approx(&root_shares(&l), &[0.5, 0.5]));
    l.show(b);
    assert!(approx(root_shares(&l).iter().sum::<f32>(), 1.0));
}
