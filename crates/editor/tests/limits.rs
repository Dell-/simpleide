//! The classes of files at the product limits (no scaling).

mod common;

use std::fs::File;
use std::io::Write;

use common::{open, text_of, write};
use editor::file::{self, HEAD, LARGE_LINES, LARGE_SIZE, LargeReason, Limits, Opened};

fn large(bytes: &[u8]) -> Option<LargeReason> {
    let dir = tempfile::tempdir().unwrap();
    match open(&write(dir.path(), "f.txt", bytes)) {
        Ok(Opened::Large(reason)) => Some(reason),
        Ok(Opened::Text { .. }) => None,
        other => panic!("expected text or large, got {other:?}"),
    }
}

// Bug caught: the size limit decided after reading the file (AR-24), or off by one. The head of the big file holds a
// zero byte: a read would give NotText, only the size decides Large(Size). Sparse files, 8 KiB written.
#[test]
fn a_file_of_50_mib_is_large_by_size_without_a_read_and_one_byte_less_is_text() {
    let dir = tempfile::tempdir().unwrap();
    let big = dir.path().join("big");
    let mut f = File::create(&big).unwrap();
    f.write_all(&[0u8; 100]).unwrap();
    f.set_len(LARGE_SIZE).unwrap();
    assert_eq!(open(&big), Ok(Opened::Large(LargeReason::Size)));

    let under = dir.path().join("under");
    let mut f = File::create(&under).unwrap();
    f.write_all(&[b'a'; HEAD]).unwrap();
    f.set_len(LARGE_SIZE - 1).unwrap();
    let (text, _) = text_of(&under);
    assert_eq!(text.len() as u64, LARGE_SIZE - 1);
}

// Bug caught: an off-by-one at 2,000,000 lines (counting newlines, or `>` for `>=`).
#[test]
fn two_million_lines_is_large_and_one_less_is_text() {
    assert_eq!(large(&vec![b'\n'; 2_000_000]), Some(LargeReason::Lines)); // 2,000,001 lines
    assert_eq!(large(&vec![b'\n'; 1_999_999]), None); // 2,000,000 lines
}

fn long_among(newlines: usize, long: usize, ending: &str) -> Vec<u8> {
    let mut s = "a".repeat(long);
    s.push_str(ending);
    s.push_str(&ending.repeat(newlines - 1));
    s.into_bytes()
}

// Bug caught: an off-by-one at 16 KiB or at 4,000 lines; the line ending counted in the line's length.
#[test]
fn a_line_over_16_kib_among_more_than_4000_lines_is_large() {
    assert_eq!(large(&long_among(4_000, 16_385, "\n")), Some(LargeReason::LongLine)); // 4,001 lines
    assert_eq!(large(&long_among(4_000, 16_384, "\n")), None);
    assert_eq!(large(&long_among(3_999, 16_385, "\n")), None); // 4,000 lines
    assert_eq!(large(&long_among(4_000, 16_384, "\r\n")), None); // 16,384 bytes without the \r\n
    assert_eq!(large(&long_among(4_000, 16_385, "\r\n")), Some(LargeReason::LongLine));
}

// Bug caught: characters counted for bytes (the limit is bytes of the decoded text): 10,000 `é` are 20,000 bytes.
#[test]
fn the_long_line_limit_counts_bytes_not_characters() {
    let mut bytes = "é".repeat(10_000).into_bytes();
    bytes.extend_from_slice(&b"\n".repeat(4_000));
    assert_eq!(large(&bytes), Some(LargeReason::LongLine));
}

// Bug caught: a short file with one huge line sent to the read-only view (the rule needs more than 4,000 lines).
#[test]
fn one_5_mib_line_without_a_break_is_text() {
    assert_eq!(large(&vec![b'x'; 5 * 1024 * 1024]), None);
}

// Breaks (bug): soft wrap on for every file, or off for the long line it is there for.
#[test]
fn only_a_short_file_with_a_line_over_16_kib_wraps() {
    let long = "x".repeat(file::LONG_LINE_BYTES + 1);
    let limit = "x".repeat(file::LONG_LINE_BYTES);
    for (text, wraps) in [
        ("short\n".repeat(10), false),
        (format!("{limit}\n"), false),
        (format!("a\n{long}\nb\n"), true),
        (format!("{long}{}", "\n".repeat(3999)), true),
        (format!("{long}{}", "\n".repeat(4000)), false),
    ] {
        assert_eq!(file::wraps(&text), wraps, "{} bytes", text.len());
    }
}

// Bug caught: a binary given the loading tab, though its first bytes already tell, or a text without one.
#[test]
fn a_file_of_1_mib_gets_a_loading_tab_only_when_its_head_reads_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let text = vec![b'a'; file::LOADING_BAR_FROM as usize];
    let binary = vec![0; text.len()];
    let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain([b'a', 0].repeat(text.len() / 2)).collect();
    for (name, bytes, loads) in [
        ("text", &text[..], true),
        ("utf16", &utf16[..], true),
        ("binary", &binary[..], false),
        ("small", &text[1..], false),
        ("picture.png", &text[..], false),
    ] {
        assert_eq!(file::loads_in_its_tab(&write(dir.path(), name, bytes)), loads, "{name}");
    }
    assert!(!file::loads_in_its_tab(&dir.path().join("gone")), "gone");
}

// Breaks (bug): a test seam that changes the product's limits, or `open` and `open_with` telling different files large;
// a limit of the seam that the classes do not follow.
#[test]
fn open_with_takes_its_limits_and_open_is_the_product_limits() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits { size: 3 * 1024 * 1024, lines: 100, long_line: 64, long_line_min_lines: 10 };
    let with = |name: &str, bytes: &[u8]| file::open_with(&write(dir.path(), name, bytes), &limits);
    assert_eq!(with("size", &vec![b'a'; 3 * 1024 * 1024]), Ok(Opened::Large(LargeReason::Size)));
    assert!(matches!(with("under", &vec![b'a'; 3 * 1024 * 1024 - 1]), Ok(Opened::Text { .. })));
    assert_eq!(with("lines", &b"\n".repeat(100)), Ok(Opened::Large(LargeReason::Lines))); // 101 lines
    assert!(matches!(with("lines-under", &b"\n".repeat(99)), Ok(Opened::Text { .. })));
    let long = |newlines: usize, length: usize| {
        [vec![b'a'; length], b"\n".repeat(newlines)].concat()
    };
    assert_eq!(with("long", &long(10, 65)), Ok(Opened::Large(LargeReason::LongLine))); // 11 lines
    assert!(matches!(with("long-short-line", &long(10, 64)), Ok(Opened::Text { .. })));
    assert!(matches!(with("long-few-lines", &long(9, 65)), Ok(Opened::Text { .. })));
    assert_eq!(Limits::PRODUCT.size, LARGE_SIZE);
    assert_eq!(Limits::PRODUCT.lines, LARGE_LINES);
}

// Breaks (bug): `open` changed by the seam (the large-file edges by the product's limits, both entry points agreeing).
#[test]
fn open_answers_as_open_with_the_product_limits_at_the_edges() {
    let dir = tempfile::tempdir().unwrap();
    let sparse = dir.path().join("sparse");
    File::create(&sparse).unwrap().set_len(LARGE_SIZE).unwrap();
    let lines = write(dir.path(), "lines", &b"\n".repeat(2_000_000));
    let fewer = write(dir.path(), "fewer", &b"\n".repeat(1_999_999));
    let long = write(dir.path(), "long", &long_among(4_000, 20 * 1024, "\n"));
    let few_long = write(dir.path(), "few-long", &long_among(3_999, 20 * 1024, "\n"));
    for path in [&sparse, &lines, &fewer, &long, &few_long] {
        let product = file::open_with(path, &Limits::PRODUCT);
        match (file::open(path), product) {
            (Ok(Opened::Large(a)), Ok(Opened::Large(b))) => assert_eq!(a, b, "{}", path.display()),
            (Ok(Opened::Text { text: a, .. }), Ok(Opened::Text { text: b, .. })) => {
                assert_eq!(a, b, "{}", path.display());
            }
            other => panic!("{}: {other:?}", path.display()),
        }
    }
    assert_eq!(file::open(&sparse), Ok(Opened::Large(LargeReason::Size)));
    assert_eq!(file::open(&lines), Ok(Opened::Large(LargeReason::Lines)));
    assert_eq!(file::open(&long), Ok(Opened::Large(LargeReason::LongLine)));
}

// Breaks (bug): the loading text tab for a file that is large by the seam's size, which would read it as text first.
#[test]
fn a_file_large_by_its_size_gets_no_loading_text_tab() {
    let dir = tempfile::tempdir().unwrap();
    let limits = Limits { size: 2 * file::LOADING_BAR_FROM, ..Limits::PRODUCT };
    let under = write(dir.path(), "under", &vec![b'a'; 2 * file::LOADING_BAR_FROM as usize - 1]);
    let at = write(dir.path(), "at", &vec![b'a'; 2 * file::LOADING_BAR_FROM as usize]);
    assert!(file::loads_in_its_tab_with(&under, &limits));
    assert!(!file::loads_in_its_tab_with(&at, &limits));
}

// Breaks (bug): a gutter that grows while the scan counts, or one too narrow for the file's lines.
#[test]
fn the_gutter_of_a_large_file_has_the_digits_of_its_bytes() {
    for (len, digits) in [(0, 3), (999, 3), (1_000, 4), (3 * 1024 * 1024, 7), (4 << 30, 10)] {
        assert_eq!(editor::large::gutter_digits(len), digits, "{len}");
    }
}
