//! Tests of the moves through the rows. The expected rows come from the generator's logical lines (`Model`).

use super::*;
use crate::file::Encoding;
use crate::large::Reader;
use crate::large::test_support::{ENCODINGS, MemSource, Model, Rng, format, is_need_scan, scanned_index};

fn reader_of(model: &Model, block: usize, bound: usize) -> Reader<MemSource> {
    Reader::new(MemSource::new(model.bytes.clone()), format(model.encoding), block, bound)
}

fn place(row: &Row) -> Place {
    Place { byte: row.bytes.start, continuation: row.continuation }
}

// Breaks (bug): a step back or forward that lands mid-line, skips a row at a block border, or numbers wrongly.
#[test]
fn rows_before_and_after_a_row_are_those_of_the_file() {
    // A block longer than any line: a row's line start is found, never cut.
    for (seed, block) in [(11u64, 1_300usize), (12, 1_500), (13, 4_096)] {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for case in 0..12 {
            let model = Model::random(&mut rng, ENCODINGS[case % 4]);
            let index = scanned_index(&model, block, 3);
            let mut reader = reader_of(&model, block, 1 << 20);
            let all = model.rows();
            for n in 0..all.len() {
                let what = format!("block {block}, case {case}, row {n}, {:?}", model.encoding);
                let at = place(&all[n]);
                assert_eq!(reader.rows_at(&index, at, 3).unwrap(), all[n..(n + 3).min(all.len())], "{what}");
                for by in [1, 2, 5, 100] {
                    let back = place(&all[n.saturating_sub(by)]);
                    let forward = place(&all[(n + by).min(all.len() - 1)]);
                    assert_eq!(reader.row_back(at, by as u64).unwrap(), back, "{what}, back {by}");
                    assert_eq!(reader.row_forward(at, by as u64).unwrap(), forward, "{what}, forward {by}");
                }
            }
        }
    }
}

// Breaks (bug): the highlighter given a row for a line, or a whole line of megabytes.
#[test]
fn the_lines_for_the_highlighter_are_whole_up_to_the_bound() {
    let long = "x".repeat(10_000);
    let longer = "y".repeat(20_000);
    let model = Model::plain(Encoding::Utf8, &["one", &long, &longer, "last"]);
    let mut reader = reader_of(&model, 512, 1 << 20);
    let mut at = Some(0);
    for (n, text) in ["one".to_string(), long.clone(), "y".repeat(4_096), "last".to_string()].into_iter().enumerate() {
        let (line, whole, next) = reader.line_text(at.unwrap(), 10_000, u64::MAX).unwrap();
        assert_eq!((line, whole), (text, n != 2), "line {n}");
        assert_eq!(next, model.starts.get(n + 1).copied(), "line {n}");
        at = next;
    }
}

// Breaks (bug, AR-24): a cache that grows with the scroll, an index that keeps more than one offset a step.
#[test]
fn a_long_walk_through_a_file_keeps_the_cache_and_the_index_bounded() {
    const BOUND: usize = 64 * 1024;
    let line = "z".repeat(63);
    let lines = vec![line.as_str(); 50 * BOUND / 64 + 1];
    let model = Model::plain(Encoding::Utf8, &lines);
    assert!(model.bytes.len() >= 50 * BOUND - 64);
    let index = scanned_index(&model, 4 * 1024, 1_024);
    assert_eq!(index.index_entries() as u64, index.lines().unwrap() / 1_024 + 1);
    let mut reader = reader_of(&model, 4 * 1024, BOUND);
    let mut rng = Rng(7);
    for step in 0..400 {
        let at = reader.rows_from_byte(&index, rng.next() % model.bytes.len() as u64, 1).unwrap();
        let back = reader.row_back(place(&at[0]), 40).unwrap();
        assert_eq!(reader.rows_at(&index, back, 40).unwrap().len(), 40.min(lines.len()), "step {step}");
        assert!(reader.cached_bytes() <= BOUND, "step {step}: {}", reader.cached_bytes());
    }
}

// Breaks (bug): a walk back through a line longer than the blocks searched that stops, or goes round.
#[test]
fn a_walk_back_through_a_very_long_line_reaches_the_start_of_the_file() {
    let long = "w".repeat(20_000);
    let model = Model::plain(Encoding::Utf8, &["one", &long, "last"]);
    let mut reader = reader_of(&model, 512, 1 << 20);
    let mut at = place(model.rows().last().unwrap());
    for _ in 0..100 {
        let back = reader.row_back(at, 1).unwrap();
        if back == at {
            break;
        }
        assert!(back.byte < at.byte, "{back:?} after {at:?}");
        at = back;
    }
    assert_eq!(at, Place { byte: 0, continuation: false });
}

// Breaks (bug): a line after very long ones found, or numbered, by reading all of them again.
#[test]
fn a_line_after_very_long_lines_is_found_and_numbered_without_reading_them() {
    let huge = "w".repeat(1_000_000);
    let long = "v".repeat(100_000);
    for before in [vec![huge.as_str()], vec![long.as_str(); 40]] {
        let number = before.len() as u64 + 1;
        let mut lines = before;
        lines.extend(["two", "three"]);
        let model = Model::plain(Encoding::Utf8, &lines);
        let index = scanned_index(&model, 4_096, 1_024);
        let source = MemSource::new(model.bytes.clone());
        let counters = source.counters.clone();
        let mut reader = Reader::new(source.clone(), format(model.encoding), 4_096, 1 << 20);
        let rows = reader.rows_from_line(&index, number, 1).unwrap();
        assert_eq!((rows[0].text.as_str(), rows[0].line), ("three", Some(number)));
        assert!(counters.bytes_read() < 64 * 1024, "by line: {}", counters.bytes_read());
        counters.clear();
        let mut reader = Reader::new(source, format(model.encoding), 4_096, 1 << 20);
        let rows = reader.rows_from_byte(&index, model.starts[number as usize], 1).unwrap();
        assert_eq!((rows[0].text.as_str(), rows[0].line), ("three", Some(number)));
        assert!(counters.bytes_read() < 64 * 1024, "by byte: {}", counters.bytes_read());
    }
}

// Breaks (bug): a line not scanned yet looked for to the end of the file, between every two blocks of the scan.
#[test]
fn a_line_past_the_scan_is_not_looked_for_in_the_file() {
    let long = "w".repeat(1_000_000);
    let model = Model::plain(Encoding::Utf8, &["one", &long, "last"]);
    let mut index = LineIndex::new(format(model.encoding), 4_096, 1_024, model.stamp(1));
    index.scan_block(&mut MemSource::new(model.bytes.clone())).unwrap();
    let source = MemSource::new(model.bytes.clone());
    let counters = source.counters.clone();
    let mut reader = Reader::new(source, format(model.encoding), 4_096, 1 << 20);
    assert!(is_need_scan(&reader.rows_from_line(&index, 2, 1)));
    assert_eq!(counters.bytes_read(), 0);
}
