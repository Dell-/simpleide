//! `position::clamp`, 1-based in, 0-based out, columns in characters.

use editor::position::clamp;

fn lengths(line: usize) -> usize {
    [5, 0, 3][line] // the line lengths of a 3-line text; a call past the clamped line panics
}

// Bug caught: an off-by-one between the 1-based request and the 0-based result.
#[test]
fn a_position_inside_the_text_is_shifted_to_zero_based() {
    assert_eq!(clamp(1, 1, 3, lengths), (0, 0));
    assert_eq!(clamp(1, 3, 3, lengths), (0, 2));
    assert_eq!(clamp(3, 2, 3, lengths), (2, 1));
}

// Bug caught: the end of a line refused (column length + 1 is the end), or a column past the end kept.
#[test]
fn a_column_past_the_end_of_the_line_gives_the_end() {
    assert_eq!(clamp(1, 6, 3, lengths), (0, 5));
    assert_eq!(clamp(1, 7, 3, lengths), (0, 5));
    assert_eq!(clamp(2, 4, 3, lengths), (1, 0));
    assert_eq!(clamp(3, 99, 3, lengths), (2, 3));
}

// Bug caught: a line past the end passed on, or the length asked of a line that is not the clamped one.
#[test]
fn a_line_past_the_end_gives_the_last_line() {
    assert_eq!(clamp(4, 2, 3, lengths), (2, 1));
    assert_eq!(clamp(99, 99, 3, lengths), (2, 3));
}

// Bug caught: line 0 or column 0 underflowing (0 - 1) instead of reading as 1.
#[test]
fn zero_reads_as_one() {
    assert_eq!(clamp(0, 0, 3, lengths), (0, 0));
    assert_eq!(clamp(0, 4, 3, lengths), (0, 3));
    assert_eq!(clamp(3, 0, 3, lengths), (2, 0));
}

// Bug caught: a text with no lines answered with a line that does not exist (and the length of it asked).
#[test]
fn no_lines_give_the_origin() {
    assert_eq!(clamp(5, 5, 0, |_| panic!("no line to measure")), (0, 0));
}
