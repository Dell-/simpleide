//! One shown row of a large file.

use std::ops::Range;

/// A row: a line, or one of the 4,096-character parts of a longer line. `bytes` is where its text lies in the file,
/// without the line ending (the rows of one line join to the line's bytes, nothing lost); `text` is decoded (invalid
/// bytes as U+FFFD, the BOM not shown); `line` is the 0-based line number, `None` past the scan and for a
/// continuation row; `continuation` is true for every row of a long line but its first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub bytes: Range<u64>,
    pub text: String,
    pub line: Option<u64>,
    pub continuation: bool,
}
