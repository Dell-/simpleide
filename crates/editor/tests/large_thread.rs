//! The order of a large tab's thread: the viewport's rows before the next block of the index scan, the
//! latest request only, and the jumps and moves a view asks for. In `large_thread/disk.rs`: the look at a changed file
//! and the walk of a `Reveal` into a very long line; in `large_thread/copy.rs`: the copy; in `large_thread/reach.rs`:
//! the word of a double click; in `large_thread/find*.rs`: the search.

use std::collections::HashSet;
use std::io;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, SystemTime};

use editor::disk::Stamp;
use editor::highlight::{LineHighlight, languages};
use editor::large::{Anchor, LargeThread, Place, Reply, Request, Setup, Source, What};

#[path = "large_thread/copy.rs"]
mod copy;
#[path = "large_thread/disk.rs"]
mod disk;
#[path = "large_thread/find.rs"]
mod find;
#[path = "large_thread/find_file.rs"]
mod find_file;
#[path = "large_thread/find_marks.rs"]
mod find_marks;
#[path = "large_thread/find_oracle.rs"]
mod find_oracle;
#[path = "large_thread/reach.rs"]
mod reach;

const BLOCK: usize = 64;
const CAP: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Gate {
    held: Mutex<HashSet<u64>>,
    changed: Condvar,
    reads: Mutex<Vec<u64>>,
    read: Condvar,
    /// Every read at or past this offset fails.
    fail_from: Mutex<Option<u64>>,
}

impl Gate {
    fn hold(&self, offset: u64) {
        self.held.lock().unwrap().insert(offset);
    }

    fn release(&self, offset: u64) {
        self.held.lock().unwrap().remove(&offset);
        self.changed.notify_all();
    }

    fn wait_for_read(&self, offset: u64) {
        let reads = self.reads.lock().unwrap();
        let (_reads, wait) = self.read.wait_timeout_while(reads, CAP, |reads| !reads.contains(&offset)).unwrap();
        assert!(!wait.timed_out(), "no read at {offset}");
    }
}

struct Gated(Vec<u8>, Arc<Gate>);

impl Source for Gated {
    fn len(&self) -> io::Result<u64> {
        Ok(self.0.len() as u64)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.1.reads.lock().unwrap().push(offset);
        self.1.read.notify_all();
        let mut held = self.1.held.lock().unwrap();
        while held.contains(&offset) {
            let (next, wait) = self.1.changed.wait_timeout(held, CAP).unwrap();
            assert!(!wait.timed_out(), "the read at {offset} was never released");
            held = next;
        }
        drop(held);
        if self.1.fail_from.lock().unwrap().is_some_and(|from| offset >= from) {
            return Err(io::Error::other("injected"));
        }
        let start = (offset as usize).min(self.0.len());
        let n = buf.len().min(self.0.len() - start);
        buf[..n].copy_from_slice(&self.0[start..start + n]);
        Ok(n)
    }
}

/// 200 lines of 8 bytes: 25 blocks of 64.
fn thread_over(gate: &Arc<Gate>) -> (LargeThread, mpsc::Receiver<Reply>) {
    thread_of(gate, (0..200).flat_map(|n| format!("{n:<7}\n").into_bytes()).collect())
}

fn thread_of(gate: &Arc<Gate>, bytes: Vec<u8>) -> (LargeThread, mpsc::Receiver<Reply>) {
    let len = bytes.len() as u64;
    let source = Gated(bytes, gate.clone());
    let (send, replies) = mpsc::channel();
    let open = Box::new(move || {
        let stamp = Stamp { len, modified: SystemTime::now(), id: None };
        Ok((Box::new(source) as Box<dyn Source + Send>, stamp))
    });
    let setup = Setup { block: BLOCK, step: 4, cache_bound: 1024, ..Setup::PRODUCT };
    let thread = LargeThread::spawn(open, setup, Box::new(|| None), move |reply| {
        let _ = send.send(reply);
    })
    .unwrap();
    (thread, replies)
}

fn rows_at(at: Anchor, move_by: i64, count: usize) -> Request {
    Request::Rows { seq: 1, at, move_by, count, full: count }
}

fn reveal(line: u64, column: u64, full: usize) -> Request {
    Request::Reveal { seq: 2, line, column, count: full, full }
}

/// The next rows reply: its number, first row's byte, line, the texts and the place revealed.
struct View {
    seq: u64,
    top: u64,
    line: Option<u64>,
    texts: Vec<String>,
    revealed: Option<Place>,
}

fn view(replies: &mpsc::Receiver<Reply>) -> View {
    for _ in 0..200 {
        if let Reply::Rows { seq, top, top_line, rows, revealed, .. } = replies.recv_timeout(CAP).expect("no reply") {
            let texts = rows.iter().map(|row| row.text.trim_end().to_string()).collect();
            return View { seq, top: top.byte, line: top_line, texts, revealed };
        }
    }
    panic!("no rows in 200 replies");
}

fn scan_done(replies: &mpsc::Receiver<Reply>) {
    for _ in 0..200 {
        if let Reply::Scanned { lines: Some(_), .. } = replies.recv_timeout(CAP).expect("no reply") {
            return;
        }
    }
    panic!("the scan did not end");
}

#[derive(Debug, PartialEq)]
enum Got {
    Rows(u64, usize),
    Scanned(u64),
}

fn next(replies: &mpsc::Receiver<Reply>) -> Got {
    loop {
        match replies.recv_timeout(CAP).expect("no reply") {
            Reply::Opened { .. } | Reply::Looked(_) | Reply::Copied { .. } | Reply::Found { .. } => {}
            Reply::Rows { top, rows, .. } => return Got::Rows(top.byte, rows.len()),
            Reply::Scanned { scanned, .. } => return Got::Scanned(scanned),
            Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
        }
    }
}

// Breaks (bug): the viewport waiting for the whole scan, rows of a viewport the user has left being read.
#[test]
fn the_latest_rows_come_before_the_next_block_of_the_scan() {
    let gate = Arc::new(Gate::default());
    // The third block: the scan is mid-file and held when the rows are asked for.
    gate.hold(2 * BLOCK as u64);
    let (thread, replies) = thread_over(&gate);
    thread.request(rows_at(Anchor::Byte(0), 0, 3));
    assert_eq!(next(&replies), Got::Rows(0, 3));
    assert_eq!(next(&replies), Got::Scanned(64));
    assert_eq!(next(&replies), Got::Rows(0, 3), "numbered by the first block");
    assert_eq!(next(&replies), Got::Scanned(128));
    gate.wait_for_read(2 * BLOCK as u64);
    thread.request(rows_at(Anchor::Byte(800), 0, 2));
    thread.request(rows_at(Anchor::Byte(1200), 0, 4));
    gate.release(2 * BLOCK as u64);
    assert_eq!(next(&replies), Got::Scanned(192), "the block in flight ends");
    assert_eq!(next(&replies), Got::Rows(1200, 4), "the older request is dropped");
    assert_eq!(next(&replies), Got::Scanned(256), "the scan goes on");
}

// Breaks (bug): the scan stops at a viewport request, or a line count known before the end.
#[test]
fn the_scan_ends_with_the_line_count() {
    let gate = Arc::new(Gate::default());
    let (thread, replies) = thread_over(&gate);
    thread.request(rows_at(Anchor::Byte(0), 0, 1));
    let mut last = None;
    for _ in 0..80 {
        if let Reply::Scanned { lines, .. } = replies.recv_timeout(CAP).expect("no reply") {
            last = lines;
            if lines.is_some() {
                break;
            }
        }
    }
    assert_eq!(last, Some(201));
}

// Breaks (bug): a jump to the end that waits for the scan, or stops a row early or late.
#[test]
fn the_end_is_answered_before_the_scan_goes_on() {
    let gate = Arc::new(Gate::default());
    gate.hold(2 * BLOCK as u64);
    let (thread, replies) = thread_over(&gate);
    thread.request(rows_at(Anchor::Byte(0), 0, 3));
    gate.wait_for_read(2 * BLOCK as u64);
    thread.request(rows_at(Anchor::End, 0, 3));
    gate.release(2 * BLOCK as u64);
    let end = loop {
        let view = view(&replies);
        if view.top != 0 {
            break view;
        }
    };
    // The file ends with a line break: its last row is empty.
    assert_eq!((end.line, end.texts.as_slice()), (None, ["198".to_string(), "199".into(), String::new()].as_slice()));
}

// Breaks (bug): a move that drifts, or one that goes before the first row or leaves empty rows after the last.
#[test]
fn a_move_goes_that_many_rows_and_stops_at_both_ends() {
    let gate = Arc::new(Gate::default());
    let (thread, replies) = thread_over(&gate);
    let from = Anchor::Row(Place { byte: 80, continuation: false });
    let moves = [(from, 3, 104, 13), (from, -3, 56, 7), (from, -30, 0, 0), (from, 1000, 198 * 8, 198)];
    thread.request(rows_at(Anchor::Byte(0), 0, 3));
    scan_done(&replies);
    for (seq, (at, by, top, line)) in (10..).zip(moves) {
        thread.request(Request::Rows { seq, at, move_by: by, count: 3, full: 3 });
        let view = view_of(&replies, seq);
        assert_eq!(view.top, top, "by {by}");
        scan_done_or(view.line, line);
    }
    thread.request(Request::Rows { seq: 20, at: Anchor::Line(7), move_by: 0, count: 3, full: 3 });
    assert_eq!(view_of(&replies, 20).texts, ["7", "8", "9"]);
    thread.request(Request::Rows { seq: 21, at: Anchor::Line(5000), move_by: 0, count: 3, full: 3 });
    assert_eq!(view_of(&replies, 21).texts, ["198", "199", ""]);
}

/// The rows of the request `seq`, past any sent again for an earlier one.
fn view_of(replies: &mpsc::Receiver<Reply>, seq: u64) -> View {
    loop {
        let view = view(replies);
        if view.seq == seq {
            return view;
        }
    }
}

/// A line number, where the scan has passed the row.
fn scan_done_or(shown: Option<u64>, line: u64) {
    assert!(shown.is_none_or(|shown| shown == line), "{shown:?}, expected {line}");
}

// Breaks (bug): rows of a place not yet scanned, a reveal forgotten, a reveal that wins over a later scroll.
#[test]
fn a_reveal_waits_for_the_scan_to_pass_its_line() {
    let gate = Arc::new(Gate::default());
    gate.hold(2 * BLOCK as u64);
    let (thread, replies) = thread_over(&gate);
    thread.request(rows_at(Anchor::Byte(0), 0, 5));
    thread.request(reveal(100, 0, 5));
    gate.wait_for_read(2 * BLOCK as u64);
    // Only the rows asked for have been answered while the line is not scanned.
    for reply in replies.try_iter() {
        assert!(!matches!(reply, Reply::Rows { seq: 2, .. }));
    }
    gate.release(2 * BLOCK as u64);
    let revealed = loop {
        let view = view(&replies);
        if view.seq == 2 {
            break view;
        }
    };
    assert_eq!((revealed.line, revealed.texts[2].as_str()), (Some(98), "100"));
    assert_eq!(revealed.revealed, Some(Place { byte: 800, continuation: false }));
    scan_done(&replies);
    thread.request(reveal(5000, 0, 3));
    loop {
        let view = view(&replies);
        if view.texts.len() == 3 {
            assert_eq!(view.texts, ["198", "199", ""], "past the last line: the end");
            break;
        }
    }
}

// Breaks (bug): a scroll the user made that the line revealed later takes back.
#[test]
fn a_scroll_ends_a_reveal_still_waiting() {
    let gate = Arc::new(Gate::default());
    gate.hold(2 * BLOCK as u64);
    let (thread, replies) = thread_over(&gate);
    thread.request(rows_at(Anchor::Byte(0), 0, 5));
    thread.request(reveal(100, 0, 5));
    gate.wait_for_read(2 * BLOCK as u64);
    thread.request(rows_at(Anchor::Byte(8), 0, 5));
    gate.release(2 * BLOCK as u64);
    for _ in 0..200 {
        match replies.recv_timeout(CAP).expect("no reply") {
            Reply::Rows { seq, .. } => assert_eq!(seq, 1),
            Reply::Scanned { lines: Some(_), .. } => return,
            _ => {}
        }
    }
    panic!("the scan did not end");
}

// Breaks (bug): a column far into a line cut into rows that lands on the line's first row.
#[test]
fn a_reveal_names_the_row_that_holds_its_column() {
    let gate = Arc::new(Gate::default());
    let text = "a\n".repeat(20) + &"b".repeat(10_000) + "\n" + &"c\n".repeat(20);
    let (thread, replies) = thread_of(&gate, text.into_bytes());
    thread.request(rows_at(Anchor::Byte(0), 0, 5));
    for (column, byte) in [(10, 40), (5_000, 40 + 4_096), (9_999, 40 + 8_192), (20_000, 40 + 8_192)] {
        thread.request(reveal(20, column, 5));
        let view = loop {
            let view = view(&replies);
            if view.revealed.is_some() {
                break view;
            }
        };
        assert_eq!(view.revealed.map(|place| place.byte), Some(byte), "column {column}");
    }
}

/// The next failure, after whatever else is sent.
fn failure(replies: &mpsc::Receiver<Reply>) -> What {
    for _ in 0..200 {
        if let Reply::Failed(what, _) = replies.recv_timeout(CAP).expect("no reply") {
            return what;
        }
    }
    panic!("no failure in 200 replies");
}

// Breaks (bug): a scroll bar with no length to map to.
#[test]
fn the_length_of_the_file_comes_first() {
    let gate = Arc::new(Gate::default());
    let (_thread, replies) = thread_over(&gate);
    assert!(matches!(replies.recv_timeout(CAP).expect("no reply"), Reply::Opened { len: 1600 }));
}

// Breaks (bug): rows that failed once taken for the end of the view; a failed scan that leaves a reveal
// waiting without a sign.
#[test]
fn a_failure_says_what_failed_and_only_the_scans_is_final() {
    let gate = Arc::new(Gate::default());
    *gate.fail_from.lock().unwrap() = Some(10 * BLOCK as u64);
    // The scan stops short of its failure until both requests are there.
    let held = 5 * BLOCK as u64;
    gate.hold(held);
    let (thread, replies) = thread_over(&gate);
    thread.request(Request::Rows { seq: 7, at: Anchor::Byte(1200), move_by: 0, count: 3, full: 3 });
    assert_eq!(failure(&replies), What::Rows(7));
    thread.request(rows_at(Anchor::Byte(8), 0, 3));
    thread.request(reveal(150, 0, 3));
    gate.release(held);
    assert_eq!(view(&replies).texts, ["1", "2", "3"]);
    assert_eq!(failure(&replies), What::Scan);
    assert_eq!(failure(&replies), What::Rows(2), "the reveal that cannot be answered");
    thread.request(reveal(160, 0, 3));
    assert_eq!(failure(&replies), What::Rows(2), "nor a later one");
    thread.request(rows_at(Anchor::Byte(16), 0, 3));
    assert_eq!(view(&replies).texts, ["2", "3", "4"]);
}

// Breaks (bug): the highlighter run by the caller, rows that arrive without their colours.
#[test]
fn the_rows_arrive_coloured_by_the_tabs_thread() {
    let source = Gated(b"// a comment\n".to_vec(), Arc::default());
    let open = Box::new(move || {
        let stamp = Stamp { len: 13, modified: SystemTime::now(), id: None };
        Ok((Box::new(source) as Box<dyn Source + Send>, stamp))
    });
    let (picked, picker) = mpsc::channel();
    let language = Box::new(move || {
        picked.send(std::thread::current().name().map(str::to_string)).unwrap();
        let all = Box::leak(Box::new(languages()));
        let rust = all.iter().find(|language| language.files.extensions.contains(&"rs"));
        rust.map(|language| Box::new(language) as Box<dyn LineHighlight>)
    });
    let (send, replies) = mpsc::channel();
    let setup = Setup { block: BLOCK, step: 4, cache_bound: 1024, ..Setup::PRODUCT };
    let thread = LargeThread::spawn(open, setup, language, move |reply| {
        let _ = send.send(reply);
    })
    .unwrap();
    thread.request(rows_at(Anchor::Byte(0), 0, 1));
    let spans = loop {
        if let Reply::Rows { spans, .. } = replies.recv_timeout(CAP).unwrap() {
            break spans;
        }
    };
    assert_eq!(spans[0][0].class, "comment");
    assert!(picker.recv_timeout(CAP).unwrap().unwrap().starts_with("editor-large-"));
}

/// A source that gives one byte a read, as a read may stop short.
struct Trickle(Vec<u8>);

impl Source for Trickle {
    fn len(&self) -> io::Result<u64> {
        Ok(self.0.len() as u64)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let Some(&byte) = self.0.get(offset as usize) else { return Ok(0) };
        buf[0] = byte;
        Ok(1)
    }
}

// Breaks (bug): a UTF-16 file read as UTF-8 because the first read gave one byte of its mark.
#[test]
fn the_encoding_is_found_when_a_read_stops_short() {
    let bytes: Vec<u8> = "\u{FEFF}one\ntwo".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let len = bytes.len() as u64;
    let open = Box::new(move || {
        let stamp = Stamp { len, modified: SystemTime::now(), id: None };
        Ok((Box::new(Trickle(bytes)) as Box<dyn Source + Send>, stamp))
    });
    let (send, replies) = mpsc::channel();
    let setup = Setup { block: BLOCK, step: 4, cache_bound: 1024, ..Setup::PRODUCT };
    let thread = LargeThread::spawn(open, setup, Box::new(|| None), move |reply| {
        let _ = send.send(reply);
    })
    .unwrap();
    thread.request(rows_at(Anchor::Byte(0), 0, 2));
    assert_eq!(view(&replies).texts, ["one", "two"]);
}
