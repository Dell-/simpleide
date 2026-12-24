//! Tests of `Reader`. Files are generated in memory (the 4 GiB case is a sparse file in a
//! temporary folder); the expected rows come from the generator's logical lines (`Model`), or from literals.

use std::cell::Cell;
use std::io;
use std::rc::Rc;

use super::*;
use crate::file::Encoding;
use crate::large::test_support::{
    ENCODINGS, MemSource, Model, Rng, format, is_need_scan, scan_all, scanned_index, stamp,
};
use crate::large::{BLOCK, CACHE_BOUND, INDEX_STEP, LineIndex};

fn reader_of(model: &Model, block: usize, bound: usize) -> (Reader<MemSource>, MemSource) {
    let source = MemSource::new(model.bytes.clone());
    (Reader::new(source.clone(), format(model.encoding), block, bound), source)
}

/// An index that has scanned nothing.
fn unscanned(model: &Model, block: usize, step: u64) -> LineIndex {
    LineIndex::new(format(model.encoding), block, step, model.stamp(1))
}

fn without_numbers(rows: &[Row]) -> Vec<Row> {
    rows.iter().cloned().map(|r| Row { line: None, ..r }).collect()
}

fn slice(rows: &[Row], from: usize, count: usize) -> Vec<Row> {
    rows[from..(from + count).min(rows.len())].to_vec()
}

// On generated files. Breaks it: a valid character shown as U+FFFD at a border; a UTF-16 file read
// at an odd offset (garbage); `\n` found unaligned in UTF-16 (U+0A41 U+0100 and its mirror are in the text); a seek
// landing mid-line; line numbers drifting after a checkpoint (the step is 3); a CRLF's `\r` left in the row's text;
// the BOM shown in the first row. All bugs.
#[test]
fn rows_by_line_and_by_byte_equal_the_naive_rows_on_generated_files() {
    for (seed, block) in [(5u64, 7usize), (6, 64), (7, 1_000)] {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for case in 0..24 {
            let model = Model::random(&mut rng, ENCODINGS[case % 4]);
            let what = format!("block {block}, case {case}, {:?}", model.encoding);
            let index = scanned_index(&model, block, 3);
            let (mut reader, _) = reader_of(&model, block, 1 << 20);
            let all = model.rows();
            for n in 0..model.lines.len() {
                let first = model.first_row_of(n);
                let got = reader.rows_from_line(&index, n as u64, 4).unwrap();
                assert_eq!(got, slice(&all, first, 4), "from line {n}: {what}");
            }
            for (i, row) in all.iter().enumerate() {
                let inside = row.text.chars().next().map_or(0, |c| {
                    crate::large::test_support::encode(&c.to_string(), model.encoding).len() as u64
                });
                for offset in [row.bytes.start, row.bytes.start + inside] {
                    let got = reader.rows_from_byte(&index, offset, 2).unwrap();
                    assert_eq!(got, slice(&all, i, 2), "from byte {offset}: {what}");
                }
            }
        }
    }
}

// Breaks it: a multi-byte character split by the border shown as U+FFFD, or a row starting inside it; a
// surrogate pair split by a border decoded as two replacement characters; UTF-16 blocks not aligned to 2 bytes
// after the BOM. All bugs. Every block size from 1 (2 for UTF-16) to 9 puts the border inside each character.
#[test]
fn a_character_split_by_any_border_is_decoded_whole() {
    let lines = ["aé€😀b", "𝄞x\u{0A41}\u{0100}", "é"];
    for encoding in ENCODINGS {
        let model = Model::plain(encoding, &lines);
        let literal = ["aé€😀b", "𝄞x\u{0A41}\u{0100}", "é"];
        for block in 1..=9 {
            let index = scanned_index(&model, block, 1);
            let (mut reader, _) = reader_of(&model, block, 1 << 20);
            let rows = reader.rows_from_line(&index, 0, 10).unwrap();
            let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
            assert_eq!(texts, literal, "{encoding:?}, block {block}");
            assert_eq!(rows, model.rows(), "{encoding:?}, block {block}");
        }
    }
}

// Breaks it: a panic on `from_utf8`; the whole block replaced by U+FFFD; a truncated sequence at a border or
// at the end of the file shown as two replacement characters or none; line numbers shifted by the bad bytes. All
// bugs. The expected texts are literals.
#[test]
fn invalid_utf8_shows_one_replacement_per_bad_sequence_and_keeps_the_lines() {
    let bytes = b"ab\xFFcd\nef\xE2\x82gh\nij\xE2\x82".to_vec(); // a lone byte; a cut sequence; a cut sequence at the end
    let want = ["ab\u{FFFD}cd", "ef\u{FFFD}gh", "ij\u{FFFD}"];
    let starts = [0u64, 6, 13];
    let ends = [5u64, 12, 17];
    for block in [1usize, 2, 3, 4, 5, 6, 7, 8, 9, 64] {
        let source = MemSource::new(bytes.clone());
        let mut index = LineIndex::new(format(Encoding::Utf8), block, 1, stamp(17, 1));
        scan_all(&mut index, &mut source.clone(), block);
        assert_eq!(index.lines(), Some(3), "block {block}");
        let mut reader = Reader::new(source, format(Encoding::Utf8), block, 1 << 20);
        let rows = reader.rows_from_line(&index, 0, 10).unwrap();
        assert_eq!(rows.len(), 3, "block {block}");
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row.text, want[i], "block {block}, line {i}");
            assert_eq!(row.bytes, starts[i]..ends[i], "block {block}, line {i}");
            assert_eq!(row.line, Some(i as u64), "block {block}");
            assert!(!row.continuation);
        }
    }
}

/// 300 lines of ASCII text, every third ending in CRLF.
fn three_hundred() -> Model {
    let lines: Vec<String> = (0..300).map(|n| format!("line number {n} {}", "w".repeat(n % 17))).collect();
    let endings: Vec<bool> = (0..300).map(|n| n % 3 == 0).collect();
    Model::new(Encoding::Utf8, lines, &endings)
}

// The jumps. Breaks it: a jump by line past the scan guessing or scanning (it must answer `NeedScan`); a jump
// by byte offset waiting for the scan, or giving line numbers it cannot know; a seek landing mid-line; line numbers
// drifting by one after the first checkpoint. All bugs.
#[test]
fn a_jump_by_line_needs_the_scan_a_jump_by_byte_does_not() {
    let model = three_hundred();
    let all = model.rows();
    let (mut reader, source) = reader_of(&model, 64, 1 << 20);
    let mut index = unscanned(&model, 64, 7);
    scan_all_blocks(&mut index, &mut source.clone(), 2);
    assert_eq!(index.scanned(), 128);
    assert!(is_need_scan(&reader.rows_from_line(&index, 250, 3)), "line 250 is past the scan");
    let early = reader.rows_from_line(&index, 2, 3).unwrap();
    assert_eq!(early, slice(&all, 2, 3), "a line inside the scan is served");
    let offset = model.starts[200] + 3;
    let late = reader.rows_from_byte(&index, offset, 3).unwrap();
    assert_eq!(late, without_numbers(&slice(&all, 200, 3)), "by byte offset at once, without line numbers");

    let full = scanned_index(&model, 64, 7);
    for n in 0..300 {
        assert_eq!(reader.rows_from_line(&full, n as u64, 3).unwrap(), slice(&all, n, 3), "from line {n}");
    }
    for offset in (0..model.bytes.len() as u64).step_by(3) {
        let got = reader.rows_from_byte(&full, offset, 2).unwrap();
        assert_eq!(got, slice(&all, model.row_at(offset), 2), "from byte {offset}");
    }
}

/// `blocks` calls of `scan_block`.
fn scan_all_blocks(index: &mut LineIndex, source: &mut MemSource, blocks: usize) {
    for _ in 0..blocks {
        index.scan_block(source).unwrap();
    }
}

// Breaks it: a continuation row cut inside a character; a row of 4,096 bytes (an `é` is 2, an emoji 4);
// a line of exactly 4,096 characters split; the continuation rows numbered; a byte lost between rows. All bugs.
#[test]
fn a_long_line_is_rows_of_4096_characters_and_nothing_is_lost() {
    for encoding in [Encoding::Utf8, Encoding::Utf16Le, Encoding::Utf16Be] {
        let ten_thousand: String = "abcéx😀€z7 ".chars().cycle().take(10_000).collect();
        let lines = [
            "head".to_string(),
            ten_thousand,
            "p".repeat(4_096),
            "q".repeat(4_097),
            "é".repeat(5_000),
            "😀".repeat(5_000),
            "tail".to_string(),
        ];
        let model = Model::plain(encoding, &lines.iter().map(String::as_str).collect::<Vec<_>>());
        for block in [64usize, 1_000, BLOCK] {
            let index = scanned_index(&model, block, 4);
            let (mut reader, _) = reader_of(&model, block, CACHE_BOUND);
            let rows = reader.rows_from_line(&index, 0, 100).unwrap();
            let shape: Vec<(Option<u64>, bool, usize)> =
                rows.iter().map(|r| (r.line, r.continuation, r.text.chars().count())).collect();
            let want = [
                (Some(0), false, 4),
                (Some(1), false, 4_096),
                (None, true, 4_096),
                (None, true, 1_808),
                (Some(2), false, 4_096),
                (Some(3), false, 4_096),
                (None, true, 1),
                (Some(4), false, 4_096),
                (None, true, 904),
                (Some(5), false, 4_096),
                (None, true, 904),
                (Some(6), false, 4),
            ];
            assert_eq!(shape, want, "{encoding:?}, block {block}");
            assert_eq!(rows, model.rows(), "{encoding:?}, block {block}: texts and byte ranges");
            // The rows of the é line: 4,096 characters are 8,192 bytes in UTF-8 and in UTF-16 alike.
            let accent = &rows[7];
            assert_eq!(accent.bytes.end - accent.bytes.start, 8_192, "{encoding:?}");
            // A jump into the second row of the long line starts that row, not the line.
            let second = &rows[2];
            // Only within 2 blocks of the line start are the rows aligned to it (deeper
            // in, a Cut continuation row starts at the search window; see the next test).
            if block == BLOCK {
                let into = reader.rows_from_byte(&index, second.bytes.start + 2, 1).unwrap();
                assert_eq!(into, vec![second.clone()], "{encoding:?}: a byte inside a continuation row");
            }
        }
    }
}

/// `n` short lines `tail line 000123` (16 bytes and `\n`), with a final line break or not.
fn log(n: usize, final_break: bool) -> Model {
    let mut lines: Vec<String> = (0..n).map(|i| format!("tail line {i:06}")).collect();
    if final_break {
        lines.push(String::new());
    }
    let count = lines.len();
    Model::new(Encoding::Utf8, lines, &vec![false; count])
}

// Breaks it: a jump to the end scanning the file (it must read the last block, plus at most the one before
// it); line numbers invented before the scan has passed (`None`) or missing after it (`Some`); the last row lost
// when the file has no final line break, or the empty last line lost when it has one. All bugs.
#[test]
fn the_last_rows_cost_at_most_two_blocks_and_are_numbered_only_after_the_scan() {
    let block = 4_096;
    for final_break in [false, true] {
        let model = log(40 * block / 17, final_break); // 40 blocks
        let all = model.rows();
        let last = slice(&all, all.len() - 5, 5);

        let (mut cold, source) = reader_of(&model, block, 1 << 20);
        let got = cold.last_rows(&unscanned(&model, block, 16), 5).unwrap();
        assert_eq!(got, without_numbers(&last), "before the scan, final break {final_break}");
        assert!(
            source.counters.bytes_read() <= 2 * block as u64,
            "read {} bytes for the last rows",
            source.counters.bytes_read()
        );

        let index = scanned_index(&model, block, 16);
        let (mut warm, source) = reader_of(&model, block, 1 << 20);
        let got = warm.last_rows(&index, 5).unwrap();
        assert_eq!(got, last, "after the scan, final break {final_break}");
        assert!(source.counters.bytes_read() <= 2 * block as u64, "after the scan: {}", source.counters.bytes_read());
        let end = model.bytes.len() as u64;
        let by_byte = warm.rows_from_byte(&index, end, 1).unwrap();
        assert_eq!(by_byte, slice(&all, all.len() - 1, 1), "the file's length holds the last row");
    }
}

/// A file source that counts the bytes it returns.
struct CountingFile(std::fs::File, Rc<Cell<u64>>);

impl Source for CountingFile {
    fn len(&self) -> io::Result<u64> {
        self.0.len()
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read_at(offset, buf)?;
        self.1.set(self.1.get() + n as u64);
        Ok(n)
    }
}

// The 4 GiB file. Breaks it: a jump to the end scanning (or reading) the file: it would read gigabytes. A
// bug. The file is sparse, only the last 14 bytes are written; skipped (and said so) where the file system makes the
// file dense.
#[cfg(unix)]
#[test]
fn the_end_of_a_4_gib_sparse_file_reads_at_most_two_blocks() {
    use std::io::{Seek, SeekFrom, Write};
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    // A probe first: a file system that fills `set_len` with zeros would write 4 GiB, so ask for 64 MiB and see.
    let probe = std::fs::File::create(dir.path().join("probe")).unwrap();
    if probe.set_len(64 * 1024 * 1024).is_err() || probe.metadata().unwrap().blocks() * 512 > 1024 * 1024 {
        eprintln!("SKIPPED the 4 GiB sparse case: this file system has no sparse files");
        return;
    }
    let path = dir.path().join("sparse.log");
    let len: u64 = 4 * 1024 * 1024 * 1024;
    let mut file = std::fs::File::create(&path).unwrap();
    if let Err(e) = file.set_len(len) {
        eprintln!("SKIPPED the 4 GiB sparse case: set_len refused: {e}");
        return;
    }
    file.seek(SeekFrom::Start(len - 14)).unwrap();
    file.write_all(b"\none\ntwo\nthree").unwrap(); // a line break first: the zeros before it are one endless line
    file.sync_all().unwrap();
    let on_disk = file.metadata().unwrap().blocks() * 512;
    if on_disk > 64 * 1024 * 1024 {
        eprintln!("SKIPPED the 4 GiB sparse case: the file system allocated {on_disk} bytes");
        return;
    }
    let read = Rc::new(Cell::new(0));
    let source = CountingFile(std::fs::File::open(&path).unwrap(), read.clone());
    let mut reader = Reader::new(source, format(Encoding::Utf8), BLOCK, CACHE_BOUND);
    let index = LineIndex::new(format(Encoding::Utf8), BLOCK, INDEX_STEP, stamp(len, 1));
    let rows = reader.last_rows(&index, 3).unwrap();
    let got: Vec<(&str, std::ops::Range<u64>, Option<u64>)> =
        rows.iter().map(|r| (r.text.as_str(), r.bytes.clone(), r.line)).collect();
    assert_eq!(got, vec![("one", len - 13..len - 10, None), ("two", len - 9..len - 6, None), ("three", len - 5..len, None)]);
    assert!(read.get() <= 2 * BLOCK as u64, "read {} bytes", read.get());
}

/// The `k`-th block of the cache file: lines of 10 bytes, so every 1,000-byte block holds whole lines.
fn lines_of_ten(n: usize) -> Model {
    let lines: Vec<String> = (0..n).map(|i| format!("ln{i:07}")).collect();
    Model::new(Encoding::Utf8, lines, &vec![false; n])
}

// Least recently used. Breaks it: first-in-first-out (the touched block 0 would be evicted instead of 1);
// a second read of a cached block going to the source again; an eviction of the newest block. All bugs. Bound
// 4,500: four 1,000-byte blocks fit, the fifth evicts one.
#[test]
fn the_least_recently_used_block_goes_first_and_a_cached_block_reads_nothing() {
    let model = lines_of_ten(700);
    let (mut reader, source) = reader_of(&model, 1_000, 4_500);
    let index = unscanned(&model, 1_000, 16);
    let mut touch = |k: u64| -> u64 {
        let before = source.counters.bytes_read();
        let offset = 1_000 * k + 500; // a line start in the middle of block k
        let rows = reader.rows_from_byte(&index, offset, 1).unwrap();
        assert_eq!(rows[0].text, format!("ln{:07}", offset / 10), "block {k}");
        source.counters.bytes_read() - before
    };
    for k in 0..4 {
        let read = touch(k);
        assert!(read > 0 && read <= 1_000, "block {k} is read once: {read}");
    }
    assert_eq!(touch(0), 0, "a cached block reads nothing");
    touch(4); // five blocks do not fit: the least recently used (1) goes, not the touched 0
    assert_eq!(touch(0), 0, "block 0 was touched last, it survives");
    assert!(touch(1) > 0, "block 1 was the least recently used, it was evicted");
}

// The bound. Breaks it: a cache that grows with the scroll (the 4 GB file's memory); a cache that never
// fills (the cache would be 0). Bugs. A file of 50 times the 64 KiB bound is walked through.
#[test]
fn the_cache_never_passes_its_bound_over_a_long_scroll() {
    let bound = 64 * 1024;
    let lines: Vec<String> = (0..32_768).map(|n| format!("{n:07}{}", "x".repeat(92))).collect(); // 100 bytes with `\n`
    let model = Model::new(Encoding::Utf8, lines, &vec![false; 32_768]);
    let len = model.bytes.len() as u64;
    assert!(len >= 50 * bound as u64 - 1, "the file is 50 times the bound");
    let (mut reader, _) = reader_of(&model, 4_096, bound);
    let index = unscanned(&model, 4_096, 16);
    let mut most = 0;
    let mut offset = 0;
    while offset < len {
        let rows = reader.rows_from_byte(&index, offset, 1).unwrap();
        assert_eq!(rows[0].text, model.lines[(offset / 100) as usize], "offset {offset}");
        most = most.max(reader.cached_bytes());
        assert!(reader.cached_bytes() <= bound, "{} cached bytes at offset {offset}", reader.cached_bytes());
        offset += 2_999;
    }
    assert!(most >= 8 * 4_096, "the cache is used: at most {most} bytes held");
}

// Breaks it: `rows_from_byte` on a done index decoding the whole long line that holds the offset (every
// scroll step of a file with a 59 MiB line would reread the line), or numbering the short line after a long one
// wrong because the long line was skipped without counting its `\n`. Bugs. A long line of about 25 blocks.
#[test]
fn a_byte_in_the_middle_of_a_long_line_reads_a_few_blocks_and_the_next_line_keeps_its_number() {
    let block = 4_096;
    let long = "a".repeat(100_000);
    let mut lines: Vec<&str> = vec!["s0", "s1", "s2", long.as_str(), "after", "s5", "s6"];
    lines.extend(["s7"; 20]);
    let model = Model::plain(Encoding::Utf8, &lines);
    let index = scanned_index(&model, block, 4);
    let (mut reader, source) = reader_of(&model, block, 1 << 20);
    let middle = model.starts[3] + 50_000;
    let rows = reader.rows_from_byte(&index, middle, 1).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].continuation, "a row in the middle of a long line is a continuation row");
    assert_eq!(rows[0].line, None);
    assert!(rows[0].bytes.start <= middle && middle < rows[0].bytes.end, "the row holds the offset: {:?}", rows[0].bytes);
    assert!(source.counters.bytes_read() <= 4 * block as u64, "read {} bytes", source.counters.bytes_read());

    let after = reader.rows_from_byte(&index, model.starts[4], 2).unwrap();
    assert_eq!(after[0].text, "after");
    assert_eq!(after[0].line, Some(4), "the short line after the long one keeps its number");
    assert_eq!(after[1].line, Some(5));
}

// Breaks it: `NeedScan` for a line past the end of a finished index (the caller would wait for a scan
// that answers `Done` at once, forever). A bug.
#[test]
fn a_line_far_past_the_end_of_a_done_index_is_an_empty_answer() {
    let model = Model::plain(Encoding::Utf8, &["a"; 10]);
    let index = scanned_index(&model, 64, INDEX_STEP);
    assert_eq!(index.lines(), Some(10));
    let (mut reader, _) = reader_of(&model, 64, 1 << 20);
    let got = reader.rows_from_line(&index, 5_000, 3);
    assert!(matches!(&got, Ok(rows) if rows.is_empty()), "{got:?}");
}

// The Cut case. Breaks it: a deep byte in a long line giving a numbered row, or rows with
// characters lost or doubled between them (the first row starts at the search window, not at the line start). Bugs.
#[test]
fn a_byte_deep_in_a_long_line_gives_continuation_rows_without_gaps() {
    let long = "a".repeat(10_000);
    let model = Model::plain(Encoding::Utf8, &["head", long.as_str(), "tail"]);
    let index = scanned_index(&model, 64, 4);
    let (mut reader, _) = reader_of(&model, 64, 1 << 20);
    let deep = model.starts[1] + 5_000;
    let rows = reader.rows_from_byte(&index, deep, 2).unwrap(); // the two rows left of the long line
    assert_eq!(rows.len(), 2);
    assert!(rows[0].bytes.start <= deep && deep < rows[0].bytes.end, "{:?}", rows[0].bytes);
    for (i, row) in rows.iter().enumerate() {
        assert!(row.continuation, "row {i}");
        assert_eq!(row.line, None, "row {i}");
        assert_eq!(row.text, "a".repeat(row.bytes.end as usize - row.bytes.start as usize), "row {i}");
        if i > 0 {
            assert_eq!(row.bytes.start, rows[i - 1].bytes.end, "no gap before row {i}");
        }
    }
}

// Only the Cut row itself has no line number; the lines after the long line keep theirs.
// Breaks it: the lines after a Cut row numbered `None` (or counted from the cut), so the gutter loses its numbers
// below a long line. A bug.
#[test]
fn the_lines_after_a_cut_row_keep_their_exact_numbers() {
    let long = "a".repeat(10_000);
    let model = Model::plain(Encoding::Utf8, &["head", long.as_str(), "tail", "last"]);
    let index = scanned_index(&model, 64, 4);
    let (mut reader, _) = reader_of(&model, 64, 1 << 20);
    let rows = reader.rows_from_byte(&index, model.starts[1] + 5_000, 6).unwrap();
    let first_line = rows.iter().position(|r| !r.continuation).expect("the rows reach past the long line");
    assert!(first_line >= 1, "the cut rows come first");
    assert!(rows[..first_line].iter().all(|r| r.continuation && r.line.is_none()));
    assert_eq!(rows.len(), first_line + 2, "{rows:?}");
    assert_eq!((rows[first_line].text.as_str(), rows[first_line].line), ("tail", Some(2)));
    assert_eq!((rows[first_line + 1].text.as_str(), rows[first_line + 1].line), ("last", Some(3)));
}

// Breaks (bug): Ctrl+End numbers from the old count after the file grew and before the index knows.
#[test]
fn rows_past_the_scanned_end_of_a_grown_file_have_no_numbers() {
    let model = Model::plain(Encoding::Utf8, &["one", "two", ""]);
    let index = scanned_index(&model, 64, 16);
    let (mut reader, source) = reader_of(&model, 64, 1 << 20);
    source.data.borrow_mut().extend_from_slice(b"three\nfour\n");
    let last = reader.last_rows(&index, 2).unwrap();
    assert_eq!(last.iter().map(|row| (row.text.as_str(), row.line)).collect::<Vec<_>>(), [("four", None), ("", None)]);
    let from = reader.rows_from_byte(&index, model.bytes.len() as u64 + 6, 1).unwrap();
    assert_eq!((from[0].text.as_str(), from[0].line), ("four", None));
}
