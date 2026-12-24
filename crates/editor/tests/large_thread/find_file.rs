//! The search of a file that changes, cannot be read or cannot be searched.

use editor::find::QueryError;
use std::io;
use std::time::Duration;

use editor::large::{Looked, Refresh};

use super::disk::opening;
use super::find::{Tab, at, expression, literal, sizes, walk};
use super::*;

/// Opens `bytes` as the file of identity `id` and looks at it; what became of the index.
fn looks_at(tab: &Tab, bytes: &[u8], id: u64) -> Refresh {
    tab.thread.request(Request::Look { open: opening(&tab.gate, bytes, id) });
    loop {
        if let Reply::Looked(looked) = tab.next() {
            let Looked::Changed { refresh, .. } = looked else { panic!("{looked:?}") };
            return refresh;
        }
    }
}

/// A tab over `text` with its lines scanned, so that a longer file is an extended one and not a new one.
fn scanned(text: &str) -> Tab {
    let tab = Tab::new(text, sizes(64));
    tab.ask_rows(1, Anchor::Byte(0), 1);
    scan_done(&tab.replies);
    // A test that waits for a read of the search must not be answered by the scan's.
    tab.gate.reads.lock().unwrap().clear();
    tab
}

// Breaks (bug): a last line without its end, searched once and never again, so that a match the appended text completes
// is missed.
#[test]
fn a_match_completed_by_appended_text_is_found_once() {
    let tab = scanned("ok\nerr");
    tab.find(1, literal("error"), 0);
    assert_eq!(tab.counted(1).count, 0);
    assert_eq!(looks_at(&tab, b"ok\nerror\n", 1), Refresh::Extended);
    assert_eq!(tab.until(1, |found| found.done && found.count > 0).count, 1);
}

// Breaks (bug): the matches of the last line counted again at every line of a growing log.
#[test]
fn a_match_in_the_last_line_is_counted_once_when_the_file_grows() {
    let tab = scanned("ab\nab");
    tab.find(1, literal("ab"), 0);
    assert_eq!(tab.counted(1).count, 2);
    assert_eq!(looks_at(&tab, b"ab\nab x\nab\n", 1), Refresh::Extended);
    let found = tab.until(1, |found| found.done && found.count > 2);
    assert_eq!((found.count, at(&found)), (3, Some((0..2, Some(1)))));
    walk(&tab, 1, found, &[(true, 3..5, Some(2)), (true, 8..10, Some(3)), (true, 0..2, Some(1))]);
}

// Breaks (bug): the offsets and the count of the old file kept for a rewritten one.
#[test]
fn a_rewritten_file_is_searched_from_its_start() {
    let tab = scanned("err\nerr\nerr\n");
    tab.find(1, literal("err"), 0);
    assert_eq!(tab.counted(1).count, 3);
    assert_eq!(looks_at(&tab, b"x\nerr\nerr\n", 2), Refresh::Rebuilt);
    let found = tab.until(1, |found| found.done);
    assert_eq!(found.count, 2);
    let new = [None, Some((2..5, Some(1))), Some((6..9, Some(2)))];
    assert!(new.contains(&at(&found)), "a place of the old file: {found:?}");
}

// Breaks (bug): an invalid expression searched as a literal, or the file read for a query that cannot be searched.
#[test]
fn an_invalid_expression_answers_with_its_error_and_reads_nothing() {
    let tab = Tab::new("a(b\n".repeat(100), sizes(64));
    tab.gate.reads.lock().unwrap().clear();
    tab.find(1, expression("("), 0);
    match tab.next() {
        Reply::Found { seq: 1, found: Err(QueryError::Invalid(_)) } => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(*tab.gate.reads.lock().unwrap(), Vec::<u64>::new());
    let shown = tab.rows(2, Anchor::Byte(0), 2);
    assert!(shown.marks.iter().all(Vec::is_empty));
}

// Breaks (bug): a search that claims the end after a failed read, drops what it counted, or asks the failing source
// again and again.
#[test]
fn a_failed_read_is_told_once_and_the_count_stays() {
    let line = |n: u32| if n.is_multiple_of(10) { format!("err{n:04}\n") } else { format!("x{n:06}\n") };
    let tab = Tab::new((0..200).map(line).collect::<String>(), sizes(64));
    *tab.gate.fail_from.lock().unwrap() = Some(5 * 64);
    tab.find(1, literal("err"), 0);
    let mut count = 0;
    loop {
        match tab.replies.recv_timeout(CAP).expect("no reply") {
            Reply::Failed(What::Find(1), _) => break,
            Reply::Found { found: Ok(found), .. } => {
                assert!(!found.done);
                count = found.count;
            }
            other => panic!("{other:?}"),
        }
    }
    // The lines 0, 10, 20 and 30 lie in the five blocks that could be read.
    assert_eq!(count, 4);
    // Rows of what can be read, then the scan, which fails too: nothing more of the search before it.
    tab.ask_rows(2, Anchor::Byte(0), 1);
    loop {
        match tab.replies.recv_timeout(CAP).expect("no reply") {
            Reply::Failed(What::Scan, _) => break,
            Reply::Failed(what, _) => panic!("{what:?}: a second failure of the search"),
            Reply::Found { found: Ok(found), .. } => assert_eq!((found.done, found.count), (false, 4)),
            _ => {}
        }
    }
}

/// Asks for the longer file `bytes` while the search is held in the read at `held`, and waits until it is taken over.
fn grows_during_a_read(tab: &Tab, bytes: &[u8], held: u64) {
    tab.gate.wait_for_read(held);
    tab.thread.request(Request::Look { open: opening(&tab.gate, bytes, 1) });
    tab.gate.release(held);
    loop {
        if let Reply::Looked(looked) = tab.next() {
            assert!(matches!(looked, Looked::Changed { refresh: Refresh::Extended, .. }), "{looked:?}");
            return;
        }
    }
}

// Breaks (bug): a count paused in the file's last block that starts anew at the last line when the file grows: the lines
// of that block not yet searched are lost.
#[test]
fn a_count_paused_at_the_end_loses_no_line_when_the_file_grows() {
    let text = format!("ab\n{}\nab\nab\nab", "x\n".repeat(30));
    let tab = scanned(&text);
    tab.gate.hold(64);
    tab.find(1, literal("ab"), 0);
    grows_during_a_read(&tab, format!("{text}\nq\n").as_bytes(), 64);
    assert_eq!(tab.until(1, |found| found.done).count, 4);
}

// Breaks (bug): a first match appended after the search for the current one found none: counted, never current.
#[test]
fn a_match_appended_while_the_count_runs_becomes_current() {
    let text = "x\n".repeat(100);
    let tab = scanned(&text);
    tab.gate.hold(128);
    tab.find(1, literal("ab"), 190);
    grows_during_a_read(&tab, format!("{text}ab\n").as_bytes(), 128);
    let found = tab.counted(1);
    assert_eq!((found.count, at(&found)), (1, Some((200..202, Some(1)))));
}

// Breaks (bug): a current match in the unfinished last line that stays as it was before the appended text changed it.
#[test]
fn a_current_match_that_appended_text_changes_is_searched_anew() {
    let tab = scanned("x y\nerr");
    tab.find(1, expression("e\\w+"), 0);
    assert_eq!(at(&tab.counted(1)), Some((4..7, Some(1))));
    assert_eq!(looks_at(&tab, b"x y\nerror\n", 1), Refresh::Extended);
    let found = tab.until(1, |found| found.done && at(found) == Some((4..9, Some(1))));
    assert_eq!(found.count, 1);
}

// Breaks (bug): a search, or a step, that goes on over a deleted file (a failed read told for it), or is lost, so that
// the file that comes back is not counted to its end.
#[test]
fn a_deleted_file_stops_the_search_until_it_is_back() {
    let bytes: Vec<u8> = (0..200).flat_map(|n| format!("x{n:06}\n").into_bytes()).collect();
    let tab = scanned(std::str::from_utf8(&bytes).unwrap());
    tab.gate.hold(5 * 64);
    tab.find(1, literal("x"), 0);
    tab.gate.wait_for_read(5 * 64);
    tab.thread.request(Request::Step { forwards: true });
    tab.thread.request(Request::Look { open: Box::new(|| Err(io::ErrorKind::NotFound.into())) });
    tab.gate.release(5 * 64);
    while !matches!(tab.next(), Reply::Looked(Looked::Gone)) {}
    let silence = tab.replies.recv_timeout(Duration::from_millis(200));
    assert!(silence.is_err(), "{silence:?}");

    tab.thread.request(Request::Look { open: opening(&tab.gate, &bytes, 1) });
    let found = tab.until(1, |found| found.done && at(found) == Some((8..9, Some(2))));
    assert_eq!(found.count, 200);
}

// Breaks (bug): a file without a match read twice before "none" is said; a match appended after that never found.
#[test]
fn a_search_from_the_start_that_finds_nothing_reads_the_file_once() {
    let text = "x\n".repeat(100);
    let tab = scanned(&text);
    tab.find(1, literal("ab"), 0);
    let none = tab.until(1, |found| found.done);
    assert_eq!((none.count, at(&none)), (0, None));
    let reads = tab.gate.reads.lock().unwrap().iter().filter(|&&offset| offset == 64).count();
    assert_eq!(reads, 1);
    assert_eq!(looks_at(&tab, format!("{text}ab\n").as_bytes(), 1), Refresh::Extended);
    let found = tab.counted(1);
    assert_eq!((found.count, at(&found)), (1, Some((200..202, Some(1)))));
}

// Breaks (bug): a search that found nothing up to an end the file no longer has taken for the whole answer.
#[test]
fn a_file_that_grows_during_a_search_without_matches_is_still_counted() {
    let tab = scanned("xx\n");
    tab.gate.hold(0);
    tab.find(1, literal("ab"), 0);
    grows_during_a_read(&tab, b"xx\nab\n", 0);
    let found = tab.counted(1);
    assert_eq!((found.count, at(&found)), (1, Some((3..5, Some(1)))));
}

// Breaks (bug): a growing log without a match read whole again at every growth before its new part is counted.
#[test]
fn a_growth_without_a_match_reads_only_what_is_new() {
    let text = "x\n".repeat(100);
    let tab = scanned(&text);
    tab.find(1, literal("ab"), 0);
    tab.until(1, |found| found.done);
    tab.gate.reads.lock().unwrap().clear();
    assert_eq!(looks_at(&tab, format!("{text}q\n").as_bytes(), 1), Refresh::Extended);
    assert_eq!(tab.until(1, |found| found.done).count, 0);
    assert!(!tab.gate.reads.lock().unwrap().contains(&64));
}

// Breaks (bug): a current match found ahead of the count, left as it was when the appended text changes it before the
// count gets there.
#[test]
fn a_current_match_ahead_of_the_count_follows_the_appended_text() {
    let text = format!("{}err", "x\n".repeat(40));
    let tab = scanned(&text);
    tab.gate.hold(0);
    tab.find(1, expression("e\\w+"), 80);
    grows_during_a_read(&tab, format!("{text}or\n").as_bytes(), 0);
    let found = tab.until(1, |found| found.done && at(found) == Some((80..85, Some(1))));
    assert_eq!(found.count, 1);
}

// Breaks (bug): a changed current match forgotten when the file grows again while its line is being counted anew.
#[test]
fn a_changed_current_match_is_remembered_over_a_second_growth() {
    let tab = scanned("x y\nerr");
    tab.find(1, expression("e\\w+"), 0);
    tab.counted(1);
    tab.gate.reads.lock().unwrap().clear();
    tab.gate.hold(4);
    tab.thread.request(Request::Look { open: opening(&tab.gate, b"x y\nerror\n", 1) });
    grows_during_a_read(&tab, b"x y\nerror\nq\n", 4);
    let found = tab.until(1, |found| found.done && at(found) == Some((4..9, Some(1))));
    assert_eq!(found.count, 1);
}
