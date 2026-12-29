//! The record of one project: which versions of its files were written, accepted or refused here.

use super::key::Signature;
use super::{from_hex, lock, to_hex};
use crate::os;
use crate::places::Places;
use crate::private_file::{file_in, write_file};
use crate::side::{CONCERNS, SideError, write_error};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Over this many lines of one first word, the newest `KEPT_LINES` of it stay.
const MAX_LINES: usize = 50_000;
const KEPT_LINES: usize = 25_000;
/// The first word of a line about a file that the app does not read.
const OTHER: &str = "*";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    /// Written or accepted here.
    Signed(Signature),
    Refused(Signature),
    /// The file was deleted, and that was told.
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Line {
    /// `None` for every file that the app does not read.
    pub(super) concern: Option<&'static str>,
    pub(super) mark: Mark,
}

pub(super) struct Record(Vec<Line>);

impl Record {
    /// `None`: the project has no record.
    pub(super) fn of(places: &Places, project: &Path) -> Result<Option<Record>, SideError> {
        Record::at(&file(places, project))
    }

    fn at(path: &Path) -> Result<Option<Record>, SideError> {
        count_read();
        let Some(text) = text(path)? else { return Ok(None) };
        let lines = text.split(|byte| *byte == b'\n').filter_map(parse);
        Ok(Some(Record(lines.collect())))
    }

    /// The last mark about this version.
    pub(super) fn version(&self, concern: Option<&str>, signature: Signature) -> Option<Mark> {
        let about = |mark: Mark| match mark {
            Mark::Signed(of) | Mark::Refused(of) => of == signature,
            Mark::Gone => false,
        };
        self.0.iter().rev().find(|line| line.concern == concern && about(line.mark)).map(|line| line.mark)
    }

    /// The mark of the concern's last line: what last stood there.
    pub(super) fn last(&self, concern: &str) -> Option<Mark> {
        self.0.iter().rev().find(|line| line.concern == Some(concern)).map(|line| line.mark)
    }
}

pub(super) fn file(places: &Places, project: &Path) -> PathBuf {
    file_in(&records(places), project)
}

fn records(places: &Places) -> PathBuf {
    places.state().join("signed")
}

/// Appends under the lock and syncs; it makes the record even with no line.
pub(super) fn append(places: &Places, project: &Path, lines: &[Line]) -> Result<(), SideError> {
    let folder = records(places);
    os::ensure_private_dir(&folder).map_err(|error| write_error(&folder, &error))?;
    let _lock = lock(places)?;
    let path = file(places, project);
    let mut record = text(&path)?.unwrap_or_default();
    // A line that was cut off must not take the next one with it.
    if record.last().is_some_and(|byte| *byte != b'\n') {
        record.push(b'\n');
    }
    for line in lines {
        record.extend(encode(line).into_bytes());
    }
    // Replaced by a rename, so that a reader without the lock never sees half a record.
    write_file(&path, newest(record)).map_err(|error| write_error(&path, &error))
}

pub(super) fn others(places: &Places, project: &Path) -> Result<Vec<Record>, SideError> {
    let folder = records(places);
    let failed = |error: io::Error| SideError::Read { path: folder.clone(), kind: error.kind() };
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let own = file(places, project);
    let mut others = Vec::new();
    for entry in entries {
        let path = entry.map_err(failed)?.path();
        // A name with a dot is a temporary file.
        if path == own || path.extension().is_some() {
            continue;
        }
        // One that cannot be read vouches for nothing.
        if let Ok(Some(record)) = Record::at(&path) {
            others.push(record);
        }
    }
    Ok(others)
}

/// Whether the record of another project names this version as signed.
pub(super) fn signed_elsewhere(
    places: &Places,
    project: &Path,
    concern: Option<&str>,
    signature: Signature,
) -> Result<bool, SideError> {
    Ok(signed_in(&others(places, project)?, concern, signature))
}

pub(super) fn signed_in(records: &[Record], concern: Option<&str>, signature: Signature) -> bool {
    records.iter().any(|record| record.version(concern, signature) == Some(Mark::Signed(signature)))
}

/// `Ok(None)`: no file.
fn text(path: &Path) -> Result<Option<Vec<u8>>, SideError> {
    match fs::read(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SideError::Read { path: path.to_path_buf(), kind: error.kind() }),
    }
}

fn encode(line: &Line) -> String {
    let word = line.concern.unwrap_or(OTHER);
    match line.mark {
        Mark::Signed(signature) => format!("{word} + {}\n", to_hex(&signature.0)),
        Mark::Refused(signature) => format!("{word} - {}\n", to_hex(&signature.0)),
        Mark::Gone => format!("{word} x\n"),
    }
}

/// `None` for a line that is none.
fn parse(line: &[u8]) -> Option<Line> {
    let mut parts = std::str::from_utf8(line).ok()?.split(' ');
    let concern = match parts.next()? {
        OTHER => None,
        word => Some(*CONCERNS.iter().find(|concern| **concern == word)?),
    };
    let signature = |hex: &str| from_hex(hex.as_bytes()).map(Signature);
    let mark = match (parts.next()?, parts.next()) {
        ("+", Some(hex)) => Mark::Signed(signature(hex)?),
        ("-", Some(hex)) => Mark::Refused(signature(hex)?),
        ("x", None) => Mark::Gone,
        _ => return None,
    };
    parts.next().is_none().then_some(Line { concern, mark })
}

/// The record without the oldest lines of a first word that has too many of them.
fn newest(record: Vec<u8>) -> Vec<u8> {
    fn word(line: &[u8]) -> &[u8] {
        line.split(|byte| *byte == b' ').next().unwrap_or_default()
    }
    let lines = || record.split_inclusive(|byte| *byte == b'\n');
    let mut lines_of: HashMap<&[u8], usize> = HashMap::new();
    for line in lines() {
        *lines_of.entry(word(line)).or_default() += 1;
    }
    if lines_of.values().all(|&count| count <= MAX_LINES) {
        return record;
    }
    let mut to_drop: HashMap<&[u8], usize> = lines_of
        .into_iter()
        .filter(|&(_, count)| count > MAX_LINES)
        .map(|(word, count)| (word, count - KEPT_LINES))
        .collect();
    let kept = lines().filter(|line| match to_drop.get_mut(word(line)) {
        Some(left) if *left > 0 => {
            *left -= 1;
            false
        }
        _ => true,
    });
    kept.flatten().copied().collect()
}

#[cfg(not(test))]
fn count_read() {}
#[cfg(test)]
pub(super) use counted::reads;
#[cfg(test)]
use counted::count_read;
#[cfg(test)]
mod counted {
    thread_local!(static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

    pub(super) fn count_read() {
        READS.set(READS.get() + 1);
    }

    pub(in crate::signed) fn reads() -> usize {
        READS.get()
    }
}
