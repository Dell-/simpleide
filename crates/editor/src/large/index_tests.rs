//! Tests of `LineIndex`. Files are generated in memory; the expected line counts and
//! offsets come from the generator's own logical lines (`Model`), never from the index.

use super::*;
use crate::file::Encoding;
use crate::large::INDEX_STEP;
use crate::large::test_support::{
    ENCODINGS, MemSource, Model, Rng, format, scan_all, scanned_index, stamp,
};

/// The offsets the index must keep: the start of line `i * step` for every such line that exists.
fn expected_entries(model: &Model, step: u64) -> Vec<u64> {
    (0..model.lines.len()).step_by(step as usize).map(|n| model.starts[n]).collect()
}

fn assert_matches_naive(index: &LineIndex, model: &Model, step: u64, what: &str) {
    assert_eq!(index.lines(), Some(model.lines.len() as u64), "line count: {what}");
    assert_eq!(index.scanned(), model.bytes.len() as u64, "bytes scanned: {what}");
    let want = expected_entries(model, step);
    assert_eq!(index.index_entries(), want.len(), "entry count: {what}");
    for (i, offset) in want.iter().enumerate() {
        assert_eq!(index.entry(i), Some(*offset), "offset of line {}: {what}", i as u64 * step);
    }
    assert_eq!(index.entry(want.len()), None, "no entry past the last: {what}");
}

// Breaks it: a line lost or doubled at a block border; CRLF counted as two lines; the empty last line
// miscounted; `0A 00` / `00 0A` matched at an odd offset of UTF-16 (the generator puts U+0A41 U+0100 and U+0100
// U+0A41 in the text); the BOM counted into line 0's offset. All bugs.
#[test]
fn the_index_equals_a_naive_scan_on_generated_files() {
    for (seed, block) in [(11u64, 7usize), (22, 64), (33, 1_000), (44, 1024 * 1024)] {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for case in 0..200 {
            let encoding = ENCODINGS[case % 4];
            let model = Model::random(&mut rng, encoding);
            let step = 1 + (case as u64 / 4 % 4); // 1, 2, 3, 4
            let index = scanned_index(&model, block, step);
            assert_matches_naive(&index, &model, step, &format!("block {block}, case {case}, {encoding:?}"));
        }
    }
}

// The edge files. Breaks it: an empty file with 0 lines (the count is one more than the `\n` count); a lone
// `\n` counted as one line; a BOM-only file broken. All bugs.
#[test]
fn empty_files_a_lone_newline_and_a_bom_only_file() {
    for encoding in ENCODINGS {
        for block in [2usize, 7, 64] {
            let empty = Model::plain(encoding, &[""]);
            assert_matches_naive(&scanned_index(&empty, block, 1), &empty, 1, &format!("empty {encoding:?} {block}"));
            let newline = Model::plain(encoding, &["", ""]);
            let index = scanned_index(&newline, block, 1);
            assert_eq!(index.lines(), Some(2), "a lone newline is two lines: {encoding:?} {block}");
            assert_matches_naive(&index, &newline, 1, &format!("newline {encoding:?} {block}"));
        }
    }
}

// The product step. Breaks it: the product step 1,024 mistaken (an entry every 1,023 or 1,025 lines). A bug.
#[test]
fn the_product_step_keeps_every_1024th_line() {
    let lines: Vec<String> = (0..5_000).map(|n| format!("line {n}")).collect();
    let model = Model::new(Encoding::Utf8, lines, &vec![false; 5_000]);
    let index = scanned_index(&model, 1_000, INDEX_STEP);
    assert_eq!(index.index_entries(), 5);
    assert_eq!(index.entry(1), Some(model.starts[1_024]));
    assert_eq!(index.entry(4), Some(model.starts[4_096]));
}

// Breaks it: a half-built index taken as complete (`lines()` Some after the error); the offsets so far
// thrown away; the second call restarting at 0 (an endless loop on a failing disk) or skipping the failed block
// (a hole in the index). All bugs.
#[test]
fn a_failing_read_keeps_the_offsets_so_far_and_the_next_call_resumes() {
    let lines: Vec<String> = (0..60).map(|n| format!("line {n:02}")).collect(); // 7 bytes + `\n`
    let model = Model::new(Encoding::Utf8, lines, &[false; 60]);
    let mut source = MemSource::new(model.bytes.clone());
    source.counters.fail_from.set(Some(3 * 64)); // block 3 of 64 bytes
    let mut index = LineIndex::new(format(Encoding::Utf8), 64, 4, model.stamp(1));
    let mut result = Ok(Scan::More);
    for _ in 0..20 {
        result = index.scan_block(&mut source);
        if result.is_err() {
            break;
        }
    }
    assert!(matches!(result, Err(LargeError::Io(_))), "the read error is returned: {result:?}");
    assert_eq!(index.scanned(), 3 * 64, "the three good blocks stay scanned");
    assert_eq!(index.lines(), None, "a half-built index is not complete");
    assert_eq!(index.entry(0), Some(0));
    assert_eq!(index.entry(1), Some(model.starts[4]));
    assert_eq!(index.entry(2), Some(model.starts[8]));

    source.counters.fail_from.set(None);
    source.counters.clear();
    scan_all(&mut index, &mut source, 64);
    assert_eq!(source.counters.reads.borrow()[0].0, 3 * 64, "the next call resumes at the block that failed");
    assert_matches_naive(&index, &model, 4, "after the resume");
}

/// A 40-block file of numbered lines (`block` 64 bytes) with its model.
fn log_model(lines: usize) -> Model {
    let text: Vec<String> = (0..lines).map(|n| format!("entry {n:05}")).collect(); // 11 bytes + `\n`
    let count = text.len();
    Model::new(Encoding::Utf8, text, &vec![false; count])
}

/// An index of `old` scanned to the end through `source`, with the counters cleared.
fn built(old: &Model, source: &mut MemSource, block: usize, step: u64, id: u64) -> LineIndex {
    let mut index = LineIndex::new(format(Encoding::Utf8), block, step, old.stamp(id));
    scan_all(&mut index, source, block);
    source.counters.clear();
    index
}

// A grown log. Breaks it: a growing log rebuilt every second (the reads would cover the whole file); an
// extension that forgets the old lines or counts the unfinished last line twice (the totals are compared with the
// naive result). All bugs.
#[test]
fn a_grown_file_extends_the_index_and_reads_only_the_new_bytes() {
    let block = 64;
    let old = log_model(220); // 2,640 bytes, about 41 blocks
    let new = log_model(260); // the same lines, 40 more at the end
    let mut source = MemSource::new(old.bytes.clone());
    let mut index = built(&old, &mut source, block, 5, 7);
    *source.data.borrow_mut() = new.bytes.clone();
    let now = new.stamp(7);
    assert_eq!(index.refresh(&mut source, now).unwrap(), Refresh::Extended);
    assert!(index.lines().is_none(), "the extended index is complete again only after its scan");
    scan_all(&mut index, &mut source, block);
    assert_matches_naive(&index, &new, 5, "the extended index");
    let appended = (new.bytes.len() - old.bytes.len()) as u64;
    let read = source.counters.bytes_read();
    assert!(read <= appended + 2 * block as u64, "read {read} bytes for {appended} new ones");
}

// The unfinished last line. Breaks it: an extension that restarts the line count at the old end (the
// appended text continues the last line, there is no `\n` between). A bug.
#[test]
fn an_appended_text_that_continues_the_last_line_adds_no_line() {
    let block = 64;
    let old = Model::plain(Encoding::Utf8, &["alpha", "beta", "gam"]);
    let new = Model::plain(Encoding::Utf8, &["alpha", "beta", "gamma delta"]);
    let mut source = MemSource::new(old.bytes.clone());
    let mut index = built(&old, &mut source, block, 1, 7);
    assert_eq!(index.lines(), Some(3));
    *source.data.borrow_mut() = new.bytes.clone();
    assert_eq!(index.refresh(&mut source, new.stamp(7)).unwrap(), Refresh::Extended);
    scan_all(&mut index, &mut source, block);
    assert_eq!(index.lines(), Some(3));
}

// Rebuilt. Breaks it: a log that was rewritten shown with the old index (rows from the wrong offsets). The
// four changes below each must give `Rebuilt` and an index that equals the naive scan of the new file. All bugs.
#[test]
fn a_shortened_replaced_or_rewritten_file_rebuilds_the_index() {
    let block = 64;
    let old = log_model(220);

    // Shortened: the same identity, a prefix of the old file.
    let shorter = log_model(120);
    // Replaced by another file of the same length: a new identity, other text (a space where a digit was).
    let mut other = old.bytes.clone();
    let last = other.len() - 2;
    other[last] = b' ';
    // Longer but changed in the first block (the lines differ in count: a different first line).
    let mut changed_first = log_model(260).bytes;
    changed_first[0] = b'E';
    changed_first[1] = b'\n'; // "E\nntry 00000..." adds a line

    let cases: [(&str, Vec<u8>, u64); 3] = [
        ("shortened", shorter.bytes.clone(), 7),
        ("replaced by one of the same length", other, 8),
        ("longer, first block changed", changed_first, 7),
    ];
    for (what, bytes, id) in cases {
        let mut source = MemSource::new(old.bytes.clone());
        let mut index = built(&old, &mut source, block, 5, 7);
        *source.data.borrow_mut() = bytes.clone();
        let now = stamp(bytes.len() as u64, id);
        assert_eq!(index.refresh(&mut source, now).unwrap(), Refresh::Rebuilt, "{what}");
        assert_eq!(index.scanned(), 0, "{what}: the index starts again");
        scan_all(&mut index, &mut source, block);
        let lines = bytes.iter().filter(|b| **b == b'\n').count() as u64 + 1;
        assert_eq!(index.lines(), Some(lines), "{what}");
        assert_eq!(index.scanned(), bytes.len() as u64, "{what}");
        // The offsets are those of the new bytes: entry i is right after the (5 i)-th `\n`.
        let mut starts = vec![0u64];
        starts.extend(bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i as u64 + 1));
        for i in 0..index.index_entries() {
            assert_eq!(index.entry(i), Some(starts[i * 5]), "{what}: entry {i}");
        }
    }
}

// Breaks (bug): wrong line numbers for a file that grew while it was scanned and was then cut, still longer than when
// the scan began.
#[test]
fn a_file_cut_below_what_was_scanned_rebuilds_the_index() {
    let block = 64;
    let (old, cut, grown) = (log_model(220), log_model(240), log_model(260));
    let mut source = MemSource::new(grown.bytes.clone());
    let mut index = LineIndex::new(format(Encoding::Utf8), block, 5, old.stamp(7));
    scan_all(&mut index, &mut source, block);
    *source.data.borrow_mut() = cut.bytes.clone();
    assert_eq!(index.refresh(&mut source, cut.stamp(7)).unwrap(), Refresh::Rebuilt);
}

// Breaks (bug): a scroll bar by lines in a file whose rows are not its lines, the last line without a break missed.
#[test]
fn the_index_tells_whether_a_line_is_cut_into_rows() {
    let row = "x".repeat(4_096);
    let over = "x".repeat(4_097);
    for encoding in ENCODINGS {
        for (lines, cut) in [
            (vec!["a", "b", ""], false),
            (vec![row.as_str(), "b"], false),
            (vec![over.as_str()], true),
            (vec![over.as_str(), "b"], true),
            (vec!["a", over.as_str()], true),
        ] {
            let index = scanned_index(&Model::plain(encoding, &lines), 1_024, 64);
            assert_eq!(index.cut_lines(), cut, "{encoding:?}, {} lines", lines.len());
        }
    }
}
