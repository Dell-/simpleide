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

/// The record of one window.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    let mut options = File::options();
    options.read(true);
    os::unfollowed(&mut options)?;
    let file = options.open(dir.join(name))?;
    // `read_open` bounds the size.
    if !file.metadata()?.is_file() {
        return Err(refused());
    }
    let record = read_open(file)?;
    // Bytes, not `Path` equality, which takes `a/` for `a`.
    if record.folder.as_deref().map(os::path_to_bytes) != Some(os::path_to_bytes(folder)) {
        return Err(refused());
    }
    Ok(record)
}

/// Whether `pid` is still the process that started at `start`; "cannot tell" is `true`.
pub fn same_process(pid: u32, start: u64) -> bool {
    os::same_process(pid, start) != Sameness::Gone
}

pub fn process_start(pid: u32) -> io::Result<u64> {
    os::process_start(pid)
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

/// The records of `dir`, and the temporary files a write left, whose process is gone. A process that cannot be told
/// about is not gone; a folder and any other name are skipped.
pub fn list_gone(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut gone = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let record_name = name.to_str().map(|name| name.strip_suffix(".tmp").unwrap_or(name));
        let Some((pid, start)) = record_name.and_then(parse_file_name) else { continue };
        if entry.file_type()?.is_file() && !same_process(pid, start) {
            gone.push(entry.path());
        }
    }
    Ok(gone)
}

/// Move `record` into `claimed-<pid>/` beside it. The rename is atomic: of two windows exactly one finds the file.
pub fn claim(record: &Path, pid: u32) -> io::Result<Option<PathBuf>> {
    let (Some(dir), Some(name)) = (record.parent(), record.file_name()) else {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    };
    let claimed = dir.join(format!("claimed-{pid}"));
    os::ensure_private_dir(&claimed)?;
    let target = claimed.join(name);
    match fs::rename(record, &target) {
        Ok(()) => Ok(Some(target)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod record_tests;
