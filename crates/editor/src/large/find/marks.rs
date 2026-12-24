//! The marks of rows: the matches in them, as parts of each row's text.

use std::cell::Cell;
use std::io;
use std::ops::Range;

use super::sweep::{Begin, Bytes, Sweep};
use super::{Finding, Mark};
use crate::large::{Reader, Row, Source};

impl Finding {
    /// The search for the marks of `rows`; `None` when there is nothing to search.
    pub(in crate::large) fn marking<S: Source>(
        &self,
        file: &mut Bytes<'_, S>,
        rows: &[Row],
    ) -> io::Result<Option<Marking>> {
        let (Some(first), Some(last), false) = (rows.first(), rows.last(), self.empty) else { return Ok(None) };
        let begin = if first.continuation {
            file.begin_at(first.bytes.start, self.pieces.overlap, self.pieces.overlap)?
        } else {
            Begin::line(first.bytes.start)
        };
        let span = first.bytes.start..last.bytes.end;
        let sweep = Sweep::new(&self.matcher, self.pieces, file.format, begin, span.end);
        Ok(Some(Marking { sweep, span, matches: Vec::new() }))
    }

    /// The marks of each of `rows`: the matches found for them, and the current one at its own place.
    pub(in crate::large) fn marks<S: Source>(
        &self,
        reader: &mut Reader<S>,
        rows: &[Row],
        marking: Option<&Marking>,
    ) -> io::Result<Vec<Vec<Mark>>> {
        let mut matches: Vec<(Range<u64>, bool)> =
            marking.map_or_else(Vec::new, |marking| marking.matches.iter().map(|m| (m.clone(), false)).collect());
        if let Some(current) = &self.current {
            matches.retain(|(m, _)| m.end <= current.start || m.start >= current.end);
            let at = matches.partition_point(|(m, _)| m.start < current.start);
            matches.insert(at, (current.clone(), true));
        }
        rows.iter().map(|row| row_marks(reader, row, &matches)).collect()
    }
}

pub(in crate::large) struct Marking {
    sweep: Sweep,
    span: Range<u64>,
    matches: Vec<Range<u64>>,
}

impl Marking {
    /// A turn of it; true once all the rows' matches are found.
    pub(in crate::large) fn turn<S: Source>(
        &mut self,
        file: &mut Bytes<'_, S>,
        go_on: &mut impl FnMut() -> bool,
    ) -> io::Result<bool> {
        let past = Cell::new(false);
        let Marking { sweep, span, matches } = self;
        let done = sweep.turn(
            file,
            |m, _| {
                if m.start >= span.end {
                    past.set(true);
                } else if m.end > span.start {
                    matches.push(m);
                }
            },
            || !past.get() && go_on(),
        )?;
        Ok(done || past.get())
    }
}

/// The parts of `row`'s text that `matches`, in the file's order, cover.
fn row_marks<S: Source>(reader: &mut Reader<S>, row: &Row, matches: &[(Range<u64>, bool)]) -> io::Result<Vec<Mark>> {
    let first = matches.partition_point(|(m, _)| m.end <= row.bytes.start);
    let mut chars = row.text.chars();
    let (mut byte, mut offset) = (row.bytes.start, 0);
    let mut marks = Vec::new();
    for (m, current) in matches[first..].iter().take_while(|(m, _)| m.start < row.bytes.end) {
        let mut ends = [0; 2];
        for (end, to) in ends.iter_mut().zip([m.start, m.end]) {
            while byte < to.min(row.bytes.end) {
                let (Some((_, size)), Some(character)) = (reader.char_at(byte, row.bytes.end)?, chars.next()) else {
                    break;
                };
                byte += size as u64;
                offset += character.len_utf8();
            }
            *end = offset;
        }
        marks.push(Mark { range: ends[0]..ends[1], current: *current });
    }
    Ok(marks)
}
