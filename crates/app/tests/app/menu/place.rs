//! Pure placement: sizes and places of the levels, no window.

use super::*;
use theme::menu::{child_level, first_level, level_height};

const fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

fn inside(rect: Rect, window: (f32, f32)) -> bool {
    rect.x >= 8. && rect.y >= 8. && rect.x + rect.w <= window.0 - 8. && rect.y + rect.h <= window.1 - 8.
}

// Break: a row height or padding other than 28 / 4 + border 1 (a bug). Hand-checked: one row 38,
// two rows 66.
#[test]
fn a_level_is_28_px_per_row_plus_5_px_above_and_below() {
    assert_eq!(level_height(1), 38.);
    assert_eq!(level_height(2), 66.);
    assert_eq!(level_height(3), 94.);
}

// Break: a gap between levels (a diagonal move crosses it) or a child level not level with its row: a bug.
// The numbers are worked out by hand (1280 x 800, click at 70,116; its x/y ends are the last pixel).
#[test]
fn three_levels_at_a_click_sit_edge_to_edge_and_the_child_is_level_with_its_row() {
    let window = (1280., 800.);
    let one = first_level((70., 116.), (200., 38.), window);
    assert_eq!(one, r(70., 116., 200., 38.));
    let two = child_level(one, false, 0, (200., 66.), window);
    assert_eq!(two.rect, r(269., 116., 200., 66.), "top = row top (121) - 5, left = parent right (270) - 1");
    assert!(!two.flipped);
    let three = child_level(two.rect, two.flipped, 1, (200., 66.), window);
    assert_eq!(three.rect, r(468., 144., 200., 66.), "row 1 of level 2 starts at 149");
    assert!(!three.flipped);
}

// Break: a level narrower than 200 px (a bug), or a height cut to the room.
#[test]
fn a_level_is_never_narrower_than_200_px_and_keeps_a_wider_size() {
    let window = (1280., 800.);
    let one = first_level((70., 116.), (150., 38.), window);
    assert_eq!((one.x, one.y, one.w), (70., 116., 200.));
    let wide = first_level((70., 116.), (207., 38.), window);
    assert_eq!(wide.w, 207.);
}

// Break: the first level kept at the click when it crosses the margin (a bug: it stays 8 px inside).
#[test]
fn the_first_level_is_moved_left_and_up_to_stay_8_px_inside_the_window() {
    let moved = first_level((600., 390.), (200., 38.), (640., 400.));
    assert_eq!(moved, r(432., 354., 200., 38.));
    let corner = first_level((2., 3.), (200., 38.), (640., 400.));
    assert_eq!((corner.x, corner.y), (8., 8.));
}

// Break: the rule for the 640 x 400 window (click at 60,116): level 3 not flipped and cut by the edge.
#[test]
fn at_the_minimum_window_level_three_opens_on_the_left_over_level_two() {
    let window = (640., 400.);
    let one = first_level((60., 116.), (200., 38.), window);
    let two = child_level(one, false, 0, (200., 66.), window);
    assert_eq!(two.rect, r(259., 116., 200., 66.));
    assert!(!two.flipped, "it ends at 459 <= 632");
    let three = child_level(two.rect, two.flipped, 1, (200., 66.), window);
    assert_eq!(three.rect, r(60., 144., 200., 66.), "right edge = level 2's left edge + 1");
    assert!(three.flipped);
    for rect in [one, two.rect, three.rect] {
        assert!(inside(rect, window), "{rect:?}");
    }
    let wide = child_level(two.rect, two.flipped, 1, (207., 66.), window);
    assert_eq!(wide.rect, r(53., 144., 207., 66.), "the reason makes it 207 wide, anchored by its right edge");
}

// Break: a level after a flipped one tries the right first (a bug: left comes first).
#[test]
fn the_level_after_a_flipped_one_tries_the_left_first() {
    let parent = r(500., 100., 200., 66.);
    let child = child_level(parent, true, 0, (200., 66.), (1280., 800.));
    assert_eq!(child.rect, r(301., 100., 200., 66.));
    assert!(child.flipped);
}

// Break: a level that ends less than 8 px above the bottom is left there (a bug): it moves up.
#[test]
fn a_level_near_the_bottom_moves_up() {
    let parent = r(100., 300., 200., 94.);
    let child = child_level(parent, false, 1, (200., 66.), (1280., 400.));
    assert_eq!((child.rect.x, child.rect.y), (299., 326.), "wanted top 328 would end at 394 > 392");
    assert!(inside(child.rect, (1280., 400.)));
}

// Break: a level that fits on neither side left cut off (a bug). Which end it is pushed from is not pinned: only
// that it is inside and still covers its parent.
#[test]
fn a_level_that_fits_neither_side_is_pushed_inside_over_its_parent() {
    let window = (300., 400.);
    let parent = r(150., 100., 200., 38.);
    let child = child_level(parent, false, 0, (200., 38.), window);
    assert!(inside(child.rect, window), "{child:?}");
    assert!(child.rect.x < parent.x + parent.w && child.rect.x + child.rect.w > parent.x, "over its parent");
    assert_eq!(child.rect.y, 100., "level with its row");
}
