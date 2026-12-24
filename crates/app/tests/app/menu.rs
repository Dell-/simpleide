//! The nested menu view `theme::menu`: placement as pure functions, levels, keys, rows.
//! A bare owner (`host`) draws the view in a window; the 250 ms are driven by the test clock, never waited for.

use super::*;

use theme::menu::{Menu, MenuEvent, MenuRow, Opening, Outside, Rect, ShownRow};

mod host;
mod keys;
mod levels;
mod place;
mod rows;

use self::host::*;
