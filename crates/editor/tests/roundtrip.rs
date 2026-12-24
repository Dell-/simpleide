//! What is read is written back byte for byte when the format says `exact`, and a lossy decode
//! never says `exact`.

mod common;

use common::{ENCODINGS, Rng, bytes_of, text_of, write};
use editor::file::{self, Encoding, Endings, Opened};

const POOL: [&str; 9] = ["a", "Z", "7", " ", "é", "€", "😀", "ï", "x"];

fn line(rng: &mut Rng) -> String {
    (0..rng.below(6)).map(|_| POOL[rng.below(POOL.len())]).collect()
}

/// A text of one of six line-ending styles, `final_newline` or not.
fn text_in_style(rng: &mut Rng, style: usize, final_newline: bool) -> String {
    let lines = 1 + rng.below(5);
    let mut out = String::new();
    for i in 0..lines {
        let mut l = line(rng);
        if style == 3 && !l.is_empty() {
            let at = l.char_indices().nth(rng.below(l.chars().count())).map_or(0, |(i, _)| i);
            l.insert(at, '\r'); // a lone \r before a character, never before a line ending
        }
        out.push_str(&l);
        let last = i + 1 == lines;
        if last && !final_newline {
            break;
        }
        out.push_str(match style {
            0 | 3 => "\n",
            1 => "\r\n",
            2 => ["\n", "\r\n"][rng.below(2)],
            4 => "\r\r\n",
            _ => ["\n", "\r\r\n", "\r\n"][rng.below(3)],
        });
    }
    out
}

// Bug caught: CRLF turned into LF on save, a BOM dropped, a lone `\r` made a line break, a final newline added or
// removed, `\r\r\n` collapsed. Breaks it: `encode` normalising endings or ignoring the encoding (a bug).
#[test]
fn encode_of_what_open_read_is_the_same_bytes_in_every_exact_format() {
    let dir = tempfile::tempdir().unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for encoding in ENCODINGS {
        for style in 0..6 {
            for case in 0..300 {
                let text = if case == 0 { String::new() } else { text_in_style(&mut rng, style, case % 2 == 0) };
                let bytes = bytes_of(&text, encoding);
                let path = write(dir.path(), "f.txt", &bytes);
                let (read, format) = text_of(&path);
                assert!(format.exact, "{encoding:?} style {style} case {case}: {text:?} not exact");
                assert_eq!(format.encoding, encoding, "{text:?}");
                assert_eq!(file::encode(&read, &format), bytes, "{encoding:?} style {style} case {case}: {text:?}");
            }
        }
    }
}

// Bug caught: a lossy file written back as if exact (U+FFFD written over the user's bytes). Breaks it: `exact`
// left true after `from_utf8_lossy` (a bug).
#[test]
fn latin1_byte_on_line_7_is_one_replacement_character_and_not_exact() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = b"one\ntwo\nthree\nfour\nfive\nsix\n".to_vec();
    bytes.extend_from_slice(b"caf\xE9 seven\neight\n");
    let (text, format) = text_of(&write(dir.path(), "latin.txt", &bytes));
    assert_eq!(text, "one\ntwo\nthree\nfour\nfive\nsix\ncaf\u{FFFD} seven\neight\n");
    assert!(!format.exact);
    assert_eq!(format.encoding, Encoding::Utf8);
    assert_eq!(format.endings, Endings::Lf);
}

// Bug caught: `String::from_utf16_lossy` with `exact = true` (an odd byte count or an unpaired surrogate written back
// as U+FFFD). Breaks it: a bug.
#[test]
fn broken_utf16_behind_its_mark_is_text_with_a_replacement_and_not_exact() {
    let dir = tempfile::tempdir().unwrap();
    let cases: [(&str, &[u8], &str, Encoding); 4] = [
        ("le-odd", &[0xFF, 0xFE, 0x61, 0x00, 0x62], "a\u{FFFD}", Encoding::Utf16Le),
        ("be-odd", &[0xFE, 0xFF, 0x00, 0x61, 0x00], "a\u{FFFD}", Encoding::Utf16Be),
        ("le-lone-high", &[0xFF, 0xFE, 0x3D, 0xD8, 0x61, 0x00], "\u{FFFD}a", Encoding::Utf16Le),
        ("be-lone-low", &[0xFE, 0xFF, 0x00, 0x61, 0xDE, 0x00], "a\u{FFFD}", Encoding::Utf16Be),
    ];
    for (name, bytes, want, encoding) in cases {
        let (text, format) = text_of(&write(dir.path(), name, bytes));
        assert_eq!(text, want, "{name}");
        assert!(!format.exact, "{name}");
        assert_eq!(format.encoding, encoding, "{name}");
    }
}

// Bug caught: `exact` claimed for a decode that replaced bytes, found by random bytes behind each mark. Breaks it:
// `exact = true` always (a bug). The case count of exact files is asserted so the property is not vacuous.
#[test]
fn exact_implies_encode_gives_the_bytes_back_for_random_bytes_behind_each_mark() {
    let dir = tempfile::tempdir().unwrap();
    let marks: [&[u8]; 3] = [&[0xEF, 0xBB, 0xBF], &[0xFF, 0xFE], &[0xFE, 0xFF]];
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for mark in marks {
        let (mut exact_seen, mut lossy_seen) = (0, 0);
        for case in 0..300 {
            let mut bytes = mark.to_vec();
            let units = rng.below(12);
            let pairs = mark.len() == 2;
            for _ in 0..units * if pairs { 2 } else { 1 } {
                bytes.push(match rng.below(5) {
                    0 => b'\n',
                    1 => b'\r',
                    2 => b'a' + rng.below(26) as u8,
                    3 => 0xD8 + rng.below(8) as u8, // surrogate range in the high byte of a BE unit
                    _ => 1 + rng.below(255) as u8,
                });
            }
            let path = write(dir.path(), "r.bin", &bytes);
            if let Ok(Opened::Text { text, format, .. }) = file::open(&path) {
                if format.exact {
                    exact_seen += 1;
                    assert_eq!(file::encode(&text, &format), bytes, "mark {mark:?} case {case}");
                } else {
                    lossy_seen += 1;
                    assert!(text.contains('\u{FFFD}'), "not exact without a replacement: case {case} {bytes:?}");
                }
            }
        }
        assert!(exact_seen > 10 && lossy_seen > 10, "mark {mark:?}: exact {exact_seen}, lossy {lossy_seen}");
    }
}
