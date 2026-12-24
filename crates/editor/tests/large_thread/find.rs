//! The search of the tab's thread: its answers, its steps and its turns. The matches against a text tab's are
//! in `find_oracle.rs`, a changed file and failures in `find_file.rs`, the marks of the rows in `find_marks.rs`.

use std::ops::Range;
use std::sync::mpsc::RecvTimeoutError;

use editor::find::{Pieces, Query};
use editor::large::{Found, Mark, Open, Row};

use super::disk::opening;
use super::*;

pub(super) fn literal(text: &str) -> Query {
    Query { text: text.into(), ..Query::default() }
}

pub(super) fn expression(text: &str) -> Query {
    Query { text: text.into(), match_case: true, expression: true, ..Query::default() }
}

/// Blocks of `block` bytes; the marks' time bound is out of reach unless a test lowers it.
pub(super) fn sizes(block: usize) -> Setup {
    let marks_bound = Duration::from_secs(3600);
    Setup { block, step: 4, cache_bound: 1 << 20, marks_bound, ..Setup::PRODUCT }
}

pub(super) struct Rows {
    pub(super) rows: Vec<Row>,
    pub(super) marks: Vec<Vec<Mark>>,
}

/// The current match as its bytes in the file and its number.
pub(super) type At = Option<(Range<u64>, Option<u64>)>;

pub(super) fn at(found: &Found) -> At {
    found.current.as_ref().map(|current| (current.bytes.clone(), current.number))
}

pub(super) struct Tab {
    pub(super) gate: Arc<Gate>,
    pub(super) thread: LargeThread,
    pub(super) replies: mpsc::Receiver<Reply>,
}

impl Tab {
    pub(super) fn new(bytes: impl Into<Vec<u8>>, setup: Setup) -> Tab {
        let gate = Arc::new(Gate::default());
        let open = opening(&gate, &bytes.into(), 1);
        Tab::opening(gate, open, setup)
    }

    fn opening(gate: Arc<Gate>, open: Open, setup: Setup) -> Tab {
        let (send, replies) = mpsc::channel();
        let thread = LargeThread::spawn(open, setup, Box::new(|| None), move |reply| {
            let _ = send.send(reply);
        })
        .unwrap();
        assert!(matches!(replies.recv_timeout(CAP).expect("no reply"), Reply::Opened { .. }));
        Tab { gate, thread, replies }
    }

    pub(super) fn find(&self, seq: u64, query: Query, top: u64) {
        self.thread.request(Request::Find { seq, query: Some(query), top });
    }

    pub(super) fn close(&self, seq: u64) {
        self.thread.request(Request::Find { seq, query: None, top: 0 });
    }

    /// The next reply; a failure is the test's.
    pub(super) fn next(&self) -> Reply {
        match self.replies.recv_timeout(CAP).expect("no reply") {
            Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
            reply => reply,
        }
    }

    /// The next answer of the search `seq` that `wanted` accepts.
    pub(super) fn until(&self, seq: u64, wanted: impl Fn(&Found) -> bool) -> Found {
        for _ in 0..100_000 {
            if let Reply::Found { seq: answered, found } = self.next()
                && answered == seq
            {
                let found = found.expect("the query was refused");
                if wanted(&found) {
                    return found;
                }
            }
        }
        panic!("the search {seq} never answered as wanted");
    }

    /// The whole file searched and the current match named with its number.
    pub(super) fn counted(&self, seq: u64) -> Found {
        self.until(seq, |found| {
            found.done && (found.count == 0 || found.current.as_ref().is_some_and(|c| c.number.is_some()))
        })
    }

    /// Steps from `from`: the answer with another current match.
    pub(super) fn step(&self, seq: u64, forwards: bool, from: &Found) -> Found {
        self.thread.request(Request::Step { forwards });
        self.until(seq, |found| found.current.is_some() && found.current != from.current)
    }

    pub(super) fn ask_rows(&self, seq: u64, at: Anchor, count: usize) {
        self.thread.request(Request::Rows { seq, at, move_by: 0, count, full: count });
    }

    /// The next rows of the request `seq`, past whatever else is sent.
    pub(super) fn rows_of(&self, seq: u64) -> Rows {
        for _ in 0..100_000 {
            if let Reply::Rows { seq: answered, rows, marks, .. } = self.next()
                && answered == seq
            {
                return Rows { rows, marks };
            }
        }
        panic!("no rows for the request {seq}");
    }

    pub(super) fn rows(&self, seq: u64, at: Anchor, count: usize) -> Rows {
        self.ask_rows(seq, at, count);
        self.rows_of(seq)
    }

    /// Takes what was sent while the thread is held, and gives the last answer of the search among it.
    fn drain(&self) -> Option<Found> {
        let mut last = None;
        for reply in self.replies.try_iter() {
            match reply {
                Reply::Found { found, .. } => last = found.ok(),
                Reply::Failed(what, error) => panic!("the thread failed: {what:?}: {error}"),
                _ => {}
            }
        }
        last
    }
}

/// 200 lines of 8 bytes, each with one "x": 25 blocks of 64.
fn x_lines() -> Vec<u8> {
    (0..200).flat_map(|n| format!("x{n:06}\n").into_bytes()).collect()
}

/// Steps the way `steps` say and checks each current match.
pub(super) fn walk(tab: &Tab, seq: u64, from: Found, steps: &[(bool, Range<u64>, Option<u64>)]) {
    let mut found = from;
    for (i, (forwards, bytes, number)) in steps.iter().enumerate() {
        found = tab.step(seq, *forwards, &found);
        assert_eq!(at(&found), Some((bytes.clone(), *number)), "step {i}");
    }
}

// Breaks (bug): every place kept (memory grows with the matches), or a count that stops at the cap; a step that stops
// at the last kept place, or takes the last kept one for the last of the file.
#[test]
fn past_100_000_places_the_count_goes_on_and_a_step_still_goes_round() {
    let tab = Tab::new("a\n".repeat(100_000) + "a", Setup::PRODUCT);
    tab.find(1, literal("a"), 0);
    let first = tab.counted(1);
    assert_eq!((first.count, at(&first)), (100_001, Some((0..1, Some(1)))));
    let steps = [
        (false, 200_000..200_001, None),
        (false, 199_998..199_999, Some(100_000)),
        (true, 200_000..200_001, None),
        (true, 0..1, Some(1)),
    ];
    walk(&tab, 1, first, &steps);
}

// Breaks (bug): a step past the kept places that looks only in one block, takes the first match of a line backwards,
// stays in the line of the current match or leaves it too early, or gives a number to a place that is not kept.
#[test]
fn past_the_kept_places_steps_search_from_the_current_match() {
    // Matches at 0, 2, 4, 6 and, ten lines without one later, 68.
    let bytes = "x\nx\nx x\n".to_string() + &"-----\n".repeat(10) + "x\n";
    let tab = Tab::new(bytes, Setup { find_cap: 2, ..sizes(16) });
    tab.find(1, literal("x"), 0);
    let first = tab.counted(1);
    assert_eq!((first.count, at(&first)), (5, Some((0..1, Some(1)))));
    let steps = [
        (true, 2..3, Some(2)),
        (true, 4..5, None),
        (true, 6..7, None),
        (true, 68..69, None),
        (true, 0..1, Some(1)),
        (false, 68..69, None),
        (false, 6..7, None),
        (false, 4..5, None),
        (false, 2..3, Some(2)),
    ];
    walk(&tab, 1, first, &steps);
}

// Breaks (bug): a step onto the match that is current already taken for nothing to tell, so that the view waits for an
// answer that never comes.
#[test]
fn a_step_that_lands_on_the_same_match_is_answered() {
    let tab = Tab::new("one ab two\n", sizes(64));
    tab.find(1, literal("ab"), 0);
    let only = tab.counted(1);
    // The rows' answer comes after all the search has sent so far.
    tab.rows(2, Anchor::Byte(0), 1);
    for forwards in [true, false] {
        tab.thread.request(Request::Step { forwards });
        let answer = tab.until(1, |_| true);
        assert_eq!((answer.count, at(&answer)), (1, Some((4..6, Some(1)))), "forwards {forwards}");
    }
    assert_eq!(at(&only), Some((4..6, Some(1))));
}

// Breaks (bug): the first match shown only once the file is read up to the view (minutes at 4 GB); a current match
// taken from the file's top and not from the view; no way round to the last match from below it.
#[test]
fn a_view_far_down_is_answered_before_the_file_is_searched_from_its_top() {
    let line = |n: u32| if n.is_multiple_of(10) { format!("err{n:04}\n") } else { format!("x{n:06}\n") };
    let tab = Tab::new((0..200).map(line).collect::<String>(), sizes(64));
    tab.gate.hold(0);
    tab.find(1, literal("err"), 1240);
    let early = tab.until(1, |found| found.current.is_some());
    assert_eq!((at(&early), early.done), (Some((1280..1283, None)), false));
    tab.gate.release(0);
    let all = tab.counted(1);
    assert_eq!((all.count, at(&all)), (20, Some((1280..1283, Some(17)))));

    tab.find(2, literal("err"), 1560);
    let last = tab.counted(2);
    assert_eq!(at(&last), Some((1520..1523, Some(20))), "none below the view: the file's last");
}

// Breaks (bug): a search from the view's top that starts at the view itself: "aa" half a match off the counted places,
// which never gets a number.
#[test]
fn a_current_match_lies_on_the_counted_places() {
    let tab = Tab::new(format!("xx\n{}\nb\n", "a".repeat(21)), sizes(64));
    tab.find(1, literal("aa"), 8);
    let current = tab.counted(1);
    assert_eq!((current.count, at(&current)), (10, Some((7..9, Some(3)))));
    walk(&tab, 1, current, &[(false, 5..7, Some(2))]);
}

// Breaks (bug): a search from a place that reads a whole line back to its start (gigabytes); a numberless current match
// given a number, or left without its mark; steps that stay beside the counted places after the line ends.
#[test]
fn far_into_a_long_line_a_match_beside_the_counted_places_has_no_number() {
    // A line of 200,000 "a" from byte 1, then a line "aaa" at byte 200,002.
    let tab = Tab::new(format!("\n{}\naaa\n", "a".repeat(200_000)), sizes(1024));
    tab.gate.hold(0);
    tab.find(1, literal("aaa"), 199_992);
    // 64 KiB before the view's top is byte 134,456, one byte off the places counted from the line's start.
    let early = tab.until(1, |found| found.current.is_some());
    assert_eq!(at(&early), Some((199_991..199_994, None)));
    tab.gate.release(0);
    let all = tab.until(1, |found| found.done);
    assert_eq!((all.count, at(&all)), (66_667, Some((199_991..199_994, None))));

    let shown = tab.rows(2, Anchor::Byte(199_000), 4);
    let current: Vec<u64> = shown
        .rows
        .iter()
        .zip(&shown.marks)
        .flat_map(|(row, marks)| {
            let marked = marks.iter().filter(|mark| mark.current);
            marked.flat_map(|mark| mark.range.clone().map(|byte| row.bytes.start + byte as u64))
        })
        .collect();
    assert_eq!(current, [199_991, 199_992, 199_993], "the current match is marked at its own place");

    let steps =
        [(true, 199_994..199_997, None), (true, 199_997..200_000, None), (true, 200_002..200_005, Some(66_667))];
    walk(&tab, 1, all, &steps);
}

// Breaks (bug): rows that wait for the search to end, a step that waits for it, the index scan run before the search.
#[test]
fn rows_and_a_step_come_between_two_blocks_of_the_search() {
    let tab = Tab::new(x_lines(), sizes(64));
    for block in [5, 6, 7] {
        tab.gate.hold(block * 64);
    }
    tab.find(1, literal("x"), 0);
    tab.gate.wait_for_read(5 * 64);
    let found = tab.drain().expect("the current match, told before the whole file is searched");
    assert_eq!((at(&found), found.done), (Some((0..1, Some(1))), false));

    tab.ask_rows(2, Anchor::Byte(0), 3);
    tab.gate.release(5 * 64);
    // The next block is held: rows that wait for it never come.
    assert_eq!(tab.rows_of(2).rows.len(), 3);

    tab.gate.wait_for_read(6 * 64);
    let found = tab.drain().unwrap_or(found);
    tab.thread.request(Request::Step { forwards: true });
    tab.gate.release(6 * 64);
    let stepped = tab.until(1, |answer| answer.current != found.current);
    assert_eq!((at(&stepped), stepped.done), (Some((8..9, Some(2))), false));

    tab.gate.release(7 * 64);
    loop {
        match tab.next() {
            Reply::Scanned { .. } => panic!("the index scan ran before the search ended"),
            Reply::Found { found: Ok(found), .. } if found.done => {
                assert_eq!(found.count, 200);
                break;
            }
            _ => {}
        }
    }
}

// Breaks (bug): a thread that asks "does a request wait?" only after a block: a line that takes many calls of the
// engine holds the rows until it is done.
#[test]
fn rows_come_before_a_line_searched_by_many_calls_is_done() {
    const LINE: usize = 64 * 1024;
    let tab = Tab::new("A".repeat(LINE) + "\n", Setup { marks_bound: Duration::ZERO, ..sizes(1024) });
    tab.gate.hold(LINE as u64);
    // One match a call, each after a scan to the line's end.
    tab.find(1, expression(".*[^A-Z]|[A-Z]"), 0);
    tab.gate.wait_for_read(LINE as u64);
    let mut count = tab.drain().map_or(0, |found| found.count);
    tab.ask_rows(2, Anchor::Byte(0), 1);
    tab.gate.release(LINE as u64);
    loop {
        match tab.next() {
            Reply::Rows { seq: 2, .. } => break,
            Reply::Found { found: Ok(found), .. } => count = found.count,
            _ => {}
        }
    }
    assert!(count < LINE as u64, "{count} matches: the line was done before the rows");
}

/// A tab searching, without an end in sight, a line of 1 MiB: `(.*foo)?` without "foo" matches nothing and gives an
/// empty match at every character, each after a scan to the line's end. Its rows 10, 11 and 12 are answered meanwhile.
fn stuck_in_a_line() -> Tab {
    const LINE: usize = 1 << 20;
    let tab = Tab::new("a".repeat(LINE) + "\n", Setup { marks_bound: Duration::ZERO, ..sizes(64 * 1024) });
    tab.gate.hold(LINE as u64);
    tab.find(1, expression("(.*foo)?"), 0);
    tab.gate.wait_for_read(LINE as u64);
    tab.ask_rows(10, Anchor::Byte(0), 1);
    tab.gate.release(LINE as u64);
    tab.rows_of(10);
    for seq in [11, 12] {
        assert_eq!(tab.rows(seq, Anchor::Byte(0), 1).rows.len(), 1);
    }
    tab
}

// Breaks (bug): "does a request wait?" asked only after a told match, so that the second rows request is never
// answered; a close that does not stop the search.
#[test]
fn a_search_that_tells_nothing_still_answers_rows_and_ends_with_the_close() {
    let tab = stuck_in_a_line();
    tab.close(2);
    let shown = tab.rows(13, Anchor::Byte(0), 1);
    assert!(shown.marks.iter().all(Vec::is_empty), "marks after the close");
    // The index scan comes after the search: its end says the search is gone.
    loop {
        match tab.next() {
            Reply::Found { .. } => panic!("an answer of a closed search"),
            Reply::Scanned { lines: Some(_), .. } => break,
            _ => {}
        }
    }
}

// Breaks (bug): a closed tab whose thread searches on, for minutes, because it looks for a waiting request and not for
// a channel that is gone.
#[test]
fn a_tab_closed_during_a_slow_line_ends_its_thread() {
    let Tab { thread, replies, .. } = stuck_in_a_line();
    drop(thread);
    // The thread drops its sender when it ends.
    loop {
        match replies.recv_timeout(CAP) {
            Ok(_) => {}
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => panic!("the thread did not end"),
        }
    }
}

// Breaks (bug): the counts of two queries mixed, an older search that goes on after a newer query.
#[test]
fn a_newer_query_leaves_nothing_of_the_older() {
    let tab = Tab::new(x_lines(), sizes(64));
    tab.gate.hold(5 * 64);
    tab.find(1, literal("x"), 0);
    tab.gate.wait_for_read(5 * 64);
    tab.find(2, literal("1"), 0);
    tab.gate.release(5 * 64);
    tab.until(2, |_| true);
    loop {
        if let Reply::Found { seq, found: Ok(found) } = tab.next() {
            assert_eq!(seq, 2, "an answer of the older query");
            if found.done {
                // The "1"s of the numbers 0 to 199.
                assert_eq!(found.count, 140);
                return;
            }
        }
    }
}

// Breaks (bug): a match cut at a piece's end not said to be cut, or said for a literal, which never is.
#[test]
fn a_match_cut_in_a_long_line_is_told_as_cut() {
    let pieces = Pieces { piece: 64, overlap: 16 };
    let tab = Tab::new("a".repeat(200) + "\n", Setup { pieces, ..sizes(32) });
    tab.find(1, literal("aa"), 0);
    let found = tab.counted(1);
    assert_eq!((found.count, found.cut), (100, false));
    tab.find(2, expression("a+"), 0);
    assert!(tab.counted(2).cut);
}

// Breaks (bug): steps asked while one is still searched merged into one, or dropping it; steps that cancel each other
// left without an answer.
#[test]
fn every_queued_step_counts() {
    let tab = Tab::new(x_lines(), Setup { find_cap: 1, ..sizes(64) });
    tab.find(1, literal("x"), 0);
    tab.counted(1);
    tab.rows(2, Anchor::Byte(0), 1);
    let landed = |byte: u64| {
        let found = tab.until(1, |_| true);
        assert_eq!(at(&found).map(|(bytes, _)| bytes.start), Some(byte));
    };
    // A step from the match at byte 8n reads from 8n + 1: held there, the later steps wait for it.
    let while_held = |from: u64, later: &[bool]| {
        tab.gate.reads.lock().unwrap().clear();
        tab.gate.hold(from + 1);
        tab.thread.request(Request::Step { forwards: true });
        tab.gate.wait_for_read(from + 1);
        for &forwards in later {
            tab.thread.request(Request::Step { forwards });
        }
        tab.gate.release(from + 1);
    };
    tab.thread.request(Request::Step { forwards: true });
    landed(8);
    while_held(8, &[true]);
    landed(16);
    landed(24);
    while_held(24, &[false]);
    landed(32);
    landed(24);
    while_held(24, &[true, false]);
    landed(32);
    landed(32);
}

// Breaks (bug): an answer given while a step still searches taken for that step's.
#[test]
fn an_answer_says_how_many_steps_are_answered() {
    let tab = Tab::new(x_lines(), Setup { find_cap: 1, ..sizes(64) });
    tab.find(1, literal("x"), 0);
    assert_eq!(tab.counted(1).steps, 0);
    tab.rows(2, Anchor::Byte(0), 1);
    // A step from the match at byte 8n reads from 8n + 1.
    tab.gate.hold(1);
    tab.gate.hold(9);
    for _ in 0..2 {
        tab.thread.request(Request::Step { forwards: true });
    }
    tab.gate.wait_for_read(1);
    tab.gate.release(1);
    let first = tab.until(1, |_| true);
    assert_eq!((at(&first).map(|(bytes, _)| bytes.start), first.steps), (Some(8), 0), "the second still searches");
    tab.gate.release(9);
    let second = tab.until(1, |_| true);
    assert_eq!((at(&second).map(|(bytes, _)| bytes.start), second.steps), (Some(16), 2));
}

// Breaks (bug): the view cannot say that a match stays within one line.
#[test]
fn a_query_that_names_a_line_end_says_so() {
    let tab = Tab::new("ab\n", sizes(64));
    for (seq, query, names) in [(1, expression("b\\n"), true), (2, literal("b\\n"), false), (3, expression("b"), false)] {
        tab.find(seq, query, 0);
        assert_eq!(tab.until(seq, |found| found.done).line_end, names, "{seq}");
    }
}

// Breaks (bug): a start far into a line behind undecodable bytes taken for a line's start, where "^" matches.
#[test]
fn a_start_behind_stray_bytes_is_not_a_line_start() {
    let mut bytes = vec![b'a'; 600];
    bytes[276..288].fill(0x80);
    bytes.push(b'\n');
    let pieces = Pieces { piece: 1024, overlap: 16 };
    let tab = Tab::new(bytes, Setup { pieces, ..sizes(64) });
    tab.find(1, expression("^\\x{FFFD}.*"), 300);
    let found = tab.until(1, |found| found.done);
    assert_eq!((found.count, at(&found)), (0, None));
}
