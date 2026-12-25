//! The recent list (format 1): the model, its file and the lock that several windows share.

use std::collections::HashSet;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::keyvalue::{self, Line};
use crate::notices::display_path;
use crate::os;
use crate::places::Places;
use crate::private_file::write_file;

/// The pause between two tries for the lock.
const LOCK_RETRY: Duration = Duration::from_millis(5);

/// The list never holds more entries than this.
pub const MAX_ENTRIES: usize = 50;

/// One project: its canonical path and when it was opened last (Unix seconds, UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub opened: u64,
}

/// What can go wrong with the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentError {
    /// The lock was not free before the deadline.
    Lock,
    /// The list could not be read.
    Read { path: PathBuf, kind: io::ErrorKind },
    /// The list is not format 1; `line` is 1-based, 0 when no line is to blame (missing `format`).
    Format { path: PathBuf, line: usize },
    /// The list, its lock or its temporary file could not be written.
    Write { path: PathBuf, kind: io::ErrorKind },
}

/// A change of the list; the only ways to change it (AR-20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Opened(PathBuf, u64),
    Removed(PathBuf),
}

/// The entries, most recent first, at most `MAX_ENTRIES`. Lines this build does not know are kept inside it:
/// `header` holds the lines before the first project, `kept[i]` the unknown lines of the group of `entries[i]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentList {
    header: Vec<Line>,
    entries: Vec<Entry>,
    kept: Vec<Kept>,
}

/// The unknown lines of one group, and how many of them stood before its `opened` line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Kept {
    before_opened: usize,
    lines: Vec<Line>,
}

impl Default for RecentList {
    fn default() -> Self {
        let comment = "# simple-ide: recently opened projects (state kept by the app)".to_string();
        let format = Line::Pair { key: "format".into(), value: b"1".to_vec() };
        RecentList { header: vec![Line::Comment(comment), format], entries: Vec::new(), kept: Vec::new() }
    }
}

impl RecentList {
    /// The entries, most recent first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// `path` goes to the top with time `at`; a listed path moves (and takes the new time); the oldest beyond 50 drops.
    pub fn opened(&mut self, path: &Path, at: u64) {
        let kept = match self.entries.iter().position(|entry| entry.path == path) {
            Some(index) => {
                self.entries.remove(index);
                self.kept.remove(index)
            }
            None => Kept::default(),
        };
        self.entries.insert(0, Entry { path: path.to_path_buf(), opened: at });
        self.kept.insert(0, kept);
        self.entries.truncate(MAX_ENTRIES);
        self.kept.truncate(MAX_ENTRIES);
    }

    /// Removes the entry of `path` and no other.
    pub fn removed(&mut self, path: &Path) {
        if let Some(index) = self.entries.iter().position(|entry| entry.path == path) {
            self.entries.remove(index);
            self.kept.remove(index);
        }
    }

    /// The entries whose folder name, `~` path (`notices::display_path` with `home`) or full path contains `text`,
    /// letter case ignored, in list order; empty text keeps all.
    pub fn filter(&self, text: &str, home: Option<&Path>) -> Vec<&Entry> {
        let needle = text.to_lowercase();
        let matches = |haystack: String| haystack.to_lowercase().contains(&needle);
        self.entries
            .iter()
            .filter(|entry| {
                let name = entry.path.file_name().map(|name| name.to_string_lossy().into_owned());
                name.is_some_and(&matches)
                    || matches(display_path(&entry.path, home))
                    || matches(entry.path.display().to_string())
            })
            .collect()
    }

    /// Reads format 1. Unknown lines stay where they were; the first thing wrong gives its 1-based line (0: none).
    fn parse(bytes: &[u8], file: &Path) -> Result<RecentList, RecentError> {
        let format_error = |line| RecentError::Format { path: file.to_path_buf(), line };
        let lines = keyvalue::decode(bytes).map_err(|unreadable| format_error(unreadable.line))?;
        let mut list = RecentList { header: Vec::new(), entries: Vec::new(), kept: Vec::new() };
        let mut format_seen = false;
        let mut opened_seen = false;
        for (index, line) in lines.into_iter().enumerate() {
            let number = index + 1;
            let in_group = !list.entries.is_empty();
            match &line {
                Line::Pair { key, value } if key == "project" => {
                    if value.is_empty() {
                        return Err(format_error(number));
                    }
                    list.entries.push(Entry { path: os::path_from_bytes(value.clone()), opened: 0 });
                    list.kept.push(Kept::default());
                    opened_seen = false;
                }
                Line::Pair { key, value } if key == "opened" && !opened_seen => {
                    let (Some(entry), Some(kept)) = (list.entries.last_mut(), list.kept.last_mut()) else {
                        return Err(format_error(number));
                    };
                    kept.before_opened = kept.lines.len();
                    let seconds = std::str::from_utf8(value).ok().and_then(|text| text.parse().ok());
                    entry.opened = seconds.ok_or_else(|| format_error(number))?;
                    opened_seen = true;
                }
                Line::Pair { key, value } if key == "format" && !in_group => {
                    if value != b"1" {
                        return Err(format_error(number));
                    }
                    format_seen = true;
                    list.header.push(line);
                }
                _ => match list.kept.last_mut() {
                    Some(kept) => kept.lines.push(line),
                    None => list.header.push(line),
                },
            }
        }
        if !format_seen {
            return Err(format_error(0));
        }
        list.keep_first_of_each_path();
        Ok(list)
    }

    /// A path written twice keeps its first (most recent) entry, with the lines that belong to it.
    fn keep_first_of_each_path(&mut self) {
        let mut seen = HashSet::new();
        let first: Vec<bool> = self.entries.iter().map(|entry| seen.insert(entry.path.clone())).collect();
        let mut flags = first.iter();
        self.entries.retain(|_| *flags.next().unwrap_or(&true));
        let mut flags = first.iter();
        self.kept.retain(|_| *flags.next().unwrap_or(&true));
    }

    fn encode(&self) -> Vec<u8> {
        let mut lines = self.header.clone();
        for (entry, kept) in self.entries.iter().zip(&self.kept) {
            let pair = |key: &str, value: Vec<u8>| Line::Pair { key: key.to_string(), value };
            lines.push(pair("project", os::path_to_bytes(&entry.path)));
            let (before, after) = kept.lines.split_at(kept.before_opened);
            lines.extend(before.iter().cloned());
            lines.push(pair("opened", entry.opened.to_string().into_bytes()));
            lines.extend(after.iter().cloned());
        }
        keyvalue::encode(&lines)
    }
}

/// Copies the list an older build kept in `old` to a `place` that has none yet; the old file stays.
pub fn adopt(place: &Places, old: &Places) -> io::Result<()> {
    let (file, old) = (list_file(place), list_file(old));
    if file.exists() || !old.exists() {
        return Ok(());
    }
    write_file(&file, &fs::read_to_string(old)?)
}

/// The list file of `place`: `<state>/recent-projects`.
pub fn list_file(place: &Places) -> PathBuf {
    place.state().join("recent-projects")
}

/// Reads the list without any lock. No file = an empty list and no error; an unreadable file = an empty list and
/// the error; the file is never touched.
pub fn load(file: &Path) -> (RecentList, Option<RecentError>) {
    match read(file) {
        Ok(Some(list)) => (list, None),
        Ok(None) => (RecentList::default(), None),
        Err(error) => (RecentList::default(), Some(error)),
    }
}

/// `Ok(None)`: no file.
fn read(file: &Path) -> Result<Option<RecentList>, RecentError> {
    match fs::read(file) {
        Ok(bytes) => RecentList::parse(&bytes, file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(RecentError::Read { path: file.to_path_buf(), kind: error.kind() }),
    }
}

/// Applies `op` under the lock and replaces the file atomically. `Ok(Some(kept))` is the full path of the kept copy
/// when an unreadable list was set aside first; `Ok(None)` otherwise. `deadline` bounds the wait for the lock.
pub fn update(place: &Places, op: Op, deadline: Instant) -> Result<Option<PathBuf>, RecentError> {
    let state = place.state();
    os::ensure_private_dir(state).map_err(|error| write_error(state, &error))?;
    let _lock = lock(place, deadline)?;
    let file = list_file(place);
    let (mut list, kept) = match read(&file) {
        Ok(found) => (found.unwrap_or_default(), None),
        Err(_) => (RecentList::default(), Some(move_aside(&file)?)),
    };
    match op {
        Op::Opened(path, at) => list.opened(&path, at),
        Op::Removed(path) => list.removed(&path),
    }
    write_atomically(&file, &list.encode())?;
    Ok(kept)
}

/// Under the lock, moves an unreadable list to `recent-projects.unreadable-<Unix seconds>` (never over an existing
/// name). `Ok(Some(kept))` = moved; `Ok(None)` = nothing set aside (no file, or it is readable).
pub fn set_aside(place: &Places, deadline: Instant) -> Result<Option<PathBuf>, RecentError> {
    let file = list_file(place);
    if !file.exists() {
        return Ok(None);
    }
    let _lock = lock(place, deadline)?;
    match read(&file) {
        Ok(_) => Ok(None),
        Err(_) => move_aside(&file).map(Some),
    }
}

fn write_error(path: &Path, error: &io::Error) -> RecentError {
    RecentError::Write { path: path.to_path_buf(), kind: error.kind() }
}

/// The exclusive lock on the sidecar file, held until the returned handle drops.
fn lock(place: &Places, deadline: Instant) -> Result<File, RecentError> {
    let path = place.state().join("recent-projects.lock");
    let file = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| write_error(&path, &error))?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => thread::sleep(LOCK_RETRY),
            Err(TryLockError::WouldBlock) => return Err(RecentError::Lock),
            Err(TryLockError::Error(error)) => return Err(write_error(&path, &error)),
        }
    }
}

/// Renames the unreadable `file` to a name that is free; returns that name.
fn move_aside(file: &Path) -> Result<PathBuf, RecentError> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let base = format!("recent-projects.unreadable-{seconds}");
    let mut kept = file.with_file_name(&base);
    for copy in 2.. {
        if fs::symlink_metadata(&kept).is_err() {
            break;
        }
        kept = file.with_file_name(format!("{base}-{copy}"));
    }
    fs::rename(file, &kept).map_err(|error| write_error(file, &error))?;
    Ok(kept)
}

/// A temporary file in the same folder, `sync_all`, then a rename: a reader never sees half a list.
fn write_atomically(file: &Path, bytes: &[u8]) -> Result<(), RecentError> {
    let temporary = file.with_extension("tmp");
    let written = fs::write(&temporary, bytes)
        .and_then(|()| File::open(&temporary)?.sync_all())
        .and_then(|()| fs::rename(&temporary, file));
    written.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        write_error(file, &error)
    })
}

#[cfg(test)]
mod recent_tests;
