//! Moving through the rows: the row starts before and after a row, and the lines the highlighter reads.

use std::collections::VecDeque;
use std::io;

use super::{Place, Reader, Start, decode};
use crate::large::{LEAD_BYTES, LargeError, LineIndex, Row, Source, bom_len, unit_len};

impl<S: Source> Reader<S> {
    /// The `count` rows from the row starting at `at`, numbered as far as `index` has scanned.
    pub fn rows_at(&mut self, index: &LineIndex, at: Place, count: usize) -> Result<Vec<Row>, LargeError> {
        let (_, number) = self.locate(index, at.byte)?;
        self.rows_from(index, at, number, count, None)
    }

    /// The number of the line holding byte `byte`, as far as `index` knows it.
    pub(crate) fn line_of(&mut self, index: &LineIndex, byte: u64) -> io::Result<Option<u64>> {
        Ok(self.locate(index, byte)?.1)
    }

    /// The row start `rows` rows after `at`, or the last row's.
    pub fn row_forward(&mut self, mut at: Place, rows: u64) -> io::Result<Place> {
        for _ in 0..rows {
            let Some(next) = self.read_row(at)?.1 else { break };
            at = next;
        }
        Ok(at)
    }

    /// The row start `rows` rows before `at`, or the file's first.
    pub fn row_back(&mut self, at: Place, rows: u64) -> io::Result<Place> {
        let (bom, unit) = (bom_len(&self.format), unit_len(&self.format) as u64);
        let mut end = at;
        let mut left = rows as usize;
        while left > 0 && end.byte > bom {
            let within = if end.continuation { end.byte } else { end.byte - unit };
            let mut row = match self.line_start(within, self.floor_of(within))? {
                Start::Found(start) => Place::line(start),
                Start::Cut(start) => Place { byte: start, continuation: true },
            };
            // The last `left` row starts before `end`.
            let mut before = VecDeque::new();
            while row.byte < end.byte {
                before.push_back(row);
                if before.len() > left {
                    before.pop_front();
                }
                let Some(next) = self.read_row(row)?.1 else { break };
                row = next;
            }
            let Some(&first) = before.front() else { break };
            left -= before.len();
            end = first;
        }
        Ok(end)
    }

    /// Goes `rows` rows on from the row at `at` within its line, reading about `bytes` at most. The row reached and how
    /// many are left: none once there, or at the line's last row.
    pub fn walk_line(&mut self, mut at: Place, mut rows: u64, bytes: u64) -> io::Result<(Place, u64)> {
        let stop = at.byte.saturating_add(bytes);
        while rows > 0 && at.byte < stop {
            match self.read_row(at)?.1 {
                Some(next) if next.continuation => (at, rows) = (next, rows - 1),
                _ => rows = 0,
            }
        }
        Ok((at, rows))
    }

    /// The character at `pos` and its size, as a row decodes it, from the bytes before `end`; `None` when there is
    /// nothing left to read.
    pub(crate) fn char_at(&mut self, pos: u64, end: u64) -> io::Result<Option<(char, usize)>> {
        let (window, len) = self.window(pos)?;
        let len = len.min(end.saturating_sub(pos) as usize);
        Ok((len > 0).then(|| decode(&self.format, &window[..len])))
    }

    /// Looks for the start of the line in the one block before `end`: the start and true, or false and where to look
    /// next.
    pub(crate) fn line_start_step(&mut self, end: u64) -> io::Result<(u64, bool)> {
        let bom = bom_len(&self.format);
        let floor = self.block_of(end.max(bom + 1) - 1);
        Ok(match self.line_start(end, floor)? {
            Start::Found(start) => (start, true),
            Start::Cut(_) => (bom + floor * self.block_size(), false),
        })
    }

    /// The text of the line starting at byte `start`, whether that is all of it, and where the next line starts. A
    /// line over `max` bytes gives its first row only, and its end is looked for no further than byte `until`.
    pub fn line_text(&mut self, start: u64, max: usize, until: u64) -> io::Result<(String, bool, Option<u64>)> {
        let (row, mut next) = self.read_row(Place::line(start))?;
        let mut text = row.text;
        let first = text.len();
        while let Some(cut) = next.filter(|next| next.continuation) {
            if text.len() > max {
                break;
            }
            let (more, after) = self.read_row(cut)?;
            text.push_str(&more.text);
            next = after;
        }
        if text.len() > max {
            text.truncate(first);
            return Ok((text, false, self.after_newline(start, until)?));
        }
        Ok((text, true, next.map(|next| next.byte)))
    }

    /// The start of the line up to `lines` lines before the line starting at `start`, and how many lines before it
    /// that is. The walk goes `LEAD_BYTES` back at most, and a line too long to search back through ends it.
    pub fn lines_back(&mut self, start: u64, lines: usize) -> io::Result<(u64, usize)> {
        let (bom, unit) = (bom_len(&self.format), unit_len(&self.format) as u64);
        let mut at = start;
        let mut walked = 0;
        while walked < lines && at > bom {
            let Start::Found(before) = self.line_start(at - unit, self.floor_of(at - unit))? else { break };
            if start - before > LEAD_BYTES {
                break;
            }
            at = before;
            walked += 1;
        }
        Ok((at, walked))
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod moves_tests;
