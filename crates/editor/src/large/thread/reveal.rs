//! The `Reveal` waiting slot of the tab's thread and its answer.

use std::io;

use super::{Reply, View, What, Worker, kind_of, start_of};
use crate::large::{LargeError, Place, ROW_CHARS};

/// A `Reveal` waiting for the scan to reach its line, or walking along that line to its column; or a `RevealByte`,
/// which waits for nothing.
#[derive(Clone, Copy)]
pub(super) struct Reveal {
    pub(super) seq: u64,
    pub(super) goal: Goal,
    pub(super) count: usize,
    pub(super) full: usize,
    /// The row reached in the line, and how many rows are left to the one that holds the column.
    pub(super) walk: Option<(Place, u64)>,
}

#[derive(Clone, Copy)]
pub(super) enum Goal {
    Column { line: u64, column: u64 },
    Byte(u64),
}

enum Step {
    Waiting,
    Walking(Place, u64),
    /// The top of the view, and the row that holds the column.
    Found(Place, Option<Place>),
}

impl Worker {
    /// Takes a waiting `Reveal` a step further: one that its line is reached for, or cannot be any more. True when it
    /// did something.
    pub(super) fn answer_reveal(&mut self, reply: &dyn Fn(Reply)) -> bool {
        let Some(mut reveal) = self.reveal.take() else { return false };
        match self.step(&reveal) {
            Ok(Step::Waiting) => {
                self.reveal = Some(reveal);
                return false;
            }
            Ok(Step::Walking(at, left)) => {
                reveal.walk = Some((at, left));
                self.reveal = Some(reveal);
            }
            Ok(Step::Found(top, revealed)) => {
                let Reveal { seq, count, full, .. } = reveal;
                self.send(View { seq, top, count, full }, revealed, reply);
            }
            Err(kind) => reply(Reply::Failed(What::Rows(reveal.seq), kind)),
        }
        true
    }

    /// The column, counted in characters from the line's start, is found in turns of about a block, so that what is
    /// asked meanwhile is answered.
    fn step(&mut self, reveal: &Reveal) -> Result<Step, io::ErrorKind> {
        let (at, rows) = match (reveal.walk, reveal.goal) {
            (Some(walk), _) => walk,
            (None, Goal::Byte(byte)) => {
                let rows = self.reader.rows_from_byte(&self.index, byte, 1).map_err(kind_of)?;
                (start_of(rows.first(), byte), 0)
            }
            (None, Goal::Column { line, column }) => match self.reader.rows_from_line(&self.index, line, 1) {
                Ok(rows) if rows.is_empty() => return Ok(Step::Found(self.end(reveal.full)?, None)),
                Ok(rows) => (start_of(rows.first(), 0), column / ROW_CHARS as u64),
                Err(LargeError::NeedScan) if !self.scan_failed => return Ok(Step::Waiting),
                Err(error) => return Err(kind_of(error)),
            },
        };
        let (row, left) = self.reader.walk_line(at, rows, self.setup.block as u64).map_err(|error| error.kind())?;
        if left > 0 {
            return Ok(Step::Walking(row, left));
        }
        let above = (reveal.full.saturating_sub(1) / 2) as u64;
        let top = self.reader.row_back(row, above).map_err(|error| error.kind())?;
        Ok(Step::Found(top, Some(row)))
    }
}
