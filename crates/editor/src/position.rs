//! Clamping a requested position to the text.

/// `line` and `column` are 1-based (0 reads as 1); the result is 0-based, the column in characters. `line_length`
/// maps a 0-based line to its length in characters. A line past the end gives the last line, a column past the end
/// of the line gives the end of the line; no lines give `(0, 0)`.
pub fn clamp(line: usize, column: usize, line_count: usize, line_length: impl Fn(usize) -> usize) -> (usize, usize) {
    if line_count == 0 {
        return (0, 0);
    }
    let line = line.max(1).min(line_count) - 1;
    let column = (column.max(1) - 1).min(line_length(line));
    (line, column)
}
