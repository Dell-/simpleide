//! The search's slots of the tab's thread: its turns, the marks of rows and the replies.

use std::io;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use super::{Reply, Request, What, Worker};
use crate::find::{Matcher, Query};
use crate::highlight::Span;
use crate::large::find::{Bytes, Finding, Marking};
use crate::large::{Mark, Place, Refresh, Row};

/// Rows sent with the marks found in time, to be sent again with all of them.
pub(super) struct Unmarked {
    seq: u64,
    top: Place,
    top_line: Option<u64>,
    rows: Vec<Row>,
    spans: Vec<Vec<Span>>,
    marking: Marking,
}

/// `find`'s "go on?" on the thread: no while a request waits, which is kept for the thread's loop, or the channel is
/// gone.
fn none_waits<'a>(incoming: &'a Receiver<Request>, next: &'a mut Option<Request>) -> impl FnMut() -> bool + 'a {
    move || {
        if next.is_some() {
            return false;
        }
        match incoming.try_recv() {
            Ok(request) => {
                *next = Some(request);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        }
    }
}

impl Worker {
    pub(super) fn find(&mut self, seq: u64, query: Option<Query>, top: u64) {
        (self.finding, self.refused, self.unmarked) = (None, None, None);
        let Some(query) = query else { return };
        match Matcher::new(&query) {
            Ok(matcher) => {
                let (pieces, cap) = (self.setup.pieces, self.setup.find_cap);
                let finding = Finding::new(seq, matcher, query.text.is_empty(), top, self.format, pieces, cap);
                self.finding = Some(finding);
            }
            Err(error) => self.refused = Some((seq, error)),
        }
    }

    /// The file held is another version than the search read.
    pub(super) fn find_in_changed(&mut self, refresh: Refresh) {
        match refresh {
            Refresh::Kept => {}
            Refresh::Extended => {
                if let Some(finding) = &mut self.finding {
                    finding.grown(self.format);
                }
            }
            Refresh::Rebuilt => self.finding = self.finding.take().map(|finding| finding.restarted(self.format)),
        }
    }

    pub(super) fn answer_refused(&mut self, reply: &dyn Fn(Reply)) -> bool {
        let Some((seq, error)) = self.refused.take() else { return false };
        reply(Reply::Found { seq, found: Err(error) });
        true
    }

    /// Takes a waiting step further. True when it did something.
    pub(super) fn answer_step(&mut self, incoming: &Receiver<Request>, reply: &dyn Fn(Reply)) -> bool {
        let step = !self.gone && self.finding.as_ref().is_some_and(Finding::step_waits);
        if step {
            self.turn_find(incoming, reply);
        }
        step
    }

    /// Takes the search a turn further. True when it did something.
    pub(super) fn answer_find(&mut self, incoming: &Receiver<Request>, reply: &dyn Fn(Reply)) -> bool {
        let work = !self.gone && self.finding.as_ref().is_some_and(Finding::has_work);
        if work {
            self.turn_find(incoming, reply);
        }
        work
    }

    fn turn_find(&mut self, incoming: &Receiver<Request>, reply: &dyn Fn(Reply)) {
        let Some(finding) = &mut self.finding else { return };
        let (format, block, len) = (self.format, self.setup.block, self.len);
        let mut file = Bytes { source: self.reader.source_mut(), format, block, len };
        let turned = finding.turn(&mut file, &mut none_waits(incoming, &mut self.next));
        let seq = finding.seq;
        if let Some(found) = finding.news() {
            reply(Reply::Found { seq, found: Ok(found) });
        }
        if let Err(error) = turned {
            finding.stop();
            reply(Reply::Failed(What::Find(seq), error.kind()));
            // A step that failed is answered as well.
            if let Some(found) = finding.news() {
                reply(Reply::Found { seq, found: Ok(found) });
            }
        }
    }

    /// The marks of `rows` found within the time bound, and the search for the rest.
    pub(super) fn mark(&mut self, rows: &[Row]) -> (Vec<Vec<Mark>>, Option<Marking>) {
        let started = Instant::now();
        let bound = self.setup.marks_bound;
        let Some(finding) = &self.finding else { return (Vec::new(), None) };
        let (format, block, len) = (self.format, self.setup.block, self.len);
        let mut file = Bytes { source: self.reader.source_mut(), format, block, len };
        // A search that cannot read gives the rows no marks; the count's own reads report it.
        let mut marking = finding.marking(&mut file, rows).ok().flatten();
        let mut left = false;
        while let Some(search) = &mut marking {
            match search.turn(&mut file, &mut || started.elapsed() < bound) {
                Ok(false) if started.elapsed() < bound => continue,
                Ok(done) => left = !done,
                Err(_) => {}
            }
            break;
        }
        let marks = finding.marks(&mut self.reader, rows, marking.as_ref()).unwrap_or_default();
        (marks, marking.filter(|_| left))
    }

    /// Keeps `rows` while `marking` has more of their marks to find.
    pub(super) fn keep_unmarked(
        &mut self,
        seq: u64,
        top: Place,
        top_line: Option<u64>,
        rows: &[Row],
        spans: &[Vec<Span>],
        marking: Option<Marking>,
    ) {
        self.unmarked = marking.map(|marking| {
            let (rows, spans) = (rows.to_vec(), spans.to_vec());
            Unmarked { seq, top, top_line, rows, spans, marking }
        });
    }

    /// Takes the marks still sought a turn further, and sends their rows again once all are found. True when it did
    /// something.
    pub(super) fn answer_marks(&mut self, incoming: &Receiver<Request>, reply: &dyn Fn(Reply)) -> bool {
        let Some(mut unmarked) = self.unmarked.take() else { return false };
        let Some(finding) = &self.finding else { return false };
        let (format, block, len) = (self.format, self.setup.block, self.len);
        let mut file = Bytes { source: self.reader.source_mut(), format, block, len };
        let turned = unmarked.marking.turn(&mut file, &mut none_waits(incoming, &mut self.next));
        let marks: io::Result<_> = turned.and_then(|done| {
            done.then(|| finding.marks(&mut self.reader, &unmarked.rows, Some(&unmarked.marking))).transpose()
        });
        match marks {
            Ok(None) => self.unmarked = Some(unmarked),
            Ok(Some(marks)) => {
                let Unmarked { seq, top, top_line, rows, spans, .. } = unmarked;
                reply(Reply::Rows { seq, top, top_line, rows, spans, revealed: None, marks });
            }
            Err(_) => {}
        }
        true
    }
}
