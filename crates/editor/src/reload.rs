//! What a reload of an open file needs. The functions block or scan a whole text; the caller runs
//! them on a background executor.

use std::fs::{self, Metadata};
use std::io;
use std::ops::Range;
use std::path::Path;

use crate::compare::line_runs;
use crate::disk::{RACY, Seen, Stamp};
use crate::file::{self, OpenError, OpenReason, Opened, TextFormat};

/// The most text, removed plus inserted bytes, that undo keeps of the reloads of one file.
pub const UNDO_LIMIT: usize = 64 * 1024 * 1024;

/// The part of the shown text to replace and the part of the disk's text that replaces it, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub text: Range<usize>,
}

/// What is at the path of an open file now.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Gone,
    /// The stamp says it is the version `seen`, so it was not read.
    Unchanged,
    /// Read again; its `seen.hash` tells whether the bytes differ.
    Read { text: String, format: TextFormat, seen: Seen },
    /// Something is there that the editor cannot show: no permission, not a text, too large.
    Unreadable,
}

/// What the path of an open file leads to: the one meaning of "gone" for the look at the disk and for the save.
#[derive(Debug)]
pub enum Place {
    File(Metadata),
    /// Nothing, or something that is not a file.
    Gone,
    /// The system does not say (no permission on a folder above).
    Unknown,
}

pub fn place(path: &Path) -> Place {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Place::File(meta),
        Ok(_) => Place::Gone,
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Place::Gone,
        Err(_) => Place::Unknown,
    }
}

/// Looks at `path` for a tab that holds the version `seen`.
pub fn look(path: &Path, seen: &Seen) -> Found {
    let meta = match place(path) {
        Place::File(meta) => meta,
        Place::Gone => return Found::Gone,
        Place::Unknown => return Found::Unreadable,
    };
    let racy = seen.read_at.duration_since(seen.stamp.modified).map_or(true, |before| before <= RACY);
    if !racy && Stamp::of(&meta).is_ok_and(|now| now == seen.stamp) {
        return Found::Unchanged;
    }
    match file::open(path) {
        Ok(Opened::Text { text, format, seen }) => Found::Read { text, format, seen },
        Err(OpenError { reason: OpenReason::Gone, .. }) => Found::Gone,
        _ => Found::Unreadable,
    }
}

/// The one change that turns `shown` into `disk`: what is left after the longest common start and end, cut between
/// characters and never inside a `\r\n`. None when they are equal.
pub fn changed_span(shown: &str, disk: &str) -> Option<Span> {
    if shown == disk {
        return None;
    }
    let (old, new) = (shown.as_bytes(), disk.as_bytes());
    let splits_pair = |text: &[u8], at: usize| at > 0 && text.get(at - 1) == Some(&b'\r') && text.get(at) == Some(&b'\n');
    let mut start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    while !shown.is_char_boundary(start) || splits_pair(old, start) || splits_pair(new, start) {
        start -= 1;
    }
    let most = old.len().min(new.len()) - start;
    let mut end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    while !shown.is_char_boundary(old.len() - end)
        || splits_pair(old, old.len() - end)
        || splits_pair(new, new.len() - end)
    {
        end -= 1;
    }
    Some(Span { range: start..old.len() - end, text: start..new.len() - end })
}

/// The one change of a reload, and where the places of the shown text are after it.
#[derive(Debug, Clone)]
pub struct Moves {
    pub span: Span,
    /// Where the whole lines that the span touches begin, in either text.
    start: usize,
    old: Lines,
    new: Lines,
    /// The match of those lines: what the span covers may hold lines that did not change.
    runs: Vec<(Range<usize>, Range<usize>)>,
    /// The end of the shown text, when the change only appends there.
    appended_at: Option<usize>,
}

#[derive(Debug, Clone)]
struct Lines {
    text: String,
    starts: Vec<usize>,
}

impl Lines {
    fn new(text: &str) -> Self {
        let starts = text.split_inclusive('\n').scan(0, |at, line| {
            let start = *at;
            *at += line.len();
            Some(start)
        });
        Self { text: text.to_string(), starts: starts.collect() }
    }

    /// The lines without their ends: a last line that gets a newline is the same line.
    fn split(&self) -> Vec<&str> {
        self.text.lines().collect()
    }
}

impl Moves {
    /// The offset in the disk's text of the place at `offset` of the shown text: on its line wherever that line went,
    /// in its column of characters; a place in a changed line goes to the line that stands there now.
    pub fn follow(&self, offset: usize) -> usize {
        // The end of a text that grows, a log's, is no text to stay on: the place does not run away with it.
        if offset < self.start || self.appended_at == Some(offset) {
            return offset;
        }
        let (old_end, new_end) = (self.start + self.old.text.len(), self.start + self.new.text.len());
        // The end of a last line without a newline is a place on that line.
        let on_last_line = offset == old_end && !self.old.text.is_empty() && !self.old.text.ends_with('\n');
        if offset >= old_end && !on_last_line {
            return offset - old_end + new_end;
        }
        let at = offset - self.start;
        let line = self.old.starts.partition_point(|&start| start <= at) - 1;
        let column = self.old.text[self.old.starts[line]..at].chars().count();
        let new_line = self.runs.iter().find(|(old, _)| old.contains(&line)).map_or(0, |(old, new)| {
            new.start + (line - old.start).min(new.len().saturating_sub(1))
        });
        let Some(&start) = self.new.starts.get(new_line) else { return new_end };
        let end = self.new.starts.get(new_line + 1).copied().unwrap_or(self.new.text.len());
        let text = &self.new.text[start..end];
        let text = text.strip_suffix('\n').unwrap_or(text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        self.start + start + text.char_indices().nth(column).map_or(text.len(), |(byte, _)| byte)
    }
}

/// None when the texts are equal. Matches the changed lines; run it on a background executor.
pub fn moves(shown: &str, disk: &str) -> Option<Moves> {
    let span = changed_span(shown, disk)?;
    let start = shown[..span.range.start].rfind('\n').map_or(0, |newline| newline + 1);
    let end = shown[span.range.end..].find('\n').map_or(shown.len(), |newline| span.range.end + newline + 1);
    // What follows the span is in both texts.
    let disk_end = end - span.range.end + span.text.end;
    let (old, new) = (Lines::new(&shown[start..end]), Lines::new(&disk[start..disk_end]));
    let runs = line_runs(&old.split(), &new.split());
    let appended_at = (span.range.start == shown.len()).then_some(shown.len());
    Some(Moves { span, start, old, new, runs, appended_at })
}
