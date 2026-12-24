//! The scroll bar of a large file: by the bytes until the lines are counted, by the lines after. A file
//! with a line cut into rows stays with the bytes, as its lines do not say how many rows it has.

use crate::large::Anchor;

/// Where the scroll bar's thumb stands, as shares of the whole file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thumb {
    /// The share before the first row shown.
    pub position: f64,
    pub size: f64,
}

/// Before the line count is known: `shown` of `len` bytes, from byte `top`.
pub fn thumb_by_bytes(top: u64, shown: u64, len: u64) -> Thumb {
    thumb(top, shown, len)
}

/// Once it is known: `full` of `lines` lines, from line `top` (0-based).
pub fn thumb_by_lines(top: u64, full: u64, lines: u64) -> Thumb {
    thumb(top, full, lines)
}

fn thumb(top: u64, shown: u64, all: u64) -> Thumb {
    if shown >= all {
        return Thumb { position: 0., size: 1. };
    }
    Thumb { position: top as f64 / all as f64, size: shown as f64 / all as f64 }
}

/// Where a thumb of size `size` dragged to `position` leads: the end of the file when it can go no further.
pub fn drag_to(position: f64, size: f64, len: u64, lines: Option<u64>) -> Anchor {
    // The position comes back from pixels.
    if position >= 1. - size - 1e-6 {
        return Anchor::End;
    }
    match lines {
        Some(lines) => Anchor::Line((position * lines as f64).round() as u64),
        None => Anchor::Byte((position * len as f64).round() as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thumb(position: f64, size: f64) -> Thumb {
        Thumb { position, size }
    }

    // Breaks (bug): a thumb that does not stand at the offset's share, then at the line's.
    #[test]
    fn the_thumb_stands_at_the_share_of_bytes_and_then_of_lines() {
        assert_eq!(thumb_by_bytes(250, 100, 1000), thumb(0.25, 0.1));
        assert_eq!(thumb_by_bytes(0, 100, 1000), thumb(0., 0.1));
        assert_eq!(thumb_by_lines(30, 10, 100), thumb(0.3, 0.1));
        assert_eq!(thumb_by_lines(0, 50, 10).size, 1.);
        assert_eq!(thumb_by_bytes(0, 0, 0).size, 1.);
    }

    // Breaks (bug): a drag by lines before they are counted, or a thumb at the bottom that does not reach the end.
    #[test]
    fn a_drag_leads_to_the_byte_or_the_line_of_its_share_and_at_the_bottom_to_the_end() {
        assert_eq!(drag_to(0.5, 0.1, 1000, None), Anchor::Byte(500));
        assert_eq!(drag_to(0.5, 0.1, 1000, Some(200)), Anchor::Line(100));
        assert_eq!(drag_to(0., 0.1, 1000, Some(200)), Anchor::Line(0));
        assert_eq!(drag_to(0.9, 0.1, 1000, None), Anchor::End);
        assert_eq!(drag_to(1. - 0.1, 0.1, 1000, Some(200)), Anchor::End);
    }
}
