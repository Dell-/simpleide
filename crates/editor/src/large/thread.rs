//! One thread per large tab: it owns the file and answers requests, the viewport's rows before the next
//! block of the index scan. Results are values; the thread names no GPUI type.

use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

mod copy;
mod disk;
mod find;
mod reach;
mod reveal;

use find::Unmarked;

pub use copy::{Copied, TextEnd};
use copy::Copying;
pub use reach::{Answer, Reach};
use reach::Reaching;
use disk::head_format;
use reveal::{Goal, Reveal};

use crate::disk::Stamp;
use crate::file::TextFormat;
use crate::find::{OVERLAP, PIECE, Pieces, Query, QueryError};
use crate::highlight::{LineHighlight, Span};
use crate::large::{
    BLOCK, CACHE_BOUND, FIND_CAP, Found, INDEX_STEP, LargeError, LineIndex, MARKS_BOUND, Mark, Painter, Place, Reader,
    Refresh, Row, Source, find::Finding,
};
use crate::os;

pub enum Request {
    /// The `count` rows from the row `move_by` rows after (negative: before) the place `at`, of which `full` fit
    /// wholly: the view never ends before its last full row. A newer request replaces one still waiting and ends a
    /// `Reveal` not yet answered.
    Rows { seq: u64, at: Anchor, move_by: i64, count: usize, full: usize },
    /// The rows with `line` (0-based) in the middle, answered once the scan has passed it. `column` (0-based, in
    /// characters) names the row of a line cut into rows.
    Reveal { seq: u64, line: u64, column: u64, count: usize, full: usize },
    /// The text between two ends, `from` first, answered by `Copied`. The thread reads it a block a turn, rows asked
    /// for meanwhile first; a newer copy replaces one still pending, which is then not answered. Before it answers it
    /// looks at the file anew through `open`, as for `Look`, reporting what changed by `Looked`: a rewritten or gone
    /// file drops the copy, an appended one does not.
    Copy { seq: u64, from: TextEnd, to: TextEnd, open: Open },
    /// The ends of `what` around `from`, given to `answer`. A newer one replaces one still waiting. `answer` is dropped
    /// unused when the file is rewritten or gone, or cannot be read.
    Reach { from: TextEnd, what: Reach, answer: Answer },
    /// Looks at the file anew through `open` and takes over what is there; answered by `Looked`.
    Look { open: Open },
    /// Searches the file for `query`, in the place of the search before; `None` closes the search. `top` is the byte of
    /// the view's top: the current match is the first that ends at or after it, the file's last when none does.
    /// Answered by `Found` with `seq`; a close is not answered.
    Find { seq: u64, query: Option<Query>, top: u64 },
    /// Makes the match after (`forwards`) or before the current one current, round the file's ends; answered by the
    /// search's `Found`. Steps that wait are each taken, opposite ones cancelling; a new query drops them.
    Step { forwards: bool },
    /// The rows with the one that holds byte `byte` in the middle, `revealed` naming it; no scan is waited for. A newer
    /// `Rows` ends it, as a `Reveal`.
    RevealByte { seq: u64, byte: u64, count: usize, full: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Looked {
    /// No new version to open: the file is the one held, or what is there cannot be read.
    Same,
    /// Nothing at the path, or something that is not a file. The thread holds no handle until a later `Look` finds one.
    Gone,
    /// Another version is open now, `len` bytes long; `refresh` says what became of the index. After `Gone` the same
    /// version is `Kept`. Requests answered before this were answered from the version before.
    Changed { refresh: Refresh, len: u64 },
}

impl Looked {
    /// What was asked in byte offsets of the version before means nothing any more.
    fn drops_offsets(self) -> bool {
        matches!(self, Looked::Gone | Looked::Changed { refresh: Refresh::Rebuilt, .. })
    }
}

/// Where a view starts, before the thread has found the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// A row start an earlier reply named.
    Row(Place),
    Byte(u64),
    /// The first row of this line (0-based); the end of the file past its last line.
    Line(u64),
    /// The last full rows of the file, found without the scan.
    End,
}

/// What a failure stopped. A failed open and a failed scan are final; rows that failed can be asked for again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Open,
    Rows(u64),
    Scan,
    Copy(u64),
    /// A read of the search `seq` failed: its places and its count stay, its end is not reached.
    Find(u64),
}

#[derive(Debug)]
pub enum Reply {
    /// The file is open; its length in bytes.
    Opened { len: u64 },
    /// The rows asked for by the request `seq`, or the same rows again once the scan has numbered more of them.
    Rows {
        seq: u64,
        top: Place,
        /// The number (0-based) of the line holding `top`, once the scan has passed it.
        top_line: Option<u64>,
        rows: Vec<Row>,
        /// The coloured parts of each row's text; empty for a file with no highlighter.
        spans: Vec<Vec<Span>>,
        /// Answering a `Reveal` or a `RevealByte`: the row start that holds its column or its byte.
        revealed: Option<Place>,
        /// While a search is set, the marks of each row; empty without one.
        marks: Vec<Vec<Mark>>,
    },
    /// What the search `seq` knows, sent after every turn that changed it; an error when its query cannot be searched.
    Found { seq: u64, found: Result<Found, QueryError> },
    /// The scan has read `scanned` bytes; `lines` is known once it is done. With `cut_lines` a line may be shown as
    /// more than one row.
    Scanned { scanned: u64, lines: Option<u64>, cut_lines: bool },
    Looked(Looked),
    /// The answer to the copy `seq`; `None` when the file it was asked of is rewritten or gone, or nothing lies between
    /// its ends.
    Copied { seq: u64, copied: Option<Copied> },
    Failed(What, io::ErrorKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub block: usize,
    pub step: u64,
    pub cache_bound: usize,
    /// The most places of matches a search keeps.
    pub find_cap: usize,
    /// The longest the rows wait for their marks.
    pub marks_bound: Duration,
    /// The pieces a long line is searched in.
    pub pieces: Pieces,
}

impl Setup {
    pub const PRODUCT: Setup = Setup {
        block: BLOCK,
        step: INDEX_STEP,
        cache_bound: CACHE_BOUND,
        find_cap: FIND_CAP,
        marks_bound: MARKS_BOUND,
        pieces: Pieces { piece: PIECE, overlap: OVERLAP },
    };
}

/// Makes the file's highlighter, called on the thread.
pub type MakeHighlighter = Box<dyn FnOnce() -> Option<Box<dyn LineHighlight>> + Send>;

/// Opens the file on the thread.
pub type Open = Box<dyn FnOnce() -> io::Result<(Box<dyn Source + Send>, Stamp)> + Send>;

pub fn open_file(path: &Path) -> io::Result<(File, Stamp)> {
    let file = os::open_regular(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((file, Stamp::of(&meta)?))
}

/// The handle of one thread; dropping it ends the thread, without waiting for a read in flight (AR-21).
pub struct LargeThread {
    requests: mpsc::Sender<Request>,
}

impl LargeThread {
    pub fn spawn(
        open: Open,
        setup: Setup,
        highlighter: MakeHighlighter,
        reply: impl Fn(Reply) + Send + 'static,
    ) -> io::Result<LargeThread> {
        static NUMBER: AtomicUsize = AtomicUsize::new(1);
        let (requests, incoming) = mpsc::channel();
        let name = format!("editor-large-{}", NUMBER.fetch_add(1, Ordering::Relaxed));
        std::thread::Builder::new().name(name).spawn(move || match Worker::new(open, setup, highlighter) {
            Ok(worker) => worker.serve(&incoming, &reply),
            Err(error) => reply(Reply::Failed(What::Open, error.kind())),
        })?;
        Ok(LargeThread { requests })
    }

    pub fn request(&self, request: Request) {
        // A thread that could not open the file has said so and is gone.
        let _ = self.requests.send(request);
    }
}

/// Rows asked for and not yet answered.
struct Wanted {
    seq: u64,
    at: Anchor,
    move_by: i64,
    count: usize,
    full: usize,
}

/// The rows of a view, the number of its top line and the coloured parts of each row.
type Shown = (Vec<Row>, Option<u64>, Vec<Vec<Span>>);

/// The view last answered, sent again once the scan can number more of it.
#[derive(Clone, Copy)]
struct View {
    seq: u64,
    top: Place,
    count: usize,
    full: usize,
}

struct Worker {
    setup: Setup,
    reader: Reader<Box<dyn Source + Send>>,
    format: TextFormat,
    index: LineIndex,
    /// The length of the version open.
    len: u64,
    painter: Option<Painter>,
    /// The file was not at its path at the last look: no handle is held until a look finds one.
    gone: bool,
    look: Option<Open>,
    wanted: Option<Wanted>,
    reveal: Option<Reveal>,
    reach: Option<Reaching>,
    copy: Option<Copying>,
    view: Option<View>,
    finding: Option<Finding>,
    /// A query that cannot be searched, not yet answered.
    refused: Option<(u64, QueryError)>,
    unmarked: Option<Unmarked>,
    /// A request a search has already taken from the channel.
    next: Option<Request>,
    /// Nothing is scanned before the first rows are asked for: what is shown comes first.
    asked: bool,
    /// Where the first row sent without a number starts, until the scan passes it.
    unnumbered: Option<u64>,
    scan_failed: bool,
}

impl Worker {
    fn new(open: Open, setup: Setup, highlighter: MakeHighlighter) -> io::Result<Worker> {
        let (mut source, stamp) = open()?;
        let format = head_format(&mut source)?;
        let len = stamp.len;
        Ok(Worker {
            setup,
            reader: Reader::new(source, format, setup.block, setup.cache_bound),
            format,
            index: LineIndex::new(format, setup.block, setup.step, stamp),
            len,
            painter: highlighter().map(Painter::new),
            gone: false,
            look: None,
            wanted: None,
            reveal: None,
            reach: None,
            copy: None,
            view: None,
            finding: None,
            refused: None,
            unmarked: None,
            next: None,
            asked: false,
            unnumbered: None,
            scan_failed: false,
        })
    }

    fn serve(mut self, incoming: &Receiver<Request>, reply: &dyn Fn(Reply)) {
        reply(Reply::Opened { len: self.len });
        loop {
            match self.next.take().map_or_else(|| incoming.try_recv(), Ok) {
                Ok(request) => {
                    self.take(request);
                    continue;
                }
                Err(TryRecvError::Disconnected) => return,
                Err(TryRecvError::Empty) => {}
            }
            if let Some(open) = self.look.take() {
                let looked = self.look_at(open);
                reply(Reply::Looked(looked));
                if looked.drops_offsets() {
                    self.reach = None;
                    if let Some(copy) = self.copy.take() {
                        reply(Reply::Copied { seq: copy.seq, copied: None });
                    }
                }
                continue;
            }
            if let Some(wanted) = self.wanted.take() {
                self.answer(wanted, reply);
                continue;
            }
            if self.answer_reach() {
                continue;
            }
            if self.answer_copy(reply) {
                continue;
            }
            if self.answer_reveal(reply) || self.answer_refused(reply) {
                continue;
            }
            if self.answer_step(incoming, reply) || self.answer_marks(incoming, reply) {
                continue;
            }
            if self.answer_find(incoming, reply) {
                continue;
            }
            if self.asked && !self.gone && !self.scan_failed && self.index.lines().is_none() {
                self.scan(reply);
                continue;
            }
            match incoming.recv() {
                Ok(request) => self.take(request),
                Err(_) => return,
            }
        }
    }

    fn take(&mut self, request: Request) {
        match request {
            Request::Look { open } => {
                self.look = Some(open);
                return;
            }
            Request::Copy { seq, from, to, open } => {
                self.copy = Some(Copying::new(seq, from, to, open));
                return;
            }
            // A search set while the file is gone waits for it.
            Request::Find { seq, query, top } => {
                self.find(seq, query, top);
                return;
            }
            // Asked before the view knew that the file is gone: the rows it shows stay.
            _ if self.gone => return,
            Request::Step { forwards } => {
                if let Some(finding) = &mut self.finding {
                    finding.step(forwards);
                }
                return;
            }
            Request::Reach { from, what, answer } => {
                self.reach = Some(Reaching::new(from, what, answer));
                return;
            }
            Request::Rows { seq, at, move_by, count, full } => {
                self.wanted = Some(Wanted { seq, at, move_by, count, full });
                self.reveal = None;
            }
            Request::Reveal { seq, line, column, count, full } => {
                self.reveal = Some(Reveal { seq, goal: Goal::Column { line, column }, count, full, walk: None });
            }
            Request::RevealByte { seq, byte, count, full } => {
                self.reveal = Some(Reveal { seq, goal: Goal::Byte(byte), count, full, walk: None });
            }
        }
        self.asked = true;
    }

    fn answer(&mut self, Wanted { seq, at, move_by, count, full }: Wanted, reply: &dyn Fn(Reply)) {
        let asked = match self.place(at, move_by, full) {
            Ok(place) => place,
            Err(kind) => return self.fail_rows(seq, at, kind, reply),
        };
        self.send(View { seq, top: asked, count, full }, None, reply);
    }

    /// The row start an anchor moved by `move_by` rows leads to.
    fn place(&mut self, at: Anchor, move_by: i64, full: usize) -> Result<Place, io::ErrorKind> {
        let place = match at {
            Anchor::Row(place) => {
                self.check_inside(place.byte)?;
                place
            }
            Anchor::Byte(byte) => {
                self.check_inside(byte)?;
                let rows = self.reader.rows_from_byte(&self.index, byte, 1).map_err(kind_of)?;
                start_of(rows.first(), byte)
            }
            Anchor::Line(line) => match self.reader.rows_from_line(&self.index, line, 1).map_err(kind_of)? {
                rows if rows.is_empty() => self.end(full)?,
                rows => start_of(rows.first(), 0),
            },
            Anchor::End => self.end(full)?,
        };
        let moved = if move_by < 0 {
            self.reader.row_back(place, move_by.unsigned_abs())
        } else {
            self.reader.row_forward(place, move_by.unsigned_abs())
        };
        moved.map_err(|error| error.kind())
    }

    fn end(&mut self, full: usize) -> Result<Place, io::ErrorKind> {
        let rows = self.reader.last_rows(&self.index, full).map_err(kind_of)?;
        Ok(start_of(rows.first(), 0))
    }

    /// Past the end of a file cut short there is nothing to show.
    fn check_inside(&mut self, byte: u64) -> Result<(), io::ErrorKind> {
        if byte > self.reader.source_mut().len().map_err(|e| e.kind())? {
            return Err(io::ErrorKind::UnexpectedEof);
        }
        Ok(())
    }

    fn fail_rows(&mut self, seq: u64, at: Anchor, kind: io::ErrorKind, reply: &dyn Fn(Reply)) {
        if kind == io::ErrorKind::UnexpectedEof {
            let byte = match at {
                Anchor::Row(place) => place.byte,
                Anchor::Byte(byte) => byte,
                Anchor::Line(_) | Anchor::End => 0,
            };
            let top = Place { byte, continuation: false };
            let (rows, spans, marks) = (Vec::new(), Vec::new(), Vec::new());
            reply(Reply::Rows { seq, top, top_line: None, rows, spans, revealed: None, marks });
        }
        reply(Reply::Failed(What::Rows(seq), kind));
    }

    /// Sends the rows of `view`, moved back so that the view does not end before its last full row.
    fn send(&mut self, mut view: View, revealed: Option<Place>, reply: &dyn Fn(Reply)) {
        match self.rows(&mut view) {
            Ok((rows, top_line, spans)) => {
                let without_number = rows.iter().find(|row| row.line.is_none() && !row.continuation);
                let top_unnumbered = (top_line.is_none() && !rows.is_empty()).then_some(view.top.byte);
                self.unnumbered = top_unnumbered.or(without_number.map(|row| row.bytes.start));
                self.view = Some(view);
                let (seq, top) = (view.seq, view.top);
                let (marks, marking) = self.mark(&rows);
                self.keep_unmarked(seq, top, top_line, &rows, &spans, marking);
                reply(Reply::Rows { seq, top, top_line, rows, spans, revealed, marks });
            }
            Err(kind) => self.fail_rows(view.seq, Anchor::Row(view.top), kind, reply),
        }
    }

    fn rows(&mut self, view: &mut View) -> Result<Shown, io::ErrorKind> {
        let mut rows = self.reader.rows_at(&self.index, view.top, view.count).map_err(kind_of)?;
        if rows.len() < view.full {
            let mut last = self.reader.last_rows(&self.index, view.full).map_err(kind_of)?;
            if let Some(first) = last.first()
                && first.bytes.start < view.top.byte
            {
                view.top = start_of(Some(first), 0);
                last.truncate(view.count);
                rows = last;
            }
        }
        let top_line = self.line_of(view.top, &rows)?;
        let spans = match &mut self.painter {
            Some(painter) => {
                let painted = painter.paint(&mut self.reader, &self.index, view.top, top_line, &rows);
                painted.map_err(|error| error.kind())?.spans
            }
            None => Vec::new(),
        };
        Ok((rows, top_line, spans))
    }

    /// The number of the line holding `top`, the first of `rows`, once the scan has passed it.
    fn line_of(&mut self, top: Place, rows: &[Row]) -> Result<Option<u64>, io::ErrorKind> {
        if let Some(line) = rows.first().and_then(|row| row.line) {
            return Ok(Some(line));
        }
        if !top.continuation || top.byte >= self.index.scanned() {
            return Ok(None);
        }
        self.reader.line_of(&self.index, top.byte).map_err(|error| error.kind())
    }

    fn scan(&mut self, reply: &dyn Fn(Reply)) {
        let source = self.reader.source_mut();
        let step = match source.len() {
            Ok(len) if len < self.len => Err(io::ErrorKind::UnexpectedEof),
            _ => self.index.scan_block(source).map_err(kind_of),
        };
        match step {
            Ok(_) => {
                let (scanned, lines) = (self.index.scanned(), self.index.lines());
                reply(Reply::Scanned { scanned, lines, cut_lines: self.index.cut_lines() });
                if let Some(view) = self.view
                    && self.unnumbered.is_some_and(|at| at < scanned || lines.is_some())
                {
                    self.send(view, None, reply);
                }
            }
            Err(kind) => {
                self.scan_failed = true;
                reply(Reply::Failed(What::Scan, kind));
            }
        }
    }
}

/// The row start of `row`, or the line start at `byte` when there is none.
fn start_of(row: Option<&Row>, byte: u64) -> Place {
    row.map_or(Place { byte, continuation: false }, |row| Place { byte: row.bytes.start, continuation: row.continuation })
}

fn kind_of(error: LargeError) -> io::ErrorKind {
    match error {
        LargeError::Io(error) => error.kind(),
        LargeError::NeedScan => io::ErrorKind::Other,
    }
}
