//! `find::Search` run over the file's lines from a place, its matches told as bytes of the file.

use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::ops::Range;

use crate::file::{Encoding, TextFormat};
use crate::find::{Matcher, Pieces, Search, Start};
use crate::large::reader::decode;
use crate::large::{Source, block_len, bom_len, is_ascii_unit, read_full, unit_len};

pub(in crate::large) struct Bytes<'a, S: Source> {
    pub(in crate::large) source: &'a mut S,
    pub(in crate::large) format: TextFormat,
    pub(in crate::large) block: usize,
    /// The length of the version open: a source shorter than that has failed.
    pub(in crate::large) len: u64,
}

impl<S: Source> Bytes<'_, S> {
    fn read(&mut self, range: Range<u64>) -> io::Result<Vec<u8>> {
        let mut data = vec![0; range.end.saturating_sub(range.start) as usize];
        let read = read_full(self.source, range.start, &mut data)?;
        data.truncate(read);
        Ok(data)
    }

    /// Where a search from byte `place` starts: at the start of its line when a line end lies within `window` bytes
    /// before it, else inside the line, `inside` bytes before the place.
    pub(super) fn begin_at(&mut self, place: u64, window: usize, inside: usize) -> io::Result<Begin> {
        let (bom, unit) = (bom_len(&self.format), unit_len(&self.format) as u64);
        let aligned = |byte: u64| byte.saturating_sub(bom) / unit * unit + bom;
        let place = aligned(place.min(self.len));
        let low = aligned(place.saturating_sub(window as u64));
        let data = self.read(low..place)?;
        let mut units = data.chunks_exact(unit as usize);
        if let Some(last) = units.rposition(|bytes| is_ascii_unit(&self.format, bytes, b'\n')) {
            return Ok(Begin::line(low + (last as u64 + 1) * unit));
        }
        if low == bom {
            return Ok(Begin::line(bom));
        }
        let byte = aligned(place.saturating_sub(inside as u64));
        let base = aligned(byte.saturating_sub(4));
        let around = self.read(base..(byte + 2).min(self.len))?;
        let mut at = ((byte - base) as usize).min(around.len());
        // A start inside a character moves back to it.
        match self.format.encoding {
            Encoding::Utf8 | Encoding::Utf8Bom => {
                while at > 0 && around.get(at).is_some_and(|b| b & 0xC0 == 0x80) {
                    at -= 1;
                }
            }
            Encoding::Utf16Le | Encoding::Utf16Be => {
                let high = usize::from(self.format.encoding == Encoding::Utf16Le);
                if around.get(at + high).is_some_and(|b| (0xDC..=0xDF).contains(b)) {
                    at = at.saturating_sub(2);
                }
            }
        }
        let mut before = String::new();
        decode_into(&self.format, &around[..at], true, &mut before, 0, &mut VecDeque::new());
        let start = match before.chars().next_back() {
            Some('\n') => Start::Line,
            Some(before) => Start::After(before),
            // Only bytes of a character cut off lie behind: the line goes on through them.
            None if base > bom => Start::After(char::REPLACEMENT_CHARACTER),
            None => Start::Line,
        };
        Ok(Begin { byte: base + at as u64, start })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Begin {
    pub(super) byte: u64,
    start: Start,
}

impl Begin {
    pub(super) fn line(byte: u64) -> Begin {
        Begin { byte, start: Start::Line }
    }
}

/// Appends the characters of `bytes` to `text` and returns how many bytes they took: all of them when `last`, else all
/// but a character the next bytes may belong to. `short` gets, for each character whose UTF-8 is longer or shorter than
/// its bytes in the file, its place in the whole text (`base` is that of `text`'s start) and those bytes.
fn decode_into(
    format: &TextFormat,
    bytes: &[u8],
    last: bool,
    text: &mut String,
    base: usize,
    short: &mut VecDeque<(usize, u8)>,
) -> usize {
    let utf8 = matches!(format.encoding, Encoding::Utf8 | Encoding::Utf8Bom);
    let mut used = 0;
    while used < bytes.len() {
        if utf8 {
            let valid = match std::str::from_utf8(&bytes[used..]) {
                Ok(valid) => valid,
                Err(error) => std::str::from_utf8(&bytes[used..used + error.valid_up_to()]).unwrap_or_default(),
            };
            text.push_str(valid);
            used += valid.len();
        }
        let rest = &bytes[used..];
        if rest.is_empty() || (rest.len() < 4 && !last) {
            break;
        }
        let (character, size) = decode(format, &rest[..rest.len().min(4)]);
        if utf8 && character.len_utf8() != size {
            short.push_back((base + text.len(), size as u8));
        }
        text.push(character);
        used += size;
    }
    used
}

/// Turns places in the decoded text into bytes of the file, going forwards only.
struct Places {
    utf16: bool,
    /// The place in the whole text of the text kept.
    base: usize,
    /// The place reached, in the text kept, and its byte in the file.
    at: usize,
    byte: u64,
    short: VecDeque<(usize, u8)>,
}

impl Places {
    fn byte_of(&mut self, text: &str, place: usize) -> u64 {
        let to = place - self.base;
        let part = &text[self.at..to];
        if self.utf16 {
            self.byte += part.chars().map(|c| 2 * c.len_utf16() as u64).sum::<u64>();
        } else {
            self.byte += part.len() as u64;
            while let Some(&(at, size)) = self.short.front()
                && at < place
            {
                self.byte = self.byte + u64::from(size) - char::REPLACEMENT_CHARACTER.len_utf8() as u64;
                self.short.pop_front();
            }
        }
        self.at = to;
        self.byte
    }

    /// Drops the first `count` bytes of `text`, which no place to come lies in.
    fn forget(&mut self, text: &mut String, count: usize) {
        if self.at < count {
            self.byte_of(text, self.base + count);
        }
        text.drain(..count);
        self.at -= count;
        self.base += count;
    }
}

pub(super) struct Sweep {
    pub(super) search: Search,
    piece: usize,
    pub(super) begin: u64,
    /// The next byte to decode, and the bytes read from it that are only part of a character.
    at: u64,
    carry: Vec<u8>,
    /// The decoded text a match may still be told in: the line not yet ended, a piece of it at most, and a block.
    text: String,
    /// Where the line not yet ended starts in `text`.
    open: usize,
    places: Places,
    /// No match that starts at or after this byte is wanted.
    until: u64,
    pub(super) line: u64,
    paused: bool,
    /// The file's end is read, and `ended` once the search is told so.
    pub(super) last: bool,
    ended: bool,
    /// All that can start before `until` is read.
    past: bool,
    /// The file's length at the last read.
    pub(super) len: u64,
}

impl Sweep {
    pub(super) fn new(matcher: &Matcher, pieces: Pieces, format: TextFormat, begin: Begin, until: u64) -> Sweep {
        let utf16 = matches!(format.encoding, Encoding::Utf16Le | Encoding::Utf16Be);
        Sweep {
            search: matcher.search_in_pieces(begin.start, pieces),
            piece: pieces.piece,
            begin: begin.byte,
            at: begin.byte,
            carry: Vec::new(),
            text: String::new(),
            open: 0,
            places: Places { utf16, base: 0, at: 0, byte: begin.byte, short: VecDeque::new() },
            until,
            line: begin.byte,
            paused: false,
            last: false,
            ended: false,
            past: false,
            len: 0,
        }
    }

    /// Searches about a block more, or what a pause left. `found` gets a match's bytes and the start of the last line
    /// read; `go_on` is `find`'s. True: there is nothing more to search.
    pub(super) fn turn<S: Source>(
        &mut self,
        file: &mut Bytes<'_, S>,
        mut found: impl FnMut(Range<u64>, u64),
        mut go_on: impl FnMut() -> bool,
    ) -> io::Result<bool> {
        let read = if self.paused || self.last { None } else { Some(self.read(file)?) };
        let Sweep { search, text, places, line, len, .. } = self;
        let mut tell = |m: Range<usize>| {
            let start = places.byte_of(text, m.start).min(*len);
            let end = places.byte_of(text, m.end).min(*len);
            found(start..end, *line);
        };
        if self.paused {
            self.paused = !search.resume(&mut tell, &mut go_on);
        } else if let Some(from) = read {
            self.paused = !search.feed(&text[from..], &mut tell, &mut go_on);
        }
        if !self.paused && self.last && !self.ended {
            self.ended = true;
            self.paused = !search.end(&mut tell, &mut go_on);
        }
        Ok(!self.paused && (self.ended || self.past))
    }

    /// Decodes the next block after the text kept; where its part of the text starts.
    fn read<S: Source>(&mut self, file: &mut Bytes<'_, S>) -> io::Result<usize> {
        let len = file.source.len()?;
        if len < file.len {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let block = block_len(&file.format, file.block);
        let next = self.at + self.carry.len() as u64;
        let mut data = std::mem::take(&mut self.carry);
        data.extend(file.read(next..len.min(next + block as u64))?);
        let last = self.at + data.len() as u64 >= len;

        let tail = self.text.floor_char_boundary(self.text.len().saturating_sub(self.piece + 8));
        let gone = self.open.max(tail);
        // Not at every block: a long line read in small ones would be moved down each time.
        if gone >= self.piece / 4 || 2 * gone >= self.text.len() {
            self.places.forget(&mut self.text, gone);
            self.open = self.open.saturating_sub(gone);
        }

        let from = self.text.len();
        let used = decode_into(&file.format, &data, last, &mut self.text, self.places.base, &mut self.places.short);
        if let Some(end) = self.text[from..].rfind('\n') {
            self.open = from + end + 1;
        }
        let unit = unit_len(&file.format);
        let ends = |bytes: &[u8]| is_ascii_unit(&file.format, bytes, b'\n');
        if let Some(end) = data[..used].chunks_exact(unit).rposition(ends) {
            let after = self.at + ((end + 1) * unit) as u64;
            self.line = after;
            self.past = after >= self.until;
        }
        self.at += used as u64;
        self.carry = data.split_off(used);
        // A line with no end in sight: a piece of it past `until` has every match that starts before.
        self.past |= self.at >= self.until.saturating_add(2 * self.piece as u64 + block as u64);
        self.last = last;
        self.len = len;
        Ok(from)
    }
}
