//! Where the levels of the menu stand in the window.

use super::{MIN_WIDTH, ROW_HEIGHT, WINDOW_MARGIN};

/// Where a level is, in the window's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A placed child level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub rect: Rect,
    /// It opened on the left of its parent (the next level tries the left first).
    pub flipped: bool,
}

/// `x` moved to end 8 px inside a window of `extent`, and not before 8.
fn inside(x: f32, size: f32, extent: f32) -> f32 {
    x.min(extent - WINDOW_MARGIN - size).max(WINDOW_MARGIN)
}

/// Level 1: its top-left corner at `at`, moved left / up to end 8 px inside a window of `window` (w, h).
pub fn first_level(at: (f32, f32), size: (f32, f32), window: (f32, f32)) -> Rect {
    let w = size.0.max(MIN_WIDTH);
    Rect { x: inside(at.0, w, window.0), y: inside(at.1, size.1, window.1), w, h: size.1 }
}

/// A child level of `size` (w, h) for row `row` of `parent` (which opened on the left when `parent_flipped`): level
/// with its row, on the right of its parent, or on the left when it does not fit (the levels after a flipped one try
/// the left first); on neither side it is pushed inside the window over its parent.
pub fn child_level(parent: Rect, parent_flipped: bool, row: usize, size: (f32, f32), window: (f32, f32)) -> Level {
    let w = size.0.max(MIN_WIDTH);
    let right = parent.x + parent.w - 1.;
    let left = parent.x + 1. - w;
    let fits_right = right + w <= window.0 - WINDOW_MARGIN;
    let fits_left = left >= WINDOW_MARGIN;
    let flipped = match (parent_flipped, fits_right, fits_left) {
        (_, false, true) | (true, _, true) => true,
        (false, true, _) | (true, true, false) => false,
        (_, false, false) => parent_flipped,
    };
    place_child(parent, flipped, row, size, window)
}

/// A child level on the given side of its parent, pushed inside the window where it crosses the margin.
pub(super) fn place_child(parent: Rect, flipped: bool, row: usize, size: (f32, f32), window: (f32, f32)) -> Level {
    let w = size.0.max(MIN_WIDTH);
    let edge = if flipped { parent.x + 1. - w } else { parent.x + parent.w - 1. };
    let x = inside(edge, w, window.0);
    Level { rect: Rect { x, y: inside(parent.y + row as f32 * ROW_HEIGHT, size.1, window.1), w, h: size.1 }, flipped }
}
