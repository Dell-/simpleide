//! The search from a place for one match: the first current one, and a step past the places kept.

use std::cell::Cell;
use std::io;
use std::ops::Range;

use super::sweep::{Bytes, Sweep};
use crate::find::{Matcher, Pieces};
use crate::large::{Source, bom_len};

pub(super) enum Want {
    /// The first match that ends at or after `top`; `seen` is the last one before.
    Top { top: u64, seen: Option<Range<u64>> },
    /// The first match that starts at or after this byte.
    After(u64),
    First,
    /// The last match that starts before `before` and ends at or before `limit`, looked for a stretch at a time.
    Back { limit: u64, before: u64, last: Option<Range<u64>> },
}

pub(super) struct Probe {
    want: Want,
    sweep: Option<Sweep>,
}

pub(super) enum Sought {
    More,
    Answer(Option<Range<u64>>),
}

impl Probe {
    pub(super) fn new(want: Want) -> Probe {
        Probe { want, sweep: None }
    }

    pub(super) fn back(limit: u64, before: u64) -> Probe {
        Probe::new(Want::Back { limit, before, last: None })
    }

    /// The start of the file's last line, when the search that just answered went from the file's start to its end.
    pub(super) fn searched_whole(&self, bom: u64, len: u64) -> Option<u64> {
        let sweep = self.sweep.as_ref().filter(|sweep| sweep.begin == bom && sweep.len >= len)?;
        matches!(self.want, Want::Top { .. }).then_some(sweep.line)
    }

    pub(super) fn turn<S: Source>(
        &mut self,
        file: &mut Bytes<'_, S>,
        matcher: &Matcher,
        pieces: Pieces,
        go_on: &mut impl FnMut() -> bool,
    ) -> io::Result<Sought> {
        let bom = bom_len(&file.format);
        let sweep = match &mut self.sweep {
            Some(sweep) => sweep,
            None => {
                let (block, overlap) = (file.block, pieces.overlap);
                let (place, window, inside, until) = match self.want {
                    Want::Top { top, .. } => (top, block, overlap, u64::MAX),
                    // From the match itself: one beside the counted places (far into a long line) is followed by its
                    // own neighbour, not by what a start further back would find.
                    Want::After(at) => (at, 0, 0, u64::MAX),
                    Want::First => (bom, block, overlap, u64::MAX),
                    Want::Back { before, .. } => (before.saturating_sub(block as u64).max(bom), block, overlap, before),
                };
                let begin = file.begin_at(place, window, inside)?;
                self.sweep.insert(Sweep::new(matcher, pieces, file.format, begin, until))
            }
        };
        let answered = Cell::new(false);
        let mut hit = None;
        let want = &mut self.want;
        let done = sweep.turn(
            file,
            |m, _| {
                if answered.get() {
                    return;
                }
                let wanted = match want {
                    Want::Top { top, seen } => {
                        let wanted = m.end >= *top;
                        if !wanted {
                            *seen = Some(m.clone());
                        }
                        wanted
                    }
                    Want::After(at) => m.start >= *at,
                    Want::First => true,
                    Want::Back { limit, before, last } => {
                        if m.start >= *before {
                            answered.set(true);
                        } else if m.end <= *limit {
                            *last = Some(m.clone());
                        }
                        false
                    }
                };
                if wanted {
                    hit = Some(m);
                    answered.set(true);
                }
            },
            || !answered.get() && go_on(),
        )?;
        if hit.is_some() {
            return Ok(Sought::Answer(hit));
        }
        if !done && !answered.get() {
            return Ok(Sought::More);
        }
        let begin = sweep.begin;
        let next = match &self.want {
            Want::Back { last: Some(last), .. } => return Ok(Sought::Answer(Some(last.clone()))),
            Want::Top { seen: Some(seen), .. } => return Ok(Sought::Answer(Some(seen.clone()))),
            // Round to the last match of the file, which lies before where this search began.
            Want::Top { .. } if begin > bom => Probe::back(u64::MAX, begin),
            Want::After(_) => Probe::new(Want::First),
            Want::Back { limit, .. } if begin > bom => Probe::back(*limit, begin),
            Want::Back { limit, .. } if *limit != u64::MAX => Probe::back(u64::MAX, file.len),
            Want::Top { .. } | Want::First | Want::Back { .. } => return Ok(Sought::Answer(None)),
        };
        *self = next;
        Ok(Sought::More)
    }
}
