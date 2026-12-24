//! Splitting a file's bytes into records: the one loop on line breaks of the crate.

use super::{parse_line, Record};

/// The record of one line that starts at `offset`; none for an empty line. Zero bytes before the text (a hole in the
/// file) are no part of the line.
pub(crate) fn line_record(line: &[u8], offset: u64) -> Option<Record> {
    let holes = line.iter().take_while(|byte| **byte == 0).count();
    let text = &line[holes..];
    (!text.is_empty()).then(|| parse_line(text, offset + holes as u64))
}

/// The records of the complete lines of `bytes`, which start at `start` in their file, and the bytes used up to the
/// last line break. The caller decides what to do with the rest.
pub(crate) fn split_lines(bytes: &[u8], start: u64) -> (Vec<Record>, usize) {
    let mut records = Vec::new();
    let mut used = 0;
    while let Some(end) = bytes[used..].iter().position(|byte| *byte == b'\n') {
        records.extend(line_record(&bytes[used..used + end], start + used as u64));
        used += end + 1;
    }
    (records, used)
}
