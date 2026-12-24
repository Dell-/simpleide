//! The search of a large file: the matches `editor::find` gives for the file's lines, told as their bytes in
//! the file; the places kept and the count; the searches from a place; the marks of rows. It reads into buffers of its
//! own, never through the rows' cache, and blocks: the tab's thread calls it a turn at a time.

use std::io;
use std::ops::Range;

use crate::file::TextFormat;
use crate::find::{Matcher, Pieces};
use crate::large::{Source, bom_len};

mod marks;
mod probe;
mod sweep;

pub(super) use marks::Marking;
use probe::{Probe, Sought, Want};
pub(in crate::large) use sweep::Bytes;
use sweep::{Begin, Sweep};

/// What a search knows of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The matches found so far.
    pub count: u64,
    /// The whole file is searched: `count` is all of it.
    pub done: bool,
    /// The current match; `None` while none is found, and when there is none.
    pub current: Option<Current>,
    /// A match of a long line reached the end of a piece and was cut (`find::Search::cut`).
    pub cut: bool,
    /// The query names a line end (`find::Matcher::names_line_end`); it can still match, as `a|\n` matches "a".
    pub line_end: bool,
    /// The steps asked of this search and answered; the queued ones count once the last of them is.
    pub steps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub bytes: Range<u64>,
    /// Its number among the matches, from 1; `None` while the places kept do not hold it.
    pub number: Option<u64>,
}

/// A part of a row's text that a match covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// Bytes of the row's `text`, on character boundaries.
    pub range: Range<usize>,
    pub current: bool,
}

pub(super) struct Finding {
    pub seq: u64,
    matcher: Matcher,
    /// The query has no text: nothing is read for it.
    empty: bool,
    pieces: Pieces,
    cap: usize,
    top: u64,
    /// The search from the file's top, while it runs.
    count: Option<Sweep>,
    done: bool,
    total: u64,
    /// The bytes of the first `cap` matches.
    kept: Vec<Range<u64>>,
    cut: bool,
    /// The start of the last line counted, and the matches in it: a file that grew is counted again from there.
    line: u64,
    in_line: u64,
    current: Option<Range<u64>>,
    /// The search for the first current match.
    seek: Option<Probe>,
    /// The count's paused search has taken the old end of a file that grew for the last line's.
    grew: bool,
    /// A current match in the lines counted anew, not yet found there again.
    unseen: Option<Range<u64>>,
    /// The steps asked and not yet taken, forwards less backwards; zero is still to be answered.
    steps: Option<i64>,
    /// The search of a step past the places kept.
    stepping: Option<Probe>,
    /// The steps ever asked, and `Found::steps`.
    asked: u64,
    answered: u64,
    told: Option<Found>,
}

impl Finding {
    pub(super) fn new(
        seq: u64,
        matcher: Matcher,
        empty: bool,
        top: u64,
        format: TextFormat,
        pieces: Pieces,
        cap: usize,
    ) -> Finding {
        let bom = bom_len(&format);
        let count = (!empty).then(|| Sweep::new(&matcher, pieces, format, Begin::line(bom), u64::MAX));
        Finding {
            seq,
            matcher,
            empty,
            pieces,
            cap,
            top,
            count,
            done: empty,
            total: 0,
            kept: Vec::new(),
            cut: false,
            line: bom,
            in_line: 0,
            current: None,
            seek: (!empty).then(|| Probe::new(Want::Top { top, seen: None })),
            grew: false,
            unseen: None,
            steps: None,
            stepping: None,
            asked: 0,
            answered: 0,
            told: None,
        }
    }

    /// The same query over the file as it is now.
    pub(super) fn restarted(self, format: TextFormat) -> Finding {
        let asked = self.asked;
        Finding { asked, ..Finding::new(self.seq, self.matcher, self.empty, self.top, format, self.pieces, self.cap) }
    }

    /// The file grew: a count that has taken its end for the last line's goes back to that line's start, once it has
    /// searched all it read.
    pub(super) fn grown(&mut self, format: TextFormat) {
        if self.empty {
            return;
        }
        match &self.count {
            Some(sweep) if !sweep.last => {
                let line = sweep.line;
                self.doubt_current(line);
            }
            Some(_) => self.grew = true,
            None => self.recount(format),
        }
    }

    fn recount(&mut self, format: TextFormat) {
        self.grew = false;
        self.total -= self.in_line;
        self.in_line = 0;
        self.kept.truncate(self.kept.partition_point(|m| m.start < self.line));
        self.doubt_current(self.line);
        self.count = Some(Sweep::new(&self.matcher, self.pieces, format, Begin::line(self.line), u64::MAX));
        self.done = false;
        self.told = None;
    }

    /// Remembers a current match at or after `from`, which the appended text may change. One remembered already stays,
    /// though a later growth counts anew from past it.
    fn doubt_current(&mut self, from: u64) {
        if self.unseen != self.current {
            self.unseen = self.current.clone().filter(|m| m.start >= from);
        }
    }

    /// At the count's end: looks for a current match again where the appended text changed it, or where it came only
    /// after the search for one.
    fn seek_anew(&mut self) {
        let top = match self.unseen.take() {
            Some(old) if self.current.as_ref() == Some(&old) => old.start + 1,
            _ if self.current.is_none() && self.total > 0 => self.top,
            _ => return,
        };
        self.seek = Some(Probe::new(Want::Top { top, seen: None }));
    }

    pub(super) fn step(&mut self, forwards: bool) {
        self.asked += 1;
        *self.steps.get_or_insert(0) += if forwards { 1 } else { -1 };
    }

    /// A step can be taken further now.
    pub(super) fn step_waits(&self) -> bool {
        self.stepping.is_some() || (self.steps.is_some() && self.seek.is_none())
    }

    pub(super) fn has_work(&self) -> bool {
        self.step_waits() || self.seek.is_some() || self.count.is_some() || self.told.is_none()
    }

    /// A read failed: what is known stays, and nothing more is searched.
    pub(super) fn stop(&mut self) {
        (self.count, self.seek, self.steps, self.stepping) = (None, None, None, None);
    }

    /// What is known, when it differs from what was told last.
    pub(super) fn news(&mut self) -> Option<Found> {
        let current = self.current.clone().map(|bytes| Current { number: self.number(&bytes), bytes });
        if self.steps.is_none() && self.stepping.is_none() {
            self.answered = self.asked;
        }
        let (line_end, steps) = (self.matcher.names_line_end(), self.answered);
        let found = Found { count: self.total, done: self.done, current, cut: self.cut, line_end, steps };
        if self.told.as_ref() == Some(&found) {
            return None;
        }
        self.told = Some(found.clone());
        Some(found)
    }

    fn number(&self, bytes: &Range<u64>) -> Option<u64> {
        let at = self.kept.binary_search_by_key(&bytes.start, |m| m.start).ok()?;
        (self.kept[at] == *bytes).then_some(at as u64 + 1)
    }

    /// One turn of the first of these that is left: a step, the current match, the count.
    pub(super) fn turn<S: Source>(
        &mut self,
        file: &mut Bytes<'_, S>,
        go_on: &mut impl FnMut() -> bool,
    ) -> io::Result<()> {
        if self.seek.is_none()
            && self.stepping.is_none()
            && let Some(steps) = self.steps.take()
        {
            if steps == 0 {
                self.told = None;
                return Ok(());
            }
            self.steps = (steps.abs() > 1).then(|| steps - steps.signum());
            self.take_step(steps > 0);
            if self.stepping.is_none() {
                return Ok(());
            }
        }
        if let Some(probe) = &mut self.stepping {
            if let Sought::Answer(found) = probe.turn(file, &self.matcher, self.pieces, go_on)? {
                self.stepping = None;
                self.current = found.or(self.current.take());
                // A step is answered even where it lands on the same match.
                self.told = None;
            }
        } else if let Some(probe) = &mut self.seek {
            if let Sought::Answer(found) = probe.turn(file, &self.matcher, self.pieces, go_on)? {
                // None in all of the file: the count has nothing to add.
                if found.is_none()
                    && let Some(line) = probe.searched_whole(bom_len(&file.format), file.len)
                {
                    (self.line, self.count, self.done) = (line, None, true);
                }
                self.seek = None;
                self.current = found;
            }
        } else {
            self.count_on(file, go_on)?;
        }
        Ok(())
    }

    /// Makes the neighbour of the current match current when it is a place kept, else sets out to look for it.
    fn take_step(&mut self, forwards: bool) {
        let Some(current) = self.current.clone() else {
            self.told = None;
            return;
        };
        let neighbour = self.number(&current).and_then(|number| {
            let number = number as usize;
            if forwards {
                let last = self.done && self.total == number as u64;
                self.kept.get(number).or_else(|| self.kept.first().filter(|_| last))
            } else if number > 1 {
                self.kept.get(number - 2)
            } else {
                self.kept.last().filter(|_| self.done && self.total == self.kept.len() as u64)
            }
        });
        match neighbour {
            Some(neighbour) => {
                self.current = Some(neighbour.clone());
                self.told = None;
            }
            None if forwards => self.stepping = Some(Probe::new(Want::After(current.end))),
            None => self.stepping = Some(Probe::back(current.start, current.start)),
        }
    }

    fn count_on<S: Source>(&mut self, file: &mut Bytes<'_, S>, go_on: &mut impl FnMut() -> bool) -> io::Result<()> {
        let Some(sweep) = &mut self.count else { return Ok(()) };
        let Finding { total, kept, cap, line, in_line, unseen, .. } = self;
        let done = sweep.turn(
            file,
            |m, last_line| {
                if last_line != *line {
                    (*line, *in_line) = (last_line, 0);
                }
                *total += 1;
                if unseen.as_ref() == Some(&m) {
                    *unseen = None;
                }
                *in_line += u64::from(m.start >= last_line);
                if kept.len() < *cap {
                    kept.push(m);
                }
            },
            go_on,
        );
        self.cut |= sweep.search.cut();
        let done = done?;
        if sweep.line != self.line {
            (self.line, self.in_line) = (sweep.line, 0);
        }
        if done {
            self.count = None;
            if self.grew {
                self.recount(file.format);
            } else {
                self.done = true;
                self.seek_anew();
            }
        }
        Ok(())
    }
}
