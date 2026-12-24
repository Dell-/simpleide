//! The session list of the open folder.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::home::ClaudeHome;
use crate::record::{Record, line_record, split_lines};

/// Bytes of a transcript's head read for a card (until the `cwd` and the first user message).
pub const HEAD_BYTES: u64 = 64 * 1024;
/// Bytes of a transcript's tail read for a card (the title record, the last time).
pub const TAIL_BYTES: u64 = 64 * 1024;
/// Home reads at most this much of one session.
pub const READ_BUDGET: u64 = 128 * 1024;

/// The longest title taken from a first user message.
const TITLE_CHARS: usize = 100;

/// What a previous listing read, keyed per transcript by `(length, modification time)`.
#[derive(Debug, Clone, Default)]
pub struct Known {
    files: HashMap<PathBuf, Entry>,
}

/// A transcript as read: its key and its card, none when it belongs to another folder.
#[derive(Debug, Clone)]
struct Entry {
    length: u64,
    identity: Option<u64>,
    changed: Option<(i64, i64)>,
    modified: SystemTime,
    card: Option<SessionCard>,
}

impl Known {
    pub(crate) fn owns(&self, path: &Path, file: &File) -> io::Result<bool> {
        Ok(self.unchanged(path, &file.metadata()?).is_some_and(|entry| entry.card.is_some()))
    }

    pub fn new() -> Self {
        Self::default()
    }

    fn unchanged(&self, path: &Path, metadata: &fs::Metadata) -> Option<&Entry> {
        self.files.get(path).filter(|entry| {
            entry.length == metadata.len()
                && metadata.modified().ok() == Some(entry.modified)
                && entry.identity == crate::os::file_identity(metadata)
                && entry.changed == crate::os::file_change(metadata)
        })
    }
}

/// One session of the open folder.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SessionCard {
    /// The transcript's file stem.
    pub id: String,
    /// The title record, else the start of the first user message, else none.
    pub title: Option<String>,
    /// The time of the first record that has one.
    pub first: Option<SystemTime>,
    /// The latest time in the tail.
    pub last: Option<SystemTime>,
    /// The folder of the session below the open folder (`sub` for `/p/sub` opened as `/p`), none at the folder itself.
    pub subfolder: Option<String>,
}

/// A session that could not be read; the others are listed anyway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The session id (the transcript's file stem).
    pub session: String,
    pub reason: String,
}

/// The sessions of a folder and the faults of the ones that could not be read.
#[derive(Debug, Clone)]
pub struct Listing {
    pub cards: Vec<SessionCard>,
    pub faults: Vec<Fault>,
    known: Known,
}

impl Listing {
    pub(crate) fn transcripts(&self) -> impl Iterator<Item = (&str, &Path)> {
        self.known
            .files
            .iter()
            .filter_map(|(path, entry)| entry.card.as_ref().map(|card| (card.id.as_str(), path.as_path())))
    }

    /// What this listing read, to pass to the next `list`.
    pub fn known(&self) -> Known {
        self.known.clone()
    }
}

/// Claude Code's folder name for `folder`: `/` and `.` become `-`.
pub fn slug(folder: &Path) -> String {
    folder.to_string_lossy().chars().map(|c| if matches!(c, '/' | '.') { '-' } else { c }).collect()
}

/// Whether a `projects/` folder name is the slug of the folder or of one below it.
pub(crate) fn is_candidate(name: &str, slug: &str) -> bool {
    name == slug || name.strip_prefix(slug).is_some_and(|rest| rest.starts_with('-'))
}

/// The sessions of `folder` and of the folders below it, from the transcripts Claude Code still keeps. A home without
/// `projects/` or without the folder's slug has none, and that is no fault.
pub fn list(home: &ClaudeHome, folder: &Path, known: &Known) -> Listing {
    list_with(home, folder, known, false, &legacy_names, &crate::os::open_listing_file)
}

pub(crate) fn list_owned(home: &ClaudeHome, folder: &Path, known: &Known) -> Listing {
    list_with(home, folder, known, true, &owned_names, &crate::os::owned_file)
}

fn legacy_names(path: &Path) -> io::Result<Vec<OsString>> {
    Ok(fs::read_dir(path)?.flatten().map(|entry| entry.file_name()).collect())
}

fn owned_names(path: &Path) -> io::Result<Vec<OsString>> {
    crate::os::OwnedDirectory::open(path)?.names()
}

fn list_with(
    home: &ClaudeHome,
    folder: &Path,
    known: &Known,
    confined: bool,
    names: &dyn Fn(&Path) -> io::Result<Vec<OsString>>,
    open: &dyn Fn(&Path) -> io::Result<File>,
) -> Listing {
    let mut listing = Listing { cards: Vec::new(), faults: Vec::new(), known: Known::new() };
    let prefix = slug(folder);
    let projects = home.dir().join("projects");
    let dirs = match names(&projects) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return listing,
        Err(error) => {
            listing.faults.push(Fault { session: "projects".to_string(), reason: error.to_string() });
            return listing;
        }
    };
    for dir in dirs.into_iter().filter(|dir| dir.to_str().is_some_and(|name| is_candidate(name, &prefix))) {
        let dir = projects.join(dir);
        let Ok(files) = names(&dir) else { continue };
        for name in files {
            // Skip set-aside transcripts and non-session files.
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".jsonl")).filter(|id| !id.contains('.'))
            else {
                continue;
            };
            let path = dir.join(&name);
            match session_entry(open, &path, id, folder, known, confined) {
                Ok(entry) => {
                    listing.cards.extend(entry.card.clone());
                    listing.known.files.insert(path, entry);
                }
                Err(error) => listing.faults.push(Fault { session: id.to_string(), reason: error.to_string() }),
            }
        }
    }
    listing
}

pub(crate) struct OwnedTranscript {
    pub(crate) path: PathBuf,
    pub(crate) file: File,
    pub(crate) cwd: PathBuf,
}

/// Resolve the file and its creation directory from the same confined open.
pub(crate) fn transcript(home: &ClaudeHome, folder: &Path, id: &str) -> io::Result<OwnedTranscript> {
    let projects = home.dir().join("projects");
    let prefix = slug(folder);
    let name = format!("{id}.jsonl");
    let mut found = None;
    for dir in
        owned_names(&projects)?.into_iter().filter(|dir| dir.to_str().is_some_and(|name| is_candidate(name, &prefix)))
    {
        let path = projects.join(dir).join(&name);
        let mut file = match crate::os::owned_file(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let head = read_window(&mut file, 0, HEAD_BYTES)?;
        if let Some(relative) = subfolder(&head, &window_records(&head, 0), folder, Some(id)) {
            let source = OwnedTranscript { path, file, cwd: folder.join(relative) };
            if found.replace(source).is_some() {
                return Err(io::Error::other("ambiguous Claude Code transcript"));
            }
        }
    }
    found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "session transcript not found"))
}

fn session_entry(
    open: &dyn Fn(&Path) -> io::Result<File>,
    path: &Path,
    id: &str,
    folder: &Path,
    known: &Known,
    confined: bool,
) -> io::Result<Entry> {
    // Keep the direct reader's cheap metadata-only path for unchanged transcripts.
    // Confined reads have to check the opened path components before trusting cached evidence.
    if !confined {
        let metadata = fs::metadata(path)?;
        if !metadata.is_file() {
            return Err(io::Error::other("not a file"));
        }
        if let Some(entry) = known.unchanged(path, &metadata) {
            return Ok(entry.clone());
        }
    }
    let mut file = open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("not a file"));
    }
    if let Some(entry) = known.unchanged(path, &metadata) {
        return Ok(entry.clone());
    }
    let length = metadata.len();
    let modified = metadata.modified()?;
    let identity = crate::os::file_identity(&metadata);
    let changed = crate::os::file_change(&metadata);
    let card = read_card(&mut file, id, length, folder, confined)?;
    Ok(Entry { length, modified, identity, changed, card })
}

pub(crate) fn belongs_to(file: &mut File, folder: &Path, id: &str) -> io::Result<bool> {
    let head = read_window(file, 0, HEAD_BYTES)?;
    Ok(subfolder(&head, &window_records(&head, 0), folder, Some(id)).is_some())
}

fn subfolder<'a>(head: &[u8], records: &'a [Record], folder: &Path, id: Option<&str>) -> Option<&'a Path> {
    let (record, cwd) = records.iter().find_map(|record| Some((record, record.meta()?.cwd.as_deref()?)))?;
    if let Some(expected) = id {
        let span = record.span();
        let start = usize::try_from(span.offset).ok()?;
        let value: serde_json::Value =
            serde_json::from_slice(head.get(start..start.checked_add(span.len as usize)?)?).ok()?;
        if value.get("sessionId").and_then(serde_json::Value::as_str).is_some_and(|observed| expected != observed) {
            return None;
        }
    }
    let relative = Path::new(cwd).strip_prefix(folder).ok()?;
    relative.components().all(|part| matches!(part, std::path::Component::Normal(_))).then_some(relative)
}

/// The card of a transcript from its head and its tail; none when its first `cwd` is not `folder` or under it.
fn read_card(file: &mut File, id: &str, length: u64, folder: &Path, confined: bool) -> io::Result<Option<SessionCard>> {
    let head = read_window(file, 0, HEAD_BYTES)?;
    let head_records = window_records(&head, 0);
    let Some(subfolder) = subfolder(&head, &head_records, folder, confined.then_some(id)) else {
        return Ok(None);
    };
    let tail_records = if length <= HEAD_BYTES {
        head_records.clone()
    } else {
        let start = length.saturating_sub(TAIL_BYTES);
        window_records(&read_window(file, start, TAIL_BYTES)?, start)
    };
    let first_message = head_records.iter().find_map(|record| match record {
        Record::User { text, from_user: true, .. } => title_of(text),
        _ => None,
    });
    let title = tail_records
        .iter()
        .rev()
        .find_map(|record| match record {
            Record::Title { text, .. } => Some(text.clone()),
            _ => None,
        })
        .or(first_message);
    Ok(Some(SessionCard {
        id: id.to_string(),
        title,
        first: head_records.iter().find_map(time_of),
        last: tail_records.iter().filter_map(time_of).max(),
        subfolder: Some(subfolder.to_string_lossy().into_owned()).filter(|name| !name.is_empty()),
    }))
}

/// Up to `size` bytes of the file from `start`.
fn read_window(file: &mut File, start: u64, size: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(size).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The records of the lines in a window of a file that starts at `start`. A line cut by the window's edge is not JSON
/// and is left with the other unknown lines.
fn window_records(window: &[u8], start: u64) -> Vec<Record> {
    let (mut records, used) = split_lines(window, start);
    records.extend(line_record(&window[used..], start + used as u64));
    records
}

fn time_of(record: &Record) -> Option<SystemTime> {
    record.meta()?.at
}

/// The first non-empty line of a message, shortened.
fn title_of(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(TITLE_CHARS).collect())
}
