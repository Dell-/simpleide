//! The thread's matches are those of a text tab over the same bytes. The oracle is `editor::find` over
//! the text `editor::file` shows for the file; the generator's own table turns its offsets into bytes of the file, and
//! its decoded text must be the tab's, which ties the large view's decoder to it.

use std::ops::Range;

use editor::file::{self, Encoding, Limits, Opened};
use editor::find::{Matcher, Query, Start};

use super::find::{Tab, at, expression, literal, sizes};

const ENCODINGS: [Encoding; 4] = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be];

/// A part of a generated file.
#[derive(Clone, Copy)]
enum Atom {
    Char(char),
    /// Bytes that are one U+FFFD: a sequence cut short, a lone continuation or surrogate.
    Broken(Broken),
}

#[derive(Clone, Copy)]
enum Broken {
    /// UTF-8: a lead byte without its continuation. UTF-16: a high surrogate alone.
    Cut,
    /// UTF-8: a continuation byte alone. UTF-16: a low surrogate alone.
    Stray,
    /// UTF-16: the odd last byte.
    Odd,
}

fn units(encoding: Encoding, units: &[u16]) -> Vec<u8> {
    let word = if encoding == Encoding::Utf16Le { u16::to_le_bytes } else { u16::to_be_bytes };
    units.iter().flat_map(|&unit| word(unit)).collect()
}

fn utf16(encoding: Encoding) -> bool {
    matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be)
}

/// A generated file: its bytes, the text it decodes to and, for each character of the text, its bytes in the file.
struct Model {
    bytes: Vec<u8>,
    text: String,
    places: Vec<(usize, Range<u64>)>,
}

impl Model {
    fn new(encoding: Encoding, atoms: &[Atom]) -> Model {
        let mut bytes = match encoding {
            Encoding::Utf8 => vec![],
            Encoding::Utf8Bom => vec![0xEF, 0xBB, 0xBF],
            Encoding::Utf16Le => vec![0xFF, 0xFE],
            Encoding::Utf16Be => vec![0xFE, 0xFF],
        };
        // A file whose every line end is `\r\n`, and none `\r\r\n`, is shown with `\n` only.
        let is = |i: Option<usize>, c: char| matches!(i.and_then(|i| atoms.get(i)), Some(Atom::Char(x)) if *x == c);
        let crlf = (0..atoms.len())
            .filter(|&i| is(Some(i), '\n'))
            .all(|i| is(i.checked_sub(1), '\r') && !is(i.checked_sub(2), '\r'));
        let (mut text, mut places) = (String::new(), Vec::new());
        for (i, &atom) in atoms.iter().enumerate() {
            let (stored, shown): (Vec<u8>, char) = match atom {
                Atom::Char(c) if utf16(encoding) => (units(encoding, c.encode_utf16(&mut [0; 2])), c),
                Atom::Char(c) => (c.to_string().into_bytes(), c),
                Atom::Broken(Broken::Cut) if utf16(encoding) => (units(encoding, &[0xD800]), '\u{FFFD}'),
                Atom::Broken(Broken::Stray) if utf16(encoding) => (units(encoding, &[0xDC00]), '\u{FFFD}'),
                Atom::Broken(Broken::Cut) => (vec![0xE2, 0x82], '\u{FFFD}'),
                Atom::Broken(Broken::Stray) => (vec![0x80], '\u{FFFD}'),
                Atom::Broken(Broken::Odd) => (vec![b'a'], '\u{FFFD}'),
            };
            let place = bytes.len() as u64..(bytes.len() + stored.len()) as u64;
            bytes.extend(stored);
            // The `\r` of a line end that the tab does not show has its bytes and no character.
            if crlf && shown == '\r' && is(Some(i + 1), '\n') {
                continue;
            }
            places.push((text.len(), place));
            text.push(shown);
        }
        Model { bytes, text, places }
    }

    /// Where the range `found` of the text lies in the file.
    fn in_file(&self, found: Range<usize>) -> Range<u64> {
        let first = self.places.iter().rposition(|(at, _)| *at <= found.start).unwrap();
        let last = self.places.iter().rposition(|(at, _)| *at < found.end).unwrap();
        self.places[first].1.start..self.places[last].1.end
    }

    /// The matches of a text tab over these bytes, in bytes of the file.
    fn matches(&self, query: &Query) -> Vec<Range<u64>> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.txt");
        std::fs::write(&path, &self.bytes).unwrap();
        let shown = match file::open_with(&path, &Limits::PRODUCT) {
            Ok(Opened::Text { text, .. }) => text,
            other => panic!("not a text tab's file: {other:?} for {:?}", self.bytes),
        };
        assert_eq!(shown, self.text, "the model and the text tab decode {:?} apart", self.bytes);
        let matcher = Matcher::new(query).unwrap();
        let mut search = matcher.search(Start::Line);
        let mut found = Vec::new();
        assert!(search.feed(&shown, |m| found.push(m), || true));
        assert!(search.end(|m| found.push(m), || true));
        found.into_iter().map(|m| self.in_file(m)).collect()
    }
}

/// The queries: every character (so that each one's bytes are checked), folding, whole word, line anchors and U+FFFD.
fn queries() -> Vec<Query> {
    vec![
        expression("."),
        literal("é"),
        Query { whole_word: true, ..literal("ab") },
        expression("^a.*b$"),
        literal("\u{FFFD}"),
    ]
}

/// The thread gives the count and, step by step, the places a text tab has.
fn compare(model: &Model, query: &Query, block: usize) {
    let expected = model.matches(query);
    let tab = Tab::new(model.bytes.clone(), sizes(block));
    tab.find(1, query.clone(), 0);
    let mut found = tab.counted(1);
    let context = || format!("{query:?} at block {block} over {:?}", model.bytes);
    assert_eq!(found.count, expected.len() as u64, "{}", context());
    for (i, place) in expected.iter().enumerate() {
        assert_eq!(at(&found), Some((place.clone(), Some(i as u64 + 1))), "{}", context());
        // A step onto the only match changes nothing.
        if expected.len() > 1 {
            found = tab.step(1, true, &found);
        }
    }
    if expected.len() > 1 {
        assert_eq!(at(&found), Some((expected[0].clone(), Some(1))), "round to the first: {}", context());
    }
}

fn chars(text: &str) -> Vec<Atom> {
    text.chars().map(Atom::Char).collect()
}

/// "é" both ways, whole words beside multi-byte characters, a `\r\n`, a lone `\r`, a surrogate pair.
fn named(encoding: Encoding) -> Vec<Vec<Atom>> {
    let mixed = chars("É éab €ab ab\r\naxéb\r\n😀ab\rab\nAB");
    let crlf = chars("a😀b\r\nab é\r\naxb");
    let cut = [Atom::Broken(Broken::Cut)];
    let stray = [Atom::Broken(Broken::Stray)];
    let broken = [chars("ab"), cut.to_vec(), chars("é"), stray.to_vec(), chars("ab\na"), cut.to_vec(), chars("b")];
    let mut files = vec![mixed, crlf, broken.concat()];
    if utf16(encoding) {
        files.push([chars("ab é\nab"), vec![Atom::Broken(Broken::Odd)]].concat());
    }
    files
}

// Breaks (bug): a match lost or counted twice at a block's border (a character or a `\r\n` cut by it); a place in the
// text's bytes where the file's are meant; "é" that does not find "É"; a broken byte decoded differently by the two
// views, so that the same query counts differently in a file of 49 MiB and one of 51.
#[test]
fn every_block_size_gives_the_matches_a_text_tab_has() {
    for encoding in ENCODINGS {
        for atoms in named(encoding) {
            let model = Model::new(encoding, &atoms);
            for query in queries() {
                for block in 1..=model.bytes.len() {
                    compare(&model, &query, block);
                }
            }
        }
    }
}

// Breaks (bug): as above, on mixtures nobody thought of.
#[test]
fn generated_files_give_the_matches_a_text_tab_has() {
    let pieces = [
        Atom::Char('a'),
        Atom::Char('b'),
        Atom::Char('x'),
        Atom::Char(' '),
        Atom::Char('é'),
        Atom::Char('É'),
        Atom::Char('€'),
        Atom::Char('😀'),
        Atom::Char('\r'),
        Atom::Char('\n'),
        Atom::Broken(Broken::Cut),
        Atom::Broken(Broken::Stray),
    ];
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for encoding in ENCODINGS {
        for _ in 0..8 {
            let length = below(60) + 1;
            let mut atoms: Vec<Atom> = (0..length).map(|_| pieces[below(pieces.len())]).collect();
            // A lone continuation or low surrogate right after a cut sequence would complete it.
            for i in 1..atoms.len() {
                if let (Atom::Broken(Broken::Cut), Atom::Broken(Broken::Stray)) = (atoms[i - 1], atoms[i]) {
                    atoms[i] = Atom::Char('a');
                }
            }
            let model = Model::new(encoding, &atoms);
            for query in queries() {
                for block in [1, 3, 7, 16, model.bytes.len()] {
                    compare(&model, &query, block);
                }
            }
        }
    }
}
