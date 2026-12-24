//! The line index: a scan in blocks that keeps the byte offset of every `step`-th line.

use crate::disk::{self, Stamp};
use crate::file::{self, TextFormat};
use crate::large::{LargeError, ROW_CHARS, Source, block_len, bom_len, is_ascii_unit, read_full, unit_len};

/// The answer of one scanned block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scan {
    /// More of the file is left.
    More,
    /// The whole file is scanned; `lines()` is known.
    Done,
}

/// What `refresh` did with the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// The file is the version the index was built for.
    Kept,
    /// The file only grew (same identity, longer, the first block's hash equal): the index is kept and the scan
    /// goes on from where it ended; `lines()` is `None` until `scan_block` says `Done` again.
    Extended,
    /// The file shrank, was replaced or changed in its first block: the index is empty again, `scanned()` is 0.
    Rebuilt,
}

/// The first block read, as it was: its length and hash tell whether a changed file still starts the same.
#[derive(Clone, Copy)]
struct Head {
    len: usize,
    hash: u64,
}

pub struct LineIndex {
    format: TextFormat,
    block: usize,
    step: u64,
    stamp: Stamp,
    /// The first unscanned byte; 0 before the first block.
    scanned: u64,
    newlines: u64,
    done: bool,
    head: Option<Head>,
    /// The start offsets of lines 0, `step`, 2 * `step`, ...
    entries: Vec<u64>,
    /// Where the line being scanned began.
    line_start: u64,
    /// (start, number) of every line longer than one block, in file order: a cut row's line number comes from here
    /// without a read. Not counted in `index_entries()`.
    long_lines: Vec<(u64, u64)>,
    /// (start, number) of each line that starts more than a block after the one kept here before it, so that a walk
    /// from a kept start to any other line start reads about a block at most, however long the lines before are. Not
    /// counted in `index_entries()`.
    marks: Vec<(u64, u64)>,
    cut_lines: bool,
}

impl LineIndex {
    /// An empty index for a file of `format` with `stamp`, scanned in `block` bytes (UTF-16 blocks are aligned to 2
    /// bytes after the BOM whatever `block` is), keeping the offset of every `step`-th line (1,024 in the product).
    pub fn new(format: TextFormat, block: usize, step: u64, stamp: Stamp) -> LineIndex {
        let bom = bom_len(&format);
        let entries = vec![bom];
        let long_lines = Vec::new();
        LineIndex {
            format,
            block,
            step,
            stamp,
            scanned: 0,
            newlines: 0,
            done: false,
            head: None,
            entries,
            line_start: bom,
            long_lines,
            marks: Vec::new(),
            cut_lines: false,
        }
    }

    /// Scans the next block, one `read_at` at the first unscanned byte. On a read error the bytes scanned so far
    /// stay and the next call resumes from the same block. Calling it after `Done` answers `Done`.
    pub fn scan_block<S: Source>(&mut self, source: &mut S) -> Result<Scan, LargeError> {
        if self.done {
            return Ok(Scan::Done);
        }
        let bom = bom_len(&self.format);
        let start = self.scanned.max(bom);
        // A file that grew from an odd length left half a UTF-16 unit, which is read again.
        let start = start - (start - bom) % unit_len(&self.format) as u64;
        let len = source.len()?;
        let want = (len.saturating_sub(start)).min(block_len(&self.format, self.block) as u64) as usize;
        let mut data = vec![0; want];
        let read = read_full(source, start, &mut data)?;
        data.truncate(read);
        if self.head.is_none() && read > 0 {
            self.head = Some(Head { len: read, hash: disk::hash(&data) });
        }
        let unit = unit_len(&self.format);
        let block = block_len(&self.format, self.block);
        let row = (ROW_CHARS * unit) as u64;
        for (i, bytes) in data.chunks_exact(unit).enumerate() {
            if !is_ascii_unit(&self.format, bytes, b'\n') {
                continue;
            }
            let after = start + ((i + 1) * unit) as u64;
            let length = after - unit as u64 - self.line_start;
            if length > block as u64 {
                self.long_lines.push((self.line_start, self.newlines));
            }
            self.cut_lines |= length > row;
            self.line_start = after;
            self.newlines += 1;
            if after - self.marks.last().map_or(bom_len(&self.format), |mark| mark.0) > block as u64 {
                self.marks.push((after, self.newlines));
            }
            if self.newlines.is_multiple_of(self.step) {
                self.entries.push(after);
            }
        }
        self.scanned = start + read as u64;
        // The line being scanned, which may be the last and have no line break.
        self.cut_lines |= self.scanned - self.line_start > row;
        if read == 0 || self.scanned >= len {
            self.done = true;
            return Ok(Scan::Done);
        }
        Ok(Scan::More)
    }

    /// Whether a line of the scanned part may be shown as more than one row: the rows then outnumber the lines.
    /// Told by the bytes, so a line of many-byte characters counts before it is really cut.
    pub fn cut_lines(&self) -> bool {
        self.cut_lines
    }

    /// Whether the scan has found where line `line` (0-based) starts.
    pub(super) fn has_line(&self, line: u64) -> bool {
        line <= self.newlines
    }

    /// The last line start kept at or before line `line`, and its number.
    pub(super) fn start_before_line(&self, line: u64) -> (u64, u64) {
        let entry = (line / self.step).min(self.entries.len() as u64 - 1);
        self.later_of(entry, self.marks.partition_point(|mark| mark.1 <= line))
    }

    /// The last line start kept at or before byte `byte`, and its number.
    pub(super) fn start_before(&self, byte: u64) -> (u64, u64) {
        let entry = self.entries.partition_point(|entry| *entry <= byte).saturating_sub(1) as u64;
        self.later_of(entry, self.marks.partition_point(|mark| mark.0 <= byte))
    }

    fn later_of(&self, entry: u64, marks: usize) -> (u64, u64) {
        let entry = (self.entries[entry as usize], entry * self.step);
        self.marks[..marks].last().filter(|mark| mark.0 > entry.0).map_or(entry, |mark| *mark)
    }

    /// The bytes scanned from the start of the file (the BOM included).
    pub fn scanned(&self) -> u64 {
        self.scanned
    }

    /// The line count (`\n` count plus one, `file::line_count`) once the scan is done, else `None`.
    pub fn lines(&self) -> Option<u64> {
        self.done.then(|| file::line_count(self.newlines))
    }

    /// How many lines lie between two kept offsets.
    pub fn step(&self) -> u64 {
        self.step
    }

    /// How many offsets are kept: one per `step` lines, line 0 included (1,000,000 lines and a step of 1,024: 977).
    pub fn index_entries(&self) -> usize {
        self.entries.len()
    }

    /// The byte offset of the start of line `i * step` (line 0 starts after the BOM), if the scan has found it.
    pub fn entry(&self, i: usize) -> Option<u64> {
        self.entries.get(i).copied()
    }

    /// The number of the line holding `offset`, for an `offset` inside a line longer than one block (or the line
    /// being scanned) in the scanned part; the answer for an offset in a shorter line is meaningless.
    pub fn long_line_at(&self, offset: u64) -> Option<u64> {
        if offset >= self.scanned {
            return None;
        }
        if offset >= self.line_start {
            return Some(self.newlines);
        }
        let after = self.long_lines.partition_point(|(start, _)| *start <= offset);
        self.long_lines[..after].last().map(|(_, number)| *number)
    }

    /// The file's stamp is now `now`: decides kept / extended / rebuilt. May read the first block of
    /// `source` to compare its hash.
    pub fn refresh<S: Source>(&mut self, source: &mut S, now: Stamp) -> Result<Refresh, LargeError> {
        if now == self.stamp {
            return Ok(Refresh::Kept);
        }
        // The scan reads the live length, so it may have passed the length of the stamp.
        let grew = now.len > self.stamp.len && now.len >= self.scanned;
        if now.id == self.stamp.id && grew && self.head_unchanged(source)? {
            self.stamp = now;
            self.done = false;
            return Ok(Refresh::Extended);
        }
        *self = LineIndex::new(self.format, self.block, self.step, now);
        Ok(Refresh::Rebuilt)
    }

    /// Whether the file still starts with the bytes the first block had.
    fn head_unchanged<S: Source>(&self, source: &mut S) -> Result<bool, LargeError> {
        let Some(head) = self.head else {
            return Ok(false);
        };
        let mut data = vec![0; head.len];
        let read = read_full(source, bom_len(&self.format), &mut data)?;
        Ok(read == head.len && disk::hash(&data) == head.hash)
    }
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod index_tests;
