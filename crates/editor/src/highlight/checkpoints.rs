//! The state checkpoints: the state at the start of every 64th line, kept
//! only when it is exact (reached from line 0 or from an exact checkpoint).

use std::convert::Infallible;

use super::{CHECKPOINT_STEP, FAR_START, LineHighlight, LineState, SCAN_BOUND, Span};

/// Where the scan for a painted line begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    /// The first line to highlight.
    pub line: usize,
    /// The state that line starts in.
    pub state: LineState,
    /// True when `state` is a kept checkpoint (exact); false for the guessed start 200 lines above a far line, in the
    /// language's initial state.
    pub exact: bool,
}

/// The checkpoints of one text and one highlighter. Line 0 always has one (the initial state).
pub struct Checkpoints {
    initial: LineState,
    /// The state at the start of line `64 * i`, for `i` in `0..len`: every checkpoint is reached from the one before
    /// it, so the kept ones are always a prefix of the multiples of 64.
    states: Vec<LineState>,
}

impl Checkpoints {
    /// Only the checkpoint of line 0, in `initial` (the language's initial state).
    pub fn new(initial: LineState) -> Checkpoints {
        Checkpoints { initial, states: vec![initial] }
    }

    /// The lines that have a checkpoint, ascending.
    pub fn lines(&self) -> Vec<usize> {
        (0..self.states.len()).map(|i| i * CHECKPOINT_STEP).collect()
    }

    /// The checkpoint's state at the start of `line`, if there is one.
    pub fn state_at(&self, line: usize) -> Option<LineState> {
        if !line.is_multiple_of(CHECKPOINT_STEP) {
            return None;
        }
        self.states.get(line / CHECKPOINT_STEP).copied()
    }

    /// The start for painting `line`: the nearest checkpoint at or above it when that is at most `SCAN_BOUND` lines
    /// away; else `FAR_START` lines above `line` (line 0 at the least), in the initial state, not exact.
    pub fn start_for(&self, line: usize) -> Start {
        let index = (line / CHECKPOINT_STEP).min(self.states.len() - 1);
        let checkpoint = index * CHECKPOINT_STEP;
        if line - checkpoint <= SCAN_BOUND {
            return Start { line: checkpoint, state: self.states[index], exact: true };
        }
        Start { line: line.saturating_sub(FAR_START), state: self.initial, exact: false }
    }

    /// An edit whose first changed line is `first_line` (text changed, or lines added or removed, at or after the
    /// start of that line): drops every checkpoint after `first_line`; the one of `first_line` itself stays.
    pub fn edit(&mut self, first_line: usize) {
        self.states.truncate(first_line / CHECKPOINT_STEP + 1);
    }

    /// Highlights lines `first .. first + count` (`text(i)` is line `i` without its line break) from `start_for(first)`
    /// and returns the spans of each of those lines. While scanning from an exact start it records the checkpoint
    /// of every line that is a multiple of `CHECKPOINT_STEP` it reaches; a scan from a guessed start records none.
    /// It asks `text` only for lines from the start to `first + count - 1`.
    pub fn paint<'t>(&mut self, highlight: &dyn LineHighlight, text: &dyn Fn(usize) -> &'t str, first: usize, count: usize) -> Vec<Vec<Span>> {
        let Ok(painted) = self.paint_with(highlight, |line| Ok::<_, Infallible>((text(line), true)), first, count);
        painted
    }

    /// `paint` over a text read as it is scanned: `text` is asked for each line once, in order, and the line is
    /// dropped before the next one. With each line it says whether that is the whole line; the state after a part of
    /// one is not the next line's, which then starts as the part's line did. An error of `text` ends the paint.
    pub fn paint_with<T: AsRef<str>, E>(
        &mut self,
        highlight: &dyn LineHighlight,
        mut text: impl FnMut(usize) -> Result<(T, bool), E>,
        first: usize,
        count: usize,
    ) -> Result<Vec<Vec<Span>>, E> {
        let start = self.start_for(first);
        let mut state = start.state;
        let mut painted = Vec::with_capacity(count);
        let mut scratch = Vec::new();
        for line in start.line..first + count {
            if start.exact && line.is_multiple_of(CHECKPOINT_STEP) && line / CHECKPOINT_STEP == self.states.len() {
                self.states.push(state);
            }
            let spans = if line < first { &mut scratch } else { painted.push(Vec::new()); painted.last_mut().expect("just pushed") };
            spans.clear();
            let (line, whole) = text(line)?;
            let after = highlight.line(line.as_ref(), state, spans);
            if whole {
                state = after;
            }
        }
        Ok(painted)
    }
}

#[cfg(test)]
#[path = "checkpoints_tests.rs"]
mod checkpoints_tests;
