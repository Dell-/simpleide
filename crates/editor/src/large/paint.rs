//! The colours of the rows shown: only the lines on screen, started a bounded number of lines
//! above them.

use std::io;

use crate::highlight::{Checkpoints, FAR_START, LONG_LINE, LineHighlight, Span};
use crate::large::{LEAD_BYTES, LargeError, LineIndex, Place, Reader, Row, Source};

pub struct Painted {
    /// The coloured parts of each row's text, one entry a row; none for a continuation row.
    pub spans: Vec<Vec<Span>>,
    pub lines_given: usize,
}

pub struct Painter {
    highlight: Box<dyn LineHighlight>,
    checkpoints: Checkpoints,
}

impl Painter {
    pub fn new(highlight: Box<dyn LineHighlight>) -> Painter {
        let checkpoints = Checkpoints::new(highlight.initial());
        Painter { highlight, checkpoints }
    }

    /// Forgets the states kept: the text is another one now.
    pub fn restart(&mut self) {
        self.checkpoints = Checkpoints::new(self.highlight.initial());
    }

    pub fn paint<S: Source>(
        &mut self,
        reader: &mut Reader<S>,
        index: &LineIndex,
        top: Place,
        top_line: Option<u64>,
        rows: &[Row],
    ) -> io::Result<Painted> {
        let mut painted = Painted { spans: vec![Vec::new(); rows.len()], lines_given: 0 };
        let Some(lead) = rows.iter().find(|row| !row.continuation) else { return Ok(painted) };
        let count = rows.iter().filter(|row| !row.continuation).count();
        // No line starting past this one is painted, so none is looked for.
        let until = rows.iter().rfind(|row| !row.continuation).map_or(lead.bytes.start, |row| row.bytes.start);
        let number = lead.line.or_else(|| top_line.map(|line| line + u64::from(top.continuation)));
        // The line with the kept state to start from, when it is near enough to read from.
        let near = match number {
            Some(number) => {
                let number = number as usize;
                let start = self.checkpoints.start_for(number).line;
                let found = match reader.rows_from_line(index, start as u64, 1) {
                    Ok(found) => found.first().map(|row| row.bytes.start),
                    Err(LargeError::NeedScan) => None,
                    Err(LargeError::Io(error)) => return Err(error),
                };
                found.filter(|at| lead.bytes.start.saturating_sub(*at) <= LEAD_BYTES).map(|at| (number, at))
            }
            None => None,
        };
        // Else a guess from the lines just above, as far from the kept states.
        let mut guessed = Checkpoints::new(self.highlight.initial());
        let (checkpoints, first, at) = match near {
            Some((number, at)) => (&mut self.checkpoints, number, at),
            None => {
                let (at, above) = reader.lines_back(lead.bytes.start, FAR_START)?;
                (&mut guessed, above, at)
            }
        };
        let mut at = Some(at);
        let mut given = 0;
        let text = |_| {
            given += 1;
            let Some(start) = at else { return Ok((String::new(), true)) };
            let (line, whole, next) = reader.line_text(start, LONG_LINE, until)?;
            at = next;
            Ok::<_, io::Error>((line, whole))
        };
        let lines = checkpoints.paint_with(self.highlight.as_ref(), text, first, count)?;
        painted.lines_given = given;
        let shown = painted.spans.iter_mut().zip(rows).filter(|(_, row)| !row.continuation);
        for ((spans, row), mut line) in shown.zip(lines) {
            // The line may be longer than its first row.
            line.retain(|span| span.range.start < row.text.len());
            for span in &mut line {
                span.range.end = span.range.end.min(row.text.len());
            }
            *spans = line;
        }
        Ok(painted)
    }
}

#[cfg(test)]
#[path = "paint_tests.rs"]
mod paint_tests;
