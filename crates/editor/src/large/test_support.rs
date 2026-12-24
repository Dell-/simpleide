//! Helpers of the large-file tests: a seeded generator of files with a naive model of their lines and rows, and an
//! in-memory `Source` that counts and can fail. The model is built from the logical lines, never by the code under
//! test, so it is an independent expectation.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::time::{Duration, UNIX_EPOCH};

use crate::disk::Stamp;
use crate::file::{Encoding, Endings, TextFormat};
use crate::large::{LargeError, LineIndex, Row, Scan, Source};

pub fn format(encoding: Encoding) -> TextFormat {
    TextFormat { encoding, endings: Endings::Mixed, exact: true }
}

pub const ENCODINGS: [Encoding; 4] = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be];

/// A stamp of identity `id` and length `len`.
pub fn stamp(len: u64, id: u64) -> Stamp {
    Stamp { len, modified: UNIX_EPOCH + Duration::from_secs(1_000 + len), id: Some(id) }
}

/// A seeded xorshift generator: the tests are deterministic.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Encodes `text` the way a file of `encoding` stores it (no BOM).
pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => text.as_bytes().to_vec(),
        Encoding::Utf16Le => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        Encoding::Utf16Be => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
    }
}

pub fn bom(encoding: Encoding) -> &'static [u8] {
    match encoding {
        Encoding::Utf8 => &[],
        Encoding::Utf8Bom => &[0xEF, 0xBB, 0xBF],
        Encoding::Utf16Le => &[0xFF, 0xFE],
        Encoding::Utf16Be => &[0xFE, 0xFF],
    }
}

/// The units a generated line is drawn from. Both orders of U+0A41 and U+0100 are among them: in UTF-16 LE the first
/// has `0A 00` across two code units (at an odd offset), in BE the second has `00 0A`.
const PIECES: [&str; 14] =
    ["a", "Z", " ", "7", "é", "€", "\u{3BE}", "\u{0A41}\u{0100}", "\u{0100}\u{0A41}", "😀", "𝄞", "x", "\t", "~"];

/// A file with the naive facts about it.
pub struct Model {
    pub encoding: Encoding,
    pub bytes: Vec<u8>,
    /// The text of each line, without its ending.
    pub lines: Vec<String>,
    /// The byte offset of the start of each line.
    pub starts: Vec<u64>,
}

impl Model {
    /// A file of `lines` joined by a line ending after each but the last (`endings[i]` true = CRLF).
    pub fn new(encoding: Encoding, lines: Vec<String>, endings: &[bool]) -> Model {
        let mut bytes = bom(encoding).to_vec();
        let mut starts = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            starts.push(bytes.len() as u64);
            bytes.extend(encode(line, encoding));
            if i + 1 < lines.len() {
                bytes.extend(encode(if endings[i] { "\r\n" } else { "\n" }, encoding));
            }
        }
        Model { encoding, bytes, lines, starts }
    }

    /// A file of the plain lines `lines` joined by `\n`.
    pub fn plain(encoding: Encoding, lines: &[&str]) -> Model {
        let endings = vec![false; lines.len()];
        Model::new(encoding, lines.iter().map(|s| s.to_string()).collect(), &endings)
    }

    /// A random file: 1 to 41 lines of 0 to 300 characters, endings LF, CRLF or mixed, a final line break or not.
    pub fn random(rng: &mut Rng, encoding: Encoding) -> Model {
        let count = rng.below(41) + 1;
        let mode = rng.below(3);
        let mut lines = Vec::new();
        for _ in 0..count {
            let length = if rng.below(4) == 0 { 0 } else { rng.below(301) };
            let mut line = String::new();
            let mut chars = 0;
            while chars < length {
                let piece = PIECES[rng.below(PIECES.len())];
                chars += piece.chars().count();
                line.push_str(piece);
            }
            lines.push(line);
        }
        if rng.below(2) == 0 {
            lines.push(String::new()); // a final line break: the last line is empty
        }
        let endings: Vec<bool> = (0..lines.len()).map(|_| if mode == 2 { rng.below(2) == 0 } else { mode == 1 }).collect();
        Model::new(encoding, lines, &endings)
    }

    pub fn stamp(&self, id: u64) -> Stamp {
        stamp(self.bytes.len() as u64, id)
    }

    /// Every row of the file in order, as the reader must give them with the whole scan done: a line of more than
    /// 4,096 characters is cut into rows of 4,096 characters.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (n, line) in self.lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            let mut start = self.starts[n];
            let mut chunks: Vec<&[char]> = chars.chunks(4_096).collect();
            if chunks.is_empty() {
                chunks.push(&[]);
            }
            for (i, chunk) in chunks.iter().enumerate() {
                let text: String = chunk.iter().collect();
                let end = start + encode(&text, self.encoding).len() as u64;
                rows.push(Row { bytes: start..end, text, line: (i == 0).then_some(n as u64), continuation: i > 0 });
                start = end;
            }
        }
        rows
    }

    /// The index in `rows()` of the first row of line `n`.
    pub fn first_row_of(&self, n: usize) -> usize {
        self.rows().iter().position(|r| r.line == Some(n as u64)).unwrap()
    }

    /// The index in `rows()` of the row that holds byte `offset`: the last row starting at or before it.
    pub fn row_at(&self, offset: u64) -> usize {
        self.rows().iter().rposition(|r| r.bytes.start <= offset).unwrap_or(0)
    }
}

/// The reads a `MemSource` saw.
#[derive(Default)]
pub struct Counters {
    /// `(offset, bytes returned)` of every successful `read_at`.
    pub reads: RefCell<Vec<(u64, usize)>>,
    /// Every read at or past this offset fails.
    pub fail_from: Cell<Option<u64>>,
}

impl Counters {
    pub fn bytes_read(&self) -> u64 {
        self.reads.borrow().iter().map(|r| r.1 as u64).sum()
    }

    pub fn clear(&self) {
        self.reads.borrow_mut().clear();
    }
}

/// An in-memory file: the bytes can change under it (a growing log), the reads are counted, a failure can be set.
#[derive(Clone)]
pub struct MemSource {
    pub data: Rc<RefCell<Vec<u8>>>,
    pub counters: Rc<Counters>,
}

impl MemSource {
    pub fn new(bytes: Vec<u8>) -> MemSource {
        MemSource { data: Rc::new(RefCell::new(bytes)), counters: Rc::new(Counters::default()) }
    }
}

impl Source for MemSource {
    fn len(&self) -> io::Result<u64> {
        Ok(self.data.borrow().len() as u64)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        if self.counters.fail_from.get().is_some_and(|from| offset >= from) {
            return Err(io::Error::other("injected"));
        }
        let data = self.data.borrow();
        let start = (offset as usize).min(data.len());
        let n = buf.len().min(data.len() - start);
        buf[..n].copy_from_slice(&data[start..start + n]);
        self.counters.reads.borrow_mut().push((offset, n));
        Ok(n)
    }
}

/// Scans `source` to the end with a bound of `len / block + 4` calls; panics when that is not enough.
pub fn scan_all<S: Source>(index: &mut LineIndex, source: &mut S, block: usize) {
    let bound = source.len().unwrap() as usize / block.max(1) + 4;
    for _ in 0..bound {
        match index.scan_block(source) {
            Ok(Scan::Done) => return,
            Ok(Scan::More) => {}
            Err(other) => panic!("scan failed: {other:?}"),
        }
    }
    panic!("the scan did not finish in {bound} calls");
}

/// A scanned index of `model` (block `block`, step `step`).
pub fn scanned_index(model: &Model, block: usize, step: u64) -> LineIndex {
    let mut index = LineIndex::new(format(model.encoding), block, step, model.stamp(1));
    scan_all(&mut index, &mut MemSource::new(model.bytes.clone()), block);
    index
}

/// Whether `result` is `Err(LargeError::NeedScan)`.
pub fn is_need_scan<T>(result: &Result<T, LargeError>) -> bool {
    matches!(result, Err(LargeError::NeedScan))
}
