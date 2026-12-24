//! The marks that come with the rows, and the rows centred on a byte.

use editor::large::{Mark, Place};

use super::find::{Rows, Tab, expression, literal, sizes};
use super::*;

/// Each row's marks as (start, end, current).
fn marks(shown: &Rows) -> Vec<Vec<(usize, usize, bool)>> {
    let row = |marks: &Vec<Mark>| marks.iter().map(|m| (m.range.start, m.range.end, m.current)).collect();
    shown.marks.iter().map(row).collect()
}

// Breaks (bug): marks in bytes of the file or in characters instead of bytes of the row's text; the current one not
// flagged or not moved by a step; marks left after the close.
#[test]
fn the_marks_are_bytes_of_the_rows_text_with_the_current_one_flagged() {
    let text = "\té€ab\tab😀ab\nnone\nabab é\n";
    let utf16: Vec<u8> = format!("\u{FEFF}{text}").encode_utf16().flat_map(u16::to_le_bytes).collect();
    for bytes in [text.as_bytes().to_vec(), utf16] {
        let tab = Tab::new(bytes, sizes(8));
        tab.find(1, literal("ab"), 0);
        let found = tab.counted(1);
        let shown = tab.rows(2, Anchor::Byte(0), 3);
        assert_eq!(shown.rows[0].text, "\té€ab\tab😀ab");
        let others = vec![(0, 2, false), (2, 4, false)];
        assert_eq!(marks(&shown), [vec![(6, 8, true), (9, 11, false), (15, 17, false)], vec![], others.clone()]);

        tab.step(1, true, &found);
        let shown = tab.rows(3, Anchor::Byte(0), 3);
        assert_eq!(marks(&shown), [vec![(6, 8, false), (9, 11, true), (15, 17, false)], vec![], others]);

        tab.close(4);
        assert!(tab.rows(5, Anchor::Byte(0), 3).marks.iter().all(Vec::is_empty));
    }
}

// Breaks (bug): the thread sends the view's rows again of itself after a new query, a step or a close: the view asks.
#[test]
fn no_rows_come_unasked_after_a_query_a_step_or_the_close() {
    let tab = Tab::new("ab ab\n".repeat(4), sizes(64));
    tab.ask_rows(1, Anchor::Byte(0), 2);
    scan_done(&tab.replies);
    // Past the rows of the request 1, which the scan sends again once it has numbered them.
    tab.rows(9, Anchor::Byte(0), 2);
    let no_rows_before = |seq: u64| {
        tab.ask_rows(seq, Anchor::Byte(0), 2);
        loop {
            if let Reply::Rows { seq: answered, .. } = tab.next() {
                assert_eq!(answered, seq, "rows nobody asked for");
                return;
            }
        }
    };
    let quiet = |wanted: &dyn Fn(u64, bool) -> bool| loop {
        match tab.next() {
            Reply::Rows { seq, .. } => panic!("rows nobody asked for, of the request {seq}"),
            Reply::Found { found: Ok(found), .. } if wanted(found.count, found.done) => return,
            _ => {}
        }
    };
    tab.find(2, literal("ab"), 0);
    quiet(&|_, done| done);
    tab.thread.request(Request::Step { forwards: true });
    quiet(&|count, _| count == 8);
    no_rows_before(3);
    tab.close(4);
    no_rows_before(5);
}

// Breaks (bug): each row searched on its own, so that a match over a 4,096-character cut is marked on neither.
#[test]
fn a_match_over_two_cut_rows_is_marked_on_both() {
    let line = "é".repeat(4_093) + "needle" + &"z".repeat(100) + "\n";
    let tab = Tab::new(line, sizes(1024));
    tab.find(1, literal("needle"), 0);
    tab.counted(1);
    let shown = tab.rows(2, Anchor::Byte(0), 2);
    assert_eq!(marks(&shown), [vec![(8_186, 8_189, true)], vec![(0, 3, true)]]);
}

// Breaks (bug): the marks' search of a long line started at the first row as at a line's start: "^" marked in the
// middle of a line.
#[test]
fn the_start_of_a_line_is_not_marked_in_its_middle() {
    let tab = Tab::new("x".repeat(200_000), sizes(4096));
    tab.find(1, expression("^x"), 0);
    assert_eq!(tab.counted(1).count, 1);
    assert_eq!(marks(&tab.rows(2, Anchor::Byte(0), 1)), [vec![(0, 1, true)]]);
    let middle = Anchor::Row(Place { byte: 30 * 4_096, continuation: true });
    let shown = tab.rows(3, middle, 3);
    assert_eq!(marks(&shown), [vec![], vec![], vec![]]);
}

// Breaks (bug): marks made from the kept places: a view without marks past the cap.
#[test]
fn rows_past_the_kept_places_are_marked() {
    let tab = Tab::new("x\n".repeat(10), Setup { find_cap: 1, ..sizes(8) });
    tab.find(1, literal("x"), 0);
    tab.counted(1);
    let shown = tab.rows(2, Anchor::Byte(10), 3);
    assert_eq!(marks(&shown), [vec![(0, 1, false)], vec![(0, 1, false)], vec![(0, 1, false)]]);
}

// Breaks (bug): rows that wait for their marks, or marks cut at the time bound and never sent in full.
#[test]
fn past_the_time_bound_the_rows_come_first_and_again_with_their_marks() {
    let tab = Tab::new("ab".repeat(2_000) + "\n", Setup { marks_bound: Duration::ZERO, ..sizes(64) });
    tab.find(1, literal("b"), 0);
    tab.counted(1);
    let first = tab.rows(2, Anchor::Byte(0), 1);
    assert!(first.marks.iter().map(Vec::len).sum::<usize>() < 2_000, "the rows waited for every mark");
    let full = loop {
        let shown = tab.rows_of(2);
        if shown.marks[0].len() == 2_000 {
            break shown;
        }
    };
    assert_eq!(marks(&full)[0][1_999], (3_999, 4_000, false));
}

// Breaks (bug): a jump to a match that waits for the line index (minutes at 4 GB), or centres on the byte's own offset
// and not on its row.
#[test]
fn rows_centred_on_a_byte_need_no_scan() {
    let numbered: String = (0..200).map(|n| format!("{n:<7}\n")).collect();
    for (byte, row, texts) in [
        (803, 800, ["98", "99", "100", "101", "102"]),
        (0, 0, ["0", "1", "2", "3", "4"]),
        (1599, 1592, ["196", "197", "198", "199", ""]),
    ] {
        let tab = Tab::new(numbered.clone(), sizes(64));
        tab.thread.request(Request::RevealByte { seq: 7, byte, count: 5, full: 5 });
        // The first reply: before any block of the scan.
        match tab.next() {
            Reply::Rows { seq: 7, rows, revealed, .. } => {
                assert_eq!(revealed, Some(Place { byte: row, continuation: false }), "byte {byte}");
                let shown: Vec<&str> = rows.iter().map(|row| row.text.trim_end()).collect();
                assert_eq!(shown, texts, "byte {byte}");
            }
            other => panic!("byte {byte}: {other:?}"),
        }
    }
}
