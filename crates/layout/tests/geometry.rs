use layout::geometry::{Rect, fits, fits_open, fits_show, fits_split};
use layout::{Axis, Layout, PanelId};

mod common;
use common::*;

fn rect_of(p: &layout::geometry::Placement, id: PanelId) -> Rect {
    p.panels.iter().find(|(q, _)| *q == id).unwrap().1
}

fn two_columns() -> (Layout, PanelId, PanelId) {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    (l, a, b)
}

#[test]
fn one_panel_fills_the_field_without_dividers() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let p = placed(&l, 800.0, 600.0);
    assert_eq!(rect_of(&p, a), Rect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 });
    assert!(p.dividers.is_empty());
    assert!(placed(&Layout::new(), 800.0, 600.0).panels.is_empty());
}

#[test]
fn shares_divide_the_space_left_after_the_one_pixel_lines() {
    let (l, a, b) = two_columns();
    let p = placed(&l, 801.0, 400.0);
    let (ra, rb) = (rect_of(&p, a), rect_of(&p, b));
    assert!(approx(ra.w, 400.0) && approx(rb.w, 400.0));
    assert!(approx(rb.x, 401.0));
    let d = &p.dividers[0];
    assert!(approx(d.line.x, 400.0) && approx(d.line.w, 1.0) && approx(d.line.h, 400.0));
}

#[test]
fn reading_order_is_the_tree_order() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let c = l.split(a, i(3), Axis::Column).unwrap();
    let ids: Vec<_> = placed(&l, 1000.0, 800.0).panels.iter().map(|(p, _)| *p).collect();
    assert_eq!(ids, vec![a, c, b]);
    assert_eq!(ids, l.panels_of(TERM));
}

#[test]
fn hiding_and_showing_returns_the_same_rectangle() {
    let (mut l, a, b) = two_columns();
    let c = l.split(b, i(3), Axis::Row).unwrap();
    let before = placed(&l, 1000.0, 600.0);
    l.hide(b);
    let during = placed(&l, 1000.0, 600.0);
    assert!(approx(rect_of(&during, a).w + rect_of(&during, c).w + 1.0, 1000.0));
    l.show(b);
    assert_eq!(placed(&l, 1000.0, 600.0), before);
}

#[test]
fn shrinking_keeps_shares_until_a_panel_reaches_its_minimum() {
    let (mut l, a, b) = two_columns();
    l.resize(&placed(&l, 1000.0, 400.0).dividers[0].divider, 0.3); // 0.8 / 0.2
    let wide = placed(&l, 2000.0, 400.0);
    assert!(approx(rect_of(&wide, b).w / rect_of(&wide, a).w, 0.25));
    let narrow = placed(&l, 600.0, 400.0);
    assert!(approx(rect_of(&narrow, b).w, 220.0), "held at the minimum");
    assert!(approx(rect_of(&narrow, a).w, 379.0));
    assert!(approx(rect_of(&narrow, b).x, 380.0));
}

#[test]
fn shift_stops_at_the_bounds_and_moves_the_line_where_asked() {
    let (mut l, a, _) = two_columns();
    let line_after = |l: &Layout, pos: f32| {
        let d = placed(l, 1000.0, 400.0).dividers.remove(0);
        (d.divider.clone(), d.shift(pos))
    };
    assert!(approx(line_after(&l, 499.5).1, 0.0), "where it is");
    let (d, delta) = line_after(&l, 300.0);
    l.resize(&d, delta);
    assert!(approx(rect_of(&placed(&l, 1000.0, 400.0), a).w, 300.0));
    let (d, delta) = line_after(&l, -50.0);
    l.resize(&d, delta);
    assert!(approx(rect_of(&placed(&l, 1000.0, 400.0), a).w, 220.0), "stopped at the minimum");
    let (d, delta) = line_after(&l, 5000.0);
    l.resize(&d, delta);
    assert!(approx(placed(&l, 1000.0, 400.0).dividers[0].line.x, 779.0), "stopped at the far minimum");
}

#[test]
fn a_divider_of_a_column_bounds_its_y() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    l.open_at(EDIT, i(2), Home::Below);
    let d = &placed(&l, 500.0, 801.0).dividers[0];
    assert_eq!(d.axis, Axis::Column);
    assert!(approx(d.min_pos, 140.0) && approx(d.max_pos, 801.0 - 141.0));
    assert!(approx(d.line.w, 500.0) && approx(d.line.h, 1.0));
}

#[test]
fn split_right_needs_both_halves_to_keep_the_minimum_width_and_split_down_the_minimum_height() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let ok = |axis, w, h| fits_split(&l, a, axis, field(w, h), 1.0, &min_size);
    assert!(ok(Axis::Row, 441.0, 340.0)); // 220 each
    assert!(!ok(Axis::Row, 440.0, 340.0)); // 219.5 < 220
    assert!(ok(Axis::Column, 440.0, 281.0)); // 140 each
    assert!(!ok(Axis::Column, 440.0, 280.0));
    assert!(ok(Axis::Row, 1000.0, 280.0));
    assert!(!ok(Axis::Column, 1000.0, 280.0));
}

#[test]
fn split_judges_the_source_panel_rectangle_not_the_field() {
    let (l, a, b) = two_columns();
    assert!(!fits_split(&l, a, Axis::Row, field(880.0, 340.0), 1.0, &min_size)); // 439 wide
    assert!(fits_split(&l, a, Axis::Column, field(880.0, 340.0), 1.0, &min_size));
    assert!(fits_split(&l, b, Axis::Row, field(1000.0, 340.0), 1.0, &min_size));
}

#[test]
fn split_fits_neither_axis_for_a_hidden_or_unknown_panel() {
    let (mut l, a, _) = two_columns();
    l.hide(a);
    for axis in [Axis::Row, Axis::Column] {
        assert!(!fits_split(&l, a, axis, field(1000.0, 800.0), 1.0, &min_size));
        assert!(!fits_split(&l, unknown_panel(), axis, field(1000.0, 800.0), 1.0, &min_size));
    }
}

#[test]
fn a_subtree_held_at_exactly_its_minimum_keeps_its_children_at_theirs() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let c = l.split(b, i(3), Axis::Column).unwrap();
    let d = l.split(c, i(4), Axis::Row).unwrap();
    l.hide(b); // shown: Row[a, Row[c, d]]
    let inner = placed(&l, 1000.0, 600.0).dividers.remove(1);
    l.resize(&inner.divider, inner.shift(f32::MAX)); // d at its minimum, c wide
    assert!(approx(rect_of(&placed(&l, 1000.0, 600.0), d).w, 220.0));
    let narrow = placed(&l, 800.0, 600.0);
    assert!(rect_of(&narrow, d).w >= 219.99, "d: {:?}", rect_of(&narrow, d));
    assert!(rect_of(&narrow, c).w >= 219.99);
}

#[test]
fn fits_says_whether_the_minimums_fit_the_field() {
    let (mut l, a, b) = two_columns();
    assert!(fits(&l, field(441.0, 140.0), 1.0, &min_size));
    assert!(!fits(&l, field(440.0, 400.0), 1.0, &min_size));
    assert!(!fits(&l, field(441.0, 139.0), 1.0, &min_size));
    assert!(fits(&Layout::new(), field(1.0, 1.0), 1.0, &min_size));
    l.hide(b);
    assert!(fits(&l, field(220.0, 140.0), 1.0, &min_size));
    assert!(!fits_show(&l, b, field(440.0, 400.0), 1.0, &min_size));
    assert!(fits_show(&l, b, field(441.0, 400.0), 1.0, &min_size));
    let _ = a;
}

#[test]
fn fits_open_counts_the_default_place_below() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    assert!(fits_open(&l, EDIT, field(300.0, 281.0), 1.0, &min_size));
    assert!(!fits_open(&l, EDIT, field(300.0, 280.0), 1.0, &min_size));
    assert!(fits_open(&Layout::new(), EDIT, field(220.0, 140.0), 1.0, &min_size));
}

#[test]
fn a_field_thinner_than_its_lines_still_holds_every_panel_inside_it() {
    let mut l = Layout::new();
    l.open_at(TERM, i(1), Home::Below);
    l.open_at(TERM, i(2), Home::Below);
    l.open_at(TERM, i(3), Home::Below);
    let p = placed(&l, 100.0, 1.5);
    assert!(p.panels.iter().all(|(_, r)| r.y >= 0.0 && r.y + r.h <= 1.5001 && r.h >= 0.0));
    assert!(p.dividers.iter().all(|d| d.line.y + d.line.h <= 1.5001));
}
