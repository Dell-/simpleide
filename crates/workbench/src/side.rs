//! The `.side` store: the only code that writes into a user's project (AR-18). The merge is three-way against the baseline.

use crate::keyvalue::{self, Line};
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const SIDE_FOLDER: &str = ".side";
const FORMAT_KEY: &str = "format";
const FORMAT: u64 = 1;
/// How many temporary names one write tries before it gives up.
const MAX_TEMPORARY_NAMES: u32 = 1000;
/// A temporary file older than this was left by a window that died.
const LEFTOVER_AGE: Duration = Duration::from_secs(60);

/// A concern file larger than this is unreadable, like a malformed one (checked before it is read into memory).
const MAX_FILE_BYTES: u64 = 1024 * 1024;

type Pairs = Vec<(String, Vec<u8>)>;

/// The lines of one concern file; the caller sees key / value pairs only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    header: String,
    owned_keys: &'static [&'static str],
    pairs: Pairs,
    baseline: Option<Baseline>,
}

/// The bytes this window last read or wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Baseline(pub(crate) Vec<u8>);

/// What a write did; on `Unchanged` the caller keeps its old baseline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    Unchanged,
    Created(Baseline),
    Replaced(Baseline),
}

/// Why the store could not read or write; every case carries the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideError {
    Read { path: PathBuf, kind: io::ErrorKind },
    /// `line` is 1-based, 0 when no line is to blame (a missing `format`).
    Format { path: PathBuf, line: usize, reason: String },
    /// The file is of a newer format.
    Newer { path: PathBuf, format: u64 },
    Write { path: PathBuf, kind: io::ErrorKind },
}

impl SideError {
    pub fn path(&self) -> &Path {
        match self {
            SideError::Read { path, .. }
            | SideError::Format { path, .. }
            | SideError::Newer { path, .. }
            | SideError::Write { path, .. } => path,
        }
    }

    /// Why, as a notice says it.
    pub fn reason(&self) -> String {
        match self {
            SideError::Format { line: 0, reason, .. } => reason.clone(),
            SideError::Format { line, .. } => format!("line {line} is not valid"),
            SideError::Newer { .. } => "made by a newer version".into(),
            SideError::Read { kind, .. } | SideError::Write { kind, .. } => kind.to_string().to_lowercase(),
        }
    }
}

impl Document {
    /// `header_comment` is the whole `#` line; `owned_keys` are the keys the caller owns; `pairs` the caller's pairs
    /// in order. The store adds `format = 1`.
    pub fn new(header_comment: &str, owned_keys: &'static [&'static str], pairs: Pairs) -> Self {
        Document { header: header_comment.to_string(), owned_keys, pairs, baseline: None }
    }

    /// Key and value of every pair in file order; comments and `format` excluded.
    pub fn pairs(&self) -> Pairs {
        self.pairs.clone()
    }

    /// The bytes this document was read from; `None` for a document the caller built.
    pub fn baseline(&self) -> Option<Baseline> {
        self.baseline.clone()
    }

    fn owns(&self, key: &str) -> bool {
        self.owned_keys.contains(&key)
    }
}

/// Why a file's bytes are not a format-1 document.
enum Unusable {
    Format { line: usize, reason: &'static str },
    Newer(u64),
}

/// The header comment and the pairs of a file's bytes, `format` checked and removed.
fn parse(bytes: &[u8]) -> Result<(String, Pairs), Unusable> {
    let lines = keyvalue::decode(bytes)
        .map_err(|unreadable| Unusable::Format { line: unreadable.line, reason: "not a comment or key = value line" })?;
    let mut header = String::new();
    let mut pairs = Vec::new();
    let mut format = None;
    for (index, line) in lines.into_iter().enumerate() {
        match line {
            Line::Blank => {}
            Line::Comment(text) if header.is_empty() => header = text,
            Line::Comment(_) => {}
            Line::Pair { key, value } if key == FORMAT_KEY => {
                if format.is_some() {
                    return Err(Unusable::Format { line: index + 1, reason: "a second format line" });
                }
                let number = std::str::from_utf8(&value).ok().and_then(|text| text.parse::<u64>().ok());
                format = Some(number.ok_or(Unusable::Format { line: index + 1, reason: "format is not a number" })?);
            }
            Line::Pair { key, value } => pairs.push((key, value)),
        }
    }
    match format {
        None => Err(Unusable::Format { line: 0, reason: "no format line" }),
        Some(number) if number > FORMAT => Err(Unusable::Newer(number)),
        Some(number) if number < FORMAT => Err(Unusable::Format { line: 0, reason: "format is below 1" }),
        Some(_) => Ok((header, pairs)),
    }
}

fn side_folder(project: &Path) -> PathBuf {
    project.join(SIDE_FOLDER)
}

fn concern_file(project: &Path, concern: &str) -> PathBuf {
    debug_assert!(
        !concern.is_empty() && !concern.contains(['/', '\\']) && !concern.starts_with('.'),
        "a concern names a file in .side: {concern}"
    );
    side_folder(project).join(concern)
}

fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    if fs::metadata(path)?.len() > MAX_FILE_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    fs::read(path)
}

/// Where a concern of `project` is kept.
pub fn file(project: &Path, concern: &'static str) -> PathBuf {
    concern_file(project, concern)
}

/// `Ok(None)`: no file. Debug-asserts that `concern` names no path outside `.side`.
pub fn read(project: &Path, concern: &'static str) -> Result<Option<Document>, SideError> {
    let path = concern_file(project, concern);
    let bytes = match read_bytes(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => {
            return Err(SideError::Format { path, line: 0, reason: "the file is too large".to_string() });
        }
        Err(error) => return Err(SideError::Read { path, kind: error.kind() }),
    };
    match parse(&bytes) {
        Ok((header, pairs)) => Ok(Some(Document { header, owned_keys: &[], pairs, baseline: Some(Baseline(bytes)) })),
        Err(Unusable::Format { line, reason }) => Err(SideError::Format { path, line, reason: reason.to_string() }),
        Err(Unusable::Newer(format)) => Err(SideError::Newer { path, format }),
    }
}

/// Writes only when the bytes change (AR-18); a three-way merge of unknown lines against `baseline`.
pub fn write(
    project: &Path,
    concern: &'static str,
    document: &Document,
    baseline: Option<&Baseline>,
) -> Result<Written, SideError> {
    let path = concern_file(project, concern);
    let folder = side_folder(project);
    let folder_exists = check_folder(&folder)?;
    sweep_leftovers(project, concern);
    // A file too large to read counts as unreadable: it is there, and replaced whole.
    let current = match read_bytes(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => Some(Vec::new()),
        Err(_) => None,
    };
    let pairs = match current.as_deref().map(parse) {
        Some(Ok((_, current_pairs))) => merge(document, current_pairs, baseline),
        _ => document.pairs.clone(),
    };
    let bytes = render(&document.header, &pairs);
    // Nothing changed for the user (the baseline) or for the file: no write, no folder (AR-18).
    if current.as_deref() == Some(bytes.as_slice()) || baseline.is_some_and(|base| base.0 == bytes) {
        return Ok(Written::Unchanged);
    }
    if !folder_exists {
        make_folder(&folder)?;
    }
    replace_file(project, concern, &path, &bytes)?;
    Ok(if current.is_some() { Written::Replaced(Baseline(bytes)) } else { Written::Created(Baseline(bytes)) })
}

/// Whether `.side` is a real folder; a link or a file in its place is refused: nothing is written through it (AR-18).
fn check_folder(folder: &Path) -> Result<bool, SideError> {
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(SideError::Write { path: folder.to_path_buf(), kind: io::ErrorKind::NotADirectory }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(write_error(folder, &error)),
    }
}

/// Makes `.side`; a window that made it first is no failure, unless what stands there is no real folder.
fn make_folder(folder: &Path) -> Result<(), SideError> {
    match fs::create_dir(folder) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => check_folder(folder).map(|_| ()),
        Err(error) => Err(write_error(folder, &error)),
    }
}

fn write_error(path: &Path, error: &io::Error) -> SideError {
    SideError::Write { path: path.to_path_buf(), kind: error.kind() }
}

fn render(header: &str, pairs: &Pairs) -> Vec<u8> {
    let mut lines = vec![
        Line::Comment(header.to_string()),
        Line::Pair { key: FORMAT_KEY.to_string(), value: FORMAT.to_string().into_bytes() },
    ];
    lines.extend(pairs.iter().map(|(key, value)| Line::Pair { key: key.clone(), value: value.clone() }));
    keyvalue::encode(&lines)
}

/// The new document's pairs, plus the unknown pairs of the current file that the baseline did not hold (lines another
/// window added since the read), each right after as many owned pairs as preceded it in the file (clamped to the end).
fn merge(document: &Document, current: Pairs, baseline: Option<&Baseline>) -> Pairs {
    let mut known = baseline.and_then(|base| parse(&base.0).ok()).map_or_else(Vec::new, |(_, pairs)| pairs);
    let mut added = Vec::new();
    let mut owned_before = 0;
    for pair in current {
        if document.owns(&pair.0) {
            owned_before += 1;
        } else if let Some(position) = known.iter().position(|old| *old == pair) {
            known.remove(position);
        } else {
            added.push((owned_before, pair));
        }
    }
    let mut added = added.into_iter().peekable();
    let mut merged = Vec::new();
    let mut owned_seen = 0;
    let mut put_back = |owned_seen: usize, merged: &mut Pairs| {
        while let Some((_, pair)) = added.next_if(|(after, _)| *after <= owned_seen) {
            merged.push(pair);
        }
    };
    put_back(0, &mut merged);
    for pair in &document.pairs {
        let owned = document.owns(&pair.0);
        merged.push(pair.clone());
        if owned {
            owned_seen += 1;
            put_back(owned_seen, &mut merged);
        }
    }
    put_back(usize::MAX, &mut merged);
    merged
}

/// A new temporary file in `.side` (`create_new`: a planted link is never written through), `sync_all`, then a
/// rename: a reader never sees half a file. The counter keeps the names of windows of one process apart.
fn replace_file(project: &Path, concern: &str, path: &Path, bytes: &[u8]) -> Result<(), SideError> {
    let mut created = None;
    for count in 0..MAX_TEMPORARY_NAMES {
        let temporary = side_folder(project).join(format!(".{concern}.{}.{count}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&temporary) {
            Ok(file) => {
                created = Some((temporary, file));
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(write_error(path, &error)),
        }
    }
    let Some((temporary, mut file)) = created else {
        return Err(write_error(path, &io::ErrorKind::AlreadyExists.into()));
    };
    let written = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, path));
    written.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        write_error(path, &error)
    })
}

/// Removes `.<concern>.<pid>.<n>.tmp` (and `.<concern>.<pid>.tmp`) files older than `LEFTOVER_AGE`; nothing else of
/// `.side` is touched.
fn sweep_leftovers(project: &Path, concern: &str) {
    let Ok(entries) = fs::read_dir(side_folder(project)) else { return };
    let prefix = format!(".{concern}.");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(numbers) = name.to_str().and_then(|name| name.strip_prefix(&prefix)?.strip_suffix(".tmp")) else {
            continue;
        };
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|time| SystemTime::now().duration_since(time).is_ok_and(|age| age > LEFTOVER_AGE));
        let counted = numbers.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
        if old && counted && numbers.split('.').count() <= 2 {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod fixtures_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod side_tests;
