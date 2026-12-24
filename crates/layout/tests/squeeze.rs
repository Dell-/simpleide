//! Sizes are continuous in the field, an overflowing split squeezes its children in
//! proportion to their least sizes, its dividers are inert, and no permitted action makes the field overflow.

use layout::geometry::{Rect, Size, fits, fits_open, fits_show, fits_show_all, fits_split, place};
use layout::{Axis, KindId, Layout, PanelId};

mod common;
use common::*;

fn rect_of(l: &Layout, id: PanelId, w: f32, h: f32) -> Rect {
    placed(l, w, h).panels.iter().find(|(p, _)| *p == id).unwrap().1
}

/// Two side-by-side panels with the shares 0.8 / 0.2.
fn eighty_twenty() -> (Layout, PanelId, PanelId) {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let d = placed(&l, 2000.0, 400.0).dividers.remove(0);
    l.resize(&d.divider, d.shift(1599.2));
    (l, a, b)
}

#[test]
fn the_sizes_do_not_jump_where_the_minimums_stop_fitting() {
    let (l, a, b) = eighty_twenty();
    for (w, wa, wb) in [(442.0, 221.0, 220.0), (441.0, 220.0, 220.0), (440.0, 219.5, 219.5), (400.0, 199.5, 199.5)] {
        let (ra, rb) = (rect_of(&l, a, w, 300.0), rect_of(&l, b, w, 300.0));
        assert!(approx(ra.w, wa) && approx(rb.w, wb), "{w}: {} / {}", ra.w, rb.w);
    }
}

#[test]
fn an_overflowing_split_gives_each_child_its_least_size_times_one_factor() {
    let tall = |kind: KindId| if kind == EDIT { Size { w: 300.0, h: 200.0 } } else { min_size(kind) };
    let mut l = Layout::new();
    let t = l.open_at(TERM, i(1), Home::Below);
    let e = l.open_at(EDIT, i(2), Home::Below);
    // The least heights are 140 and 200; 171 high leaves 170 after the line: 70 and 100.
    let placement = place(&l, field(500.0, 171.0), 1.0, &tall);
    let height = |p: PanelId| placement.panels.iter().find(|(q, _)| *q == p).unwrap().1.h;
    assert!(approx(height(t), 70.0) && approx(height(e), 100.0), "{} / {}", height(t), height(e));
}

#[test]
fn shrinking_the_field_by_one_pixel_moves_no_edge_by_more_than_one_pixel() {
    for seed in 1..=60 {
        let l = random_layout(seed);
        for n in 160..900 {
            let (w, h) = (n as f32, 500.0 + (n % 7) as f32);
            let (big, small) = (placed(&l, w, h), placed(&l, w - 1.0, h));
            for ((p, a), (q, b)) in big.panels.iter().zip(&small.panels) {
                assert_eq!(p, q);
                for (x, y, what) in [(a.x, b.x, "x"), (a.y, b.y, "y"), (a.w, b.w, "w"), (a.h, b.h, "h")] {
                    assert!((x - y).abs() <= 1.01, "seed {seed}, field {w}: {p:?} {what} {x} -> {y}");
                }
            }
        }
        for n in 160..700 {
            let (w, h) = (900.0, n as f32);
            let (big, small) = (placed(&l, w, h), placed(&l, w, h - 1.0));
            for ((p, a), (_, b)) in big.panels.iter().zip(&small.panels) {
                for (x, y, what) in [(a.x, b.x, "x"), (a.y, b.y, "y"), (a.w, b.w, "w"), (a.h, b.h, "h")] {
                    assert!((x - y).abs() <= 1.01, "seed {seed}, field {h} high: {p:?} {what} {x} -> {y}");
                }
            }
        }
    }
}

#[test]
fn a_divider_of_a_split_that_overflows_is_inert_and_does_not_move() {
    let (mut l, a, _) = eighty_twenty();
    let narrow = placed(&l, 400.0, 300.0).dividers.remove(0);
    assert!(narrow.min_pos > narrow.max_pos);
    assert!(narrow.is_inert());
    for pos in [0.0, 100.0, 199.5, 300.0, 5000.0] {
        assert_eq!(narrow.shift(pos), 0.0, "to {pos}");
    }
    l.resize(&narrow.divider, narrow.shift(10.0));
    assert!(approx(rect_of(&l, a, 2000.0, 400.0).w, 1599.2), "the shares did not change");
    assert!(!placed(&l, 1000.0, 300.0).dividers[0].is_inert());
    assert!(!placed(&l, 441.0, 300.0).dividers[0].is_inert());
}

#[test]
fn a_divider_is_inert_along_the_axis_that_overflows_only() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    l.split(b, i(3), Axis::Column).unwrap();
    // 700 wide fits a | (b over c) in width; 250 high does not fit the stack of two.
    let dividers = placed(&l, 700.0, 250.0).dividers;
    let row = dividers.iter().find(|d| d.axis == Axis::Row).unwrap();
    let column = dividers.iter().find(|d| d.axis == Axis::Column).unwrap();
    assert!(!row.is_inert());
    assert!(column.is_inert());
}

#[test]
fn split_is_none_while_the_shown_tree_already_overflows_though_the_source_has_room() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let c = l.split(b, i(3), Axis::Row).unwrap();
    // 520 wide: three panels (662) overflow, yet 520 x 740 leaves any panel's lower half 369 high.
    for axis in [Axis::Row, Axis::Column] {
        assert!(!fits_split(&l, c, axis, field(520.0, 740.0), 1.0, &min_size));
        assert!(!fits_split(&l, a, axis, field(520.0, 740.0), 1.0, &min_size));
    }
    assert!(fits_split(&l, c, Axis::Column, field(662.0, 740.0), 1.0, &min_size));
    assert!(!fits_split(&l, c, Axis::Row, field(662.0, 740.0), 1.0, &min_size));
}

#[test]
fn fits_show_all_tries_every_hidden_panel_of_the_kind_at_once() {
    let mut l = Layout::new();
    let a = l.open_at(TERM, i(1), Home::Below);
    let b = l.split(a, i(2), Axis::Row).unwrap();
    let c = l.split(b, i(3), Axis::Row).unwrap();
    l.hide(b);
    l.hide(c);
    let min = &min_size;
    assert!(fits_show(&l, b, field(441.0, 140.0), 1.0, min));
    assert!(fits_show(&l, c, field(441.0, 140.0), 1.0, min));
    assert!(!fits_show_all(&l, TERM, field(441.0, 140.0), 1.0, min));
    assert!(!fits_show_all(&l, TERM, field(661.0, 140.0), 1.0, min));
    assert!(fits_show_all(&l, TERM, field(662.0, 140.0), 1.0, min));
    assert!(fits_show_all(&l, EDIT, field(220.0, 140.0), 1.0, min), "nothing hidden of that kind");
    assert!(!l.is_hidden(a));
}

/// From a state that fits, no action the fit tests allow makes the shown tree overflow.
#[test]
fn no_permitted_action_makes_the_shown_tree_overflow() {
    let min = &min_size;
    for seed in 1..=60u64 {
        let mut rng = Rng(seed);
        let f = field(700.0 + rng.next(300) as f32, 330.0 + rng.next(200) as f32);
        let mut l = Layout::new();
        l.open_at(TERM, i(1), Home::Below);
        for (step, next) in (0..120).zip(2u32..) {
            let panels: Vec<PanelId> = KINDS.iter().flat_map(|k| l.panels_of(*k)).collect();
            let p = panels[rng.next(panels.len() as u32) as usize];
            match rng.next(8) {
                0 if fits_open(&l, TERM, f, 1.0, min) => {
                    l.open_at(TERM, i(next), Home::Below);
                }
                1 | 2 => {
                    let axis = [Axis::Row, Axis::Column][rng.next(2) as usize];
                    if fits_split(&l, p, axis, f, 1.0, min) {
                        assert!(l.split(p, i(next), axis).is_some());
                    }
                }
                3 if fits_show(&l, p, f, 1.0, min) => {
                    l.show(p);
                }
                4 if fits_show_all(&l, TERM, f, 1.0, min) => l.show_all(TERM),
                5 => {
                    l.hide(p);
                }
                6 => l.hide_all(TERM),
                _ => {
                    let dividers = placed(&l, f.w, f.h).dividers;
                    if let Some(d) = dividers.get(rng.next(dividers.len().max(1) as u32) as usize) {
                        l.resize(
                            &d.divider,
                            d.shift(d.min_pos + (d.max_pos - d.min_pos) * rng.next(101) as f32 / 100.0),
                        );
                    }
                }
            }
            assert!(fits(&l, f, 1.0, min), "seed {seed}, step {step}: the shown tree overflows {f:?}");
        }
    }
}
