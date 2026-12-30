//! The window record: the head holds the record's own keys, the layout's body is the last block.
//! The folders are arguments; nothing here reads the environment.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// A record larger than this is refused unread.
pub(crate) const MAX_RECORD_BYTES: usize = 8 << 20;
/// More head lines than this make the record unreadable.
pub(crate) const MAX_HEAD_ENTRIES: usize = 4096;

use crate::keyvalue::{self, Line};
use crate::os::{self, Sameness};
use crate::private_file;
use crate::window_layout::{self, Form, WindowLayout};

mod left;
mod put_back;
pub use crate::os::Ended;
pub use left::{Left, Unseen, claim_left, held, left, search, settled, sweep, unseen};
pub use put_back::{Back, put_back_left};

/// One line of the head after `format` and `folder`, in the order it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// `state.<component> = <text>`.
    State { component: String, value: Vec<u8> },
    /// `process = <component> <pid> <start time>`.
    Process { component: String, pid: u32, start: u64 },
    /// A key of a newer build, kept in place.
    Unknown { key: String, value: Vec<u8> },
}

/// The key that numbers the hand-over a record was written for; a working window's own record has none.
pub const HAND_OVER: &str = "hand-over";

/// The record of one window.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WindowRecord {
    pub folder: Option<PathBuf>,
    pub head: Vec<Entry>,
    pub layout: Option<WindowLayout>,
}

/// A record that cannot be read or written.
#[derive(Debug)]
pub enum RecordError {
    Io(io::Error),
    /// Not a record of format 1 (or too big, or not the one asked for by name); `line` is 1-based, 0 when it is not
    /// about one line.
    Unreadable { line: usize },
}

impl From<RecordError> for io::Error {
    fn from(error: RecordError) -> Self {
        match error {
            RecordError::Io(error) => error,
            RecordError::Unreadable { .. } => io::ErrorKind::InvalidData.into(),
        }
    }
}

impl From<io::Error> for RecordError {
    fn from(error: io::Error) -> Self {
        RecordError::Io(error)
    }
}

/// A record file is named `<pid>-<start time>`.
fn file_name(pid: u32, start: u64) -> String {
    format!("{pid}-{start}")
}

fn parse_file_name(name: &str) -> Option<(u32, u64)> {
    let (pid, start) = name.split_once('-')?;
    Some((pid.parse().ok()?, start.parse().ok()?))
}

/// This process's start time for the record's name; `None` where the system cannot give it.
pub fn own_start_time() -> Option<u64> {
    os::process_start(std::process::id()).ok()
}

/// Read the record `name` (`<pid>-<start>`) of `dir`, if it is a record of the opened folder `folder`. The name comes
/// from outside: only the exact name a record is written under, a regular file and not a link to one.
pub fn read_named(dir: &Path, name: &str, folder: &Path) -> Result<WindowRecord, RecordError> {
    let refused = || RecordError::Unreadable { line: 0 };
    // Written back from the numbers: no sign, no leading zero, no separator.
    if parse_file_name(name).is_none_or(|(pid, start)| file_name(pid, start) != name) {
        return Err(refused());
    }
    let record = read_unfollowed(&dir.join(name))?;
    // Bytes, not `Path` equality, which takes `a/` for `a`.
    if record.folder.as_deref().map(os::path_to_bytes) != Some(os::path_to_bytes(folder)) {
        return Err(refused());
    }
    Ok(record)
}

/// A regular file and not a link to one, read without waiting for a pipe's writer.
fn read_unfollowed(path: &Path) -> Result<WindowRecord, RecordError> {
    let mut options = File::options();
    options.read(true);
    os::unfollowed(&mut options)?;
    let file = options.open(path)?;
    // `read_open` bounds the size.
    if !file.metadata()?.is_file() {
        return Err(RecordError::Unreadable { line: 0 });
    }
    read_open(file)
}

/// Whether `pid` is still the process that started at `start`; "cannot tell" is `true`.
pub fn same_process(pid: u32, start: u64) -> bool {
    os::same_process(pid, start) != Sameness::Gone
}

pub fn process_start(pid: u32) -> io::Result<u64> {
    os::process_start(pid)
}

/// The pid and start time of the window that wrote the record at `path`.
pub fn writer_of(path: &Path) -> Option<(u32, u64)> {
    path.file_name().and_then(|name| name.to_str()).and_then(parse_file_name)
}

/// Whether the window that wrote the record at `path` is gone; "cannot tell" is `false`.
pub fn writer_gone(path: &Path) -> bool {
    writer_of(path).is_some_and(|(pid, start)| !same_process(pid, start))
}

/// Signal the process `pid` to end, if it is still the one that started at `start`.
pub fn end_process(pid: u32, start: u64) -> io::Result<Ended> {
    os::end_process(pid, start, os::same_process)
}

/// Read a record. A file that is not a record of format 1, or is too big, is `Unreadable` and stays where it is.
pub fn read(path: &Path) -> Result<WindowRecord, RecordError> {
    read_open(File::open(path)?)
}

fn read_open(file: File) -> Result<WindowRecord, RecordError> {
    let mut bytes = Vec::new();
    file.take(MAX_RECORD_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(RecordError::Unreadable { line: 0 });
    }
    let lines = keyvalue::decode(&bytes).map_err(|unreadable| RecordError::Unreadable { line: unreadable.line })?;
    // The layout's body, where there is one, starts at its `window` line; everything before is the head.
    let body_at = lines.iter().position(|line| matches!(line, Line::Pair { key, .. } if key == "window"));
    let (head, body) = lines.split_at(body_at.unwrap_or(lines.len()));
    let layout = body_at
        .map(|at| {
            window_layout::decode_body(body, Form::Record)
                .map_err(|error| RecordError::Unreadable { line: at + error.line })
        })
        .transpose()?;
    let (folder, head) = read_head(head)?;
    Ok(WindowRecord { folder, head, layout })
}

fn read_head(lines: &[Line]) -> Result<(Option<PathBuf>, Vec<Entry>), RecordError> {
    if lines.len() > MAX_HEAD_ENTRIES {
        return Err(RecordError::Unreadable { line: MAX_HEAD_ENTRIES + 1 });
    }
    let mut format_seen = false;
    let mut folder = None;
    let mut entries = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Line::Pair { key, value } = line else { continue };
        match key.as_str() {
            "format" if !format_seen && value == b"1" => format_seen = true,
            "format" => return Err(RecordError::Unreadable { line: index + 1 }),
            "folder" if folder.is_none() => folder = Some(os::path_from_bytes(value.clone())),
            "process" => entries.push(parse_process(value).unwrap_or_else(|| unknown(key, value))),
            _ => match key.strip_prefix("state.") {
                Some(component) => entries.push(Entry::State { component: component.to_string(), value: value.clone() }),
                None => entries.push(unknown(key, value)),
            },
        }
    }
    if !format_seen {
        return Err(RecordError::Unreadable { line: 0 });
    }
    Ok((folder, entries))
}

fn unknown(key: &str, value: &[u8]) -> Entry {
    Entry::Unknown { key: key.to_string(), value: value.to_vec() }
}

/// `<component> <pid> <start time>`; the component id has no spaces.
fn parse_process(value: &[u8]) -> Option<Entry> {
    let text = std::str::from_utf8(value).ok()?;
    let mut parts = text.rsplitn(3, ' ');
    let start = parts.next()?.parse().ok()?;
    let pid = parts.next()?.parse().ok()?;
    let component = parts.next()?;
    Some(Entry::Process { component: component.to_string(), pid, start })
}

/// Write the record as `dir/<pid>-<start>` through a temporary file and a rename; a failure leaves the old file.
pub fn write(dir: &Path, pid: u32, start: u64, record: &WindowRecord) -> Result<PathBuf, RecordError> {
    os::ensure_private_dir(dir)?;
    let path = dir.join(file_name(pid, start));
    let temporary = dir.join(format!("{}.tmp", file_name(pid, start)));
    let mut file = private_file::create_new(&temporary)?;
    let result = file.write_all(&encode(record)).and_then(|()| file.sync_all()).and_then(|()| fs::rename(&temporary, &path));
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(path)
}

fn encode(record: &WindowRecord) -> Vec<u8> {
    let pair = |key: &str, value: Vec<u8>| Line::Pair { key: key.to_string(), value };
    let mut lines = vec![pair("format", b"1".to_vec())];
    if let Some(folder) = &record.folder {
        lines.push(pair("folder", os::path_to_bytes(folder)));
    }
    for entry in &record.head {
        lines.push(match entry {
            Entry::State { component, value } => pair(&format!("state.{component}"), value.clone()),
            Entry::Process { component, pid, start } => pair("process", format!("{component} {pid} {start}").into_bytes()),
            Entry::Unknown { key, value } => pair(key, value.clone()),
        });
    }
    if let Some(layout) = &record.layout {
        lines.extend(window_layout::encode_body(layout, Form::Record));
    }
    keyvalue::encode(&lines)
}

/// Remove a record its window no longer needs. `NotFound`: another process removed it.
pub fn remove(record: &Path) -> io::Result<()> {
    fs::remove_file(record)
}

/// A claimer's folder is named `claimed-<pid>-<start time>`.
const CLAIMED: &str = "claimed-";

fn parse_claim_name(name: &str) -> Option<(u32, u64)> {
    parse_file_name(name.strip_prefix(CLAIMED)?)
}

/// The records folder of `file`, which lies in it or in a claimer's folder of it.
fn records_dir(file: &Path) -> Option<&Path> {
    let dir = file.parent()?;
    match dir.file_name().and_then(|name| name.to_str()).and_then(parse_claim_name) {
        Some(_) => dir.parent(),
        None => Some(dir),
    }
}

/// Move `record` into the folder of the claimer `pid`, started at `start`. The rename is atomic: of two windows exactly
/// one finds the file. A claimer that has a file of this name already keeps it: `AlreadyExists`.
pub fn claim(record: &Path, pid: u32, start: u64) -> io::Result<Option<PathBuf>> {
    let (Some(dir), Some(name)) = (records_dir(record), record.file_name()) else {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    };
    let folder = dir.join(format!("{CLAIMED}{}", file_name(pid, start)));
    os::ensure_private_dir(&folder)?;
    let claimed = folder.join(name);
    // Only the claimer writes into its folder, so nothing comes between this look and the rename. A link instead of a
    // rename would let two claimers win.
    if claimed.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    match fs::rename(record, &claimed) {
        Ok(()) => Ok(Some(claimed)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Claim the record at `path` only while it is still what `read` says. It is compared before the move, so that a record
/// its writer has written again is not moved at all, and after it, which decides.
pub fn claim_read(path: &Path, read: &WindowRecord, pid: u32, start: u64) -> Result<Option<PathBuf>, RecordError> {
    match read_unfollowed(path) {
        Ok(record) if record == *read => {}
        Ok(_) => return Ok(None),
        Err(RecordError::Io(error)) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let Some(claimed) = claim(path, pid, start)? else { return Ok(None) };
    keep_if_same(claimed, read)
}

/// A claimed file that is not what `read` says goes back; where its writer has a newer one, it is removed.
fn keep_if_same(claimed: PathBuf, read: &WindowRecord) -> Result<Option<PathBuf>, RecordError> {
    let found = read_unfollowed(&claimed);
    if found.as_ref().is_ok_and(|record| record == read) {
        return Ok(Some(claimed));
    }
    match put_back(&claimed) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => remove(&claimed)?,
        moved => drop(moved?),
    }
    found.map(|_| None)
}

/// Move a claimed file back among the records, under its own name; `None` where it is gone. A name that is taken keeps
/// its file: `AlreadyExists`.
pub fn put_back(claimed: &Path) -> io::Result<Option<PathBuf>> {
    let (Some(dir), Some(name)) = (records_dir(claimed), claimed.file_name()) else {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    };
    put_back_as(claimed, dir.join(name))
}

fn put_back_as(claimed: &Path, path: PathBuf) -> io::Result<Option<PathBuf>> {
    // A rename would write over the file.
    match fs::hard_link(claimed, &path) {
        Ok(()) => remove(claimed).map(|()| Some(path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Takes a file that `put_back_as` moved into the claimer's folder again, under the name it had there.
fn take_back(path: &Path, claimed: &Path) -> io::Result<()> {
    fs::rename(path, claimed)
}

/// Writes `record` over the claimed file of the writer `pid`. The time of its last write stays: it tells the newer of
/// two files.
fn rewrite(claimed: &Path, pid: u32, start: u64, record: &WindowRecord) -> io::Result<()> {
    let Some(folder) = claimed.parent() else { return Err(io::ErrorKind::InvalidInput.into()) };
    let written = fs::metadata(claimed)?.modified()?;
    write(folder, pid, start, record)?;
    File::options().write(true).open(claimed)?.set_modified(written)
}

#[cfg(test)]
mod end_tests;
#[cfg(test)]
mod left_tests;
#[cfg(test)]
mod record_tests;
