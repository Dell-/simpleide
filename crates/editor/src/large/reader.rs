//! The rows around a byte offset or a line, from a source read in blocks.

use std::io;
use std::sync::Arc;

use crate::file::{Encoding, TextFormat};
use crate::large::{
    LargeError, LineIndex, ROW_CHARS, Row, Source, block_len, bom_len, is_ascii_unit, read_full, unit_len,
};

/// Where a row starts; a `continuation` row is a later part of a line over `ROW_CHARS` characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub byte: u64,
    pub continuation: bool,
}

impl Place {
    fn line(byte: u64) -> Place {
        Place { byte, continuation: false }
    }
}

mod moves;

/// What a search backwards for the start of a line found.
enum Start {
    Found(u64),
    /// No line break within the blocks searched: the first character boundary of the window instead.
    Cut(u64),
}

pub struct Reader<S: Source> {
    source: S,
    format: TextFormat,
    block: usize,
    cache_bound: usize,
    /// Block number and bytes, least recently used first. A block's number counts from the end of the BOM.
    cache: Vec<(u64, Arc<Vec<u8>>)>,
    cached: usize,
    /// The block used last: the most recently used one, found without a search.
    last: Option<(u64, Arc<Vec<u8>>)>,
    /// The last row start whose line number was counted and that number: the next count starts there.
    counted: Option<(u64, u64)>,
}

impl<S: Source> Reader<S> {
    /// A reader over `source` reading `block` bytes at a time (UTF-16: aligned to 2 bytes after the BOM) and keeping
    /// at most `cache_bound` bytes of decoded text (`CACHE_BOUND` in the product).
    pub fn new(source: S, format: TextFormat, block: usize, cache_bound: usize) -> Reader<S> {
        Reader { source, format, block, cache_bound, cache: Vec::new(), cached: 0, last: None, counted: None }
    }

    /// Up to `count` rows from the first row of `line` on. `Err(NeedScan)` when `line` lies past what `index` has
    /// scanned. Line numbers are `Some` for rows within the scan.
    pub fn rows_from_line(&mut self, index: &LineIndex, line: u64, count: usize) -> Result<Vec<Row>, LargeError> {
        if !index.has_line(line) {
            return if index.lines().is_some() { Ok(Vec::new()) } else { Err(LargeError::NeedScan) };
        }
        let (mut start, known) = index.start_before_line(line);
        for _ in known..line {
            let Some(next) = self.after_newline(start, index.scanned())? else { return Ok(Vec::new()) };
            start = next;
        }
        self.rows_from(index, Place::line(start), Some(line), count, None)
    }

    /// Up to `count` rows from the row that holds byte `offset` (the last row starting at or before it; the file's
    /// length gives the last row). Answers at once past the scan: no line numbers there (`None`).
    pub fn rows_from_byte(&mut self, index: &LineIndex, offset: u64, count: usize) -> Result<Vec<Row>, LargeError> {
        let bom = bom_len(&self.format);
        let len = self.source.len()?.max(bom);
        let byte = offset.clamp(bom, len);
        let (at, number) = self.locate(index, byte)?;
        self.rows_from(index, at, number, count, Some(byte))
    }

    /// Where to read the rows from to reach byte `byte` (the start of its line, or a cut into a very long one), and
    /// the number of that line as far as `index` knows it.
    fn locate(&mut self, index: &LineIndex, byte: u64) -> io::Result<(Place, Option<u64>)> {
        Ok(match self.line_start(byte, self.floor_of(byte))? {
            Start::Found(start) if byte < index.scanned() => {
                (Place::line(start), Some(self.line_number(index, start)?))
            }
            Start::Found(start) => (Place::line(start), self.counted_lines(index)?.map(|lines| lines - 1)),
            Start::Cut(start) => (Place { byte: start, continuation: true }, index.long_line_at(start)),
        })
    }

    /// The line count of `index`, unless the file has grown past what it was counted from.
    fn counted_lines(&mut self, index: &LineIndex) -> io::Result<Option<u64>> {
        let len = self.source.len()?;
        Ok(index.lines().filter(|_| len <= index.scanned()))
    }

    /// The lowest block a search back from `byte` for a line start goes into.
    fn floor_of(&self, byte: u64) -> u64 {
        self.block_of(byte.max(bom_len(&self.format) + 1) - 1).saturating_sub(1)
    }

    /// The last `count` rows of the file (fewer if the file has fewer), reading at most 2 blocks when the lines are
    /// short; line numbers only when `index` is done.
    pub fn last_rows(&mut self, index: &LineIndex, count: usize) -> Result<Vec<Row>, LargeError> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let bom = bom_len(&self.format);
        let len = self.source.len()?.max(bom);
        let floor = self.floor_of(len);
        let mut found = 0;
        let mut end = len;
        let (at, cut) = loop {
            match self.line_start(end, floor)? {
                Start::Found(start) => {
                    found += 1;
                    if start <= bom || found == count {
                        break (Place::line(start), false);
                    }
                    end = start - unit_len(&self.format) as u64;
                }
                Start::Cut(start) => break (Place { byte: start, continuation: true }, true),
            }
        };
        let lines = self.counted_lines(index)?;
        let number = lines.and_then(|lines| lines.checked_sub(found as u64 + u64::from(cut)));
        let mut rows = self.rows_from(index, at, number, usize::MAX, None)?;
        rows.drain(..rows.len().saturating_sub(count));
        Ok(rows)
    }

    /// The source, which the index scan reads too.
    pub fn source_mut(&mut self) -> &mut S {
        &mut self.source
    }

    /// The bytes of decoded text the cache holds now; never above the bound given to `new`.
    pub fn cached_bytes(&self) -> usize {
        self.cached
    }

    /// Up to `count` rows from the line at `at`, whose number is `number`. With `from_byte`, rows start at the last
    /// one beginning at or before that byte.
    fn rows_from(
        &mut self,
        index: &LineIndex,
        at: Place,
        mut number: Option<u64>,
        count: usize,
        from_byte: Option<u64>,
    ) -> Result<Vec<Row>, LargeError> {
        // one row more tells whether the first row is the one holding `from_byte`
        let target = if from_byte.is_some() { count.saturating_add(1) } else { count };
        let done = index.lines().is_some();
        let mut rows: Vec<Row> = Vec::new();
        let mut at = Some(at);
        while let Some(cursor) = at.filter(|_| rows.len() < target) {
            let (mut row, next) = self.read_row(cursor)?;
            if !row.continuation && (done || row.bytes.start < index.scanned()) {
                row.line = number;
            }
            if next.is_some_and(|next| !next.continuation) {
                number = number.map(|n| n + 1);
            }
            rows.push(row);
            if from_byte.is_some_and(|byte| rows.len() > 1 && rows[1].bytes.start <= byte) {
                rows.remove(0);
            }
            at = next;
        }
        rows.truncate(count);
        Ok(rows)
    }

    /// The offset just after the first `\n` at or after `from`, `None` when there is none up to `until`. Raw bytes only.
    fn after_newline(&mut self, from: u64, until: u64) -> io::Result<Option<u64>> {
        let (bom, size, unit) = (bom_len(&self.format), self.block_size(), unit_len(&self.format));
        let mut pos = from;
        while pos < until {
            let relative = pos - bom;
            let (number, skip) = (relative / size, (relative % size) as usize);
            let block = self.block(number)?;
            if skip >= block.len() {
                return Ok(None);
            }
            let found = block[skip..].chunks_exact(unit).position(|bytes| is_ascii_unit(&self.format, bytes, b'\n'));
            if let Some(i) = found {
                let after = pos + ((i + 1) * unit) as u64;
                return Ok((after <= until).then_some(after));
            }
            pos = bom + number * size + block.len() as u64;
            if (block.len() as u64) < size {
                return Ok(None);
            }
        }
        Ok(None)
    }

    /// The number of the line that starts at `start`: the entry's line plus the `\n` units between, counted from the
    /// last counted start when that lies between.
    fn line_number(&mut self, index: &LineIndex, start: u64) -> io::Result<u64> {
        let (entry, entry_line) = index.start_before(start);
        let (from, line) = match self.counted {
            Some((at, line)) if at >= entry && at <= start => (at, line),
            _ => (entry, entry_line),
        };
        let number = line + self.count_newlines(from, start)?;
        self.counted = Some((start, number));
        Ok(number)
    }

    /// How many `\n` units lie in `from..to`; raw bytes, nothing decoded.
    fn count_newlines(&mut self, from: u64, to: u64) -> io::Result<u64> {
        let (bom, size, unit) = (bom_len(&self.format), self.block_size(), unit_len(&self.format));
        let mut pos = from;
        let mut count = 0;
        while pos < to {
            let relative = pos - bom;
            let (number, skip) = (relative / size, (relative % size) as usize);
            let block = self.block(number)?;
            let end = block.len().min(skip + (to - pos) as usize);
            if skip >= end {
                break;
            }
            count +=
                block[skip..end].chunks_exact(unit).filter(|bytes| is_ascii_unit(&self.format, bytes, b'\n')).count()
                    as u64;
            pos += (end - skip) as u64;
        }
        Ok(count)
    }

    /// Decodes one row from `at`: a line, or `ROW_CHARS` characters of a longer one. The next cursor is `None` at the
    /// end of the file. `line` is left for the caller.
    fn read_row(&mut self, at: Place) -> io::Result<(Row, Option<Place>)> {
        self.read_row_to(at, ROW_CHARS)
    }

    /// The row from `at` cut after `limit` characters; the next cursor of a shorter cut than a row's means nothing.
    pub(crate) fn read_row_to(&mut self, at: Place, limit: usize) -> io::Result<(Row, Option<Place>)> {
        let unit = unit_len(&self.format);
        let mut pos = at.byte;
        let mut text = String::new();
        let mut chars = 0;
        let next = loop {
            let (window, len) = self.window(pos)?;
            if len == 0 {
                break None;
            }
            if len >= unit && is_ascii_unit(&self.format, &window, b'\n') {
                break Some(Place::line(pos + unit as u64));
            }
            if len >= 2 * unit
                && is_ascii_unit(&self.format, &window, b'\r')
                && is_ascii_unit(&self.format, &window[unit..], b'\n')
            {
                break Some(Place::line(pos + 2 * unit as u64));
            }
            if chars == limit {
                break Some(Place { byte: pos, continuation: true });
            }
            let (character, size) = decode(&self.format, &window[..len]);
            text.push(character);
            pos += size as u64;
            chars += 1;
        };
        Ok((Row { bytes: at.byte..pos, text, line: None, continuation: at.continuation }, next))
    }

    /// Up to 4 bytes from `pos` (fewer at the end of the file), joined across a block border.
    fn window(&mut self, pos: u64) -> io::Result<([u8; 4], usize)> {
        let size = self.block_size();
        let relative = pos - bom_len(&self.format);
        let (number, index) = (relative / size, (relative % size) as usize);
        let block = self.block(number)?;
        let mut window = [0; 4];
        let mut len = block.len().saturating_sub(index).min(4);
        window[..len].copy_from_slice(&block[index..index + len]);
        let mut following = number;
        let mut full = block.len() as u64 == size;
        while len < 4 && full {
            following += 1;
            let next = self.block(following)?;
            let more = next.len().min(4 - len);
            window[len..len + more].copy_from_slice(&next[..more]);
            len += more;
            full = next.len() as u64 == size;
        }
        Ok((window, len))
    }

    /// The start of the line holding the byte before `end`'s units: the first unit after the last `\n` that ends at
    /// or before `end`, searching down to block `floor` only.
    fn line_start(&mut self, end: u64, floor: u64) -> io::Result<Start> {
        let bom = bom_len(&self.format);
        if end <= bom {
            return Ok(Start::Found(bom));
        }
        let size = self.block_size();
        let unit = unit_len(&self.format);
        let mut number = self.block_of(end - 1);
        loop {
            let block = self.block(number)?;
            let base = bom + number * size;
            let limit = (end - base).min(block.len() as u64) as usize;
            let mut at = limit - limit % unit;
            while at >= unit {
                at -= unit;
                if is_ascii_unit(&self.format, &block[at..], b'\n') {
                    return Ok(Start::Found(base + (at + unit) as u64));
                }
            }
            if number == 0 {
                return Ok(Start::Found(bom));
            }
            if number <= floor {
                return Ok(Start::Cut(base + self.boundary_skip(&block) as u64));
            }
            number -= 1;
        }
    }

    /// How many bytes at the start of a block belong to a character begun in the block before.
    fn boundary_skip(&self, block: &[u8]) -> usize {
        match self.format.encoding {
            Encoding::Utf8 | Encoding::Utf8Bom => block.iter().take(3).take_while(|byte| *byte & 0xC0 == 0x80).count(),
            Encoding::Utf16Le | Encoding::Utf16Be => 0,
        }
    }

    fn block_size(&self) -> u64 {
        block_len(&self.format, self.block) as u64
    }

    /// The number of the block holding byte `pos` (at or after the BOM).
    fn block_of(&self, pos: u64) -> u64 {
        (pos - bom_len(&self.format)) / self.block_size()
    }

    /// Block `number`, from the cache or the source; the least recently used blocks leave when the bound is passed.
    fn block(&mut self, number: u64) -> io::Result<Arc<Vec<u8>>> {
        if let Some((last, data)) = &self.last
            && *last == number
        {
            return Ok(data.clone());
        }
        let data = match self.cache.iter().position(|(cached, _)| *cached == number) {
            Some(i) => {
                let entry = self.cache.remove(i);
                let data = entry.1.clone();
                self.cache.push(entry);
                data
            }
            None => {
                let data = Arc::new(self.read_block(number)?);
                self.keep(number, &data);
                data
            }
        };
        self.last = Some((number, data.clone()));
        Ok(data)
    }

    fn read_block(&mut self, number: u64) -> io::Result<Vec<u8>> {
        let size = self.block_size();
        let start = bom_len(&self.format) + number * size;
        let len = self.source.len()?;
        let mut data = vec![0; len.saturating_sub(start).min(size) as usize];
        let read = read_full(&mut self.source, start, &mut data)?;
        data.truncate(read);
        Ok(data)
    }

    fn keep(&mut self, number: u64, data: &Arc<Vec<u8>>) {
        if data.len() > self.cache_bound {
            return;
        }
        while self.cached + data.len() > self.cache_bound {
            let (_, evicted) = self.cache.remove(0);
            self.cached -= evicted.len();
        }
        self.cached += data.len();
        self.cache.push((number, data.clone()));
    }
}

/// The character at the start of `bytes` and its size in bytes; invalid bytes are one U+FFFD (as the standard
/// lossy decoders count them).
pub(super) fn decode(format: &TextFormat, bytes: &[u8]) -> (char, usize) {
    match format.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => decode_utf8(bytes),
        Encoding::Utf16Le => decode_utf16(bytes, u16::from_le_bytes),
        Encoding::Utf16Be => decode_utf16(bytes, u16::from_be_bytes),
    }
}

fn decode_utf8(bytes: &[u8]) -> (char, usize) {
    let (valid, invalid) = match std::str::from_utf8(bytes) {
        Ok(text) => (text, 0),
        Err(error) => {
            let valid = std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default();
            (valid, error.error_len().unwrap_or(bytes.len() - error.valid_up_to()))
        }
    };
    match valid.chars().next() {
        Some(character) => (character, character.len_utf8()),
        None => (char::REPLACEMENT_CHARACTER, invalid.max(1)),
    }
}

fn decode_utf16(bytes: &[u8], word: fn([u8; 2]) -> u16) -> (char, usize) {
    let units = |i: usize| bytes.get(2 * i..2 * i + 2).map(|pair| word([pair[0], pair[1]]));
    let Some(first) = units(0) else {
        return (char::REPLACEMENT_CHARACTER, bytes.len());
    };
    match char::decode_utf16([first].into_iter().chain(units(1))).next() {
        Some(Ok(character)) => (character, 2 * character.len_utf16()),
        _ => (char::REPLACEMENT_CHARACTER, 2),
    }
}

#[cfg(test)]
#[path = "reader_tests.rs"]
mod reader_tests;
