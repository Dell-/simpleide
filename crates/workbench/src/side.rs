//! The `.side` store: the only code that writes into a user's project (AR-18). The merge is three-way against the baseline.

use crate::keyvalue::{self, Line};
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub(crate) const SIDE_FOLDER: &str = ".side";
const FORMAT_KEY: &str = "format";
const FORMAT: u64 = 1;
/// How many temporary names one write tries before it gives up.
const MAX_TEMPORARY_NAMES: u32 = 1000;
/// A temporary file older than this was left by a window that died.
const LEFTOVER_AGE: Duration = Duration::from_secs(60);

/// A concern file larger than this is unreadable, like a malformed one (never read into memory beyond this).
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The keys and values of a file's lines, in their order.
pub type Pairs = Vec<(String, Vec<u8>)>;

/// The files of `.side` that the app reads, each only by exactly this name.
pub(crate) const KEYS: &str = "keys";
pub(crate) const HIDDEN: &str = "hidden";
pub(crate) const CONCERNS: [&str; 4] = [KEYS, "layout", "tree", HIDDEN];

/// The lines of one concern file; the caller sees key / value pairs only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    header: String,
    owned_keys: BTreeSet<String>,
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
    /// Made again although it was here: it was deleted outside. A write judged by its signature alone answers this.
    Restored(Baseline),
}

/// The file that a judged write finds, as the very bytes that it would merge.
#[derive(Clone, Copy)]
pub(crate) enum Found<'a> {
    /// Bytes that read as lines.
    Lines(&'a [u8]),
    /// Bytes that do not.
    Unreadable(&'a [u8]),
    /// A file whose bytes cannot be had, and why.
    NoBytes(&'a str),
}

/// What is known about a found file.
pub(crate) enum Standing {
    /// Written or accepted here: merged.
    Signed,
    /// Refused by the user, or unreadable and already told of: replaced whole.
    Refused,
    /// Neither: not touched.
    Unknown,
}

/// What a judged write asks; the store itself knows no key and no record.
pub(crate) trait Seal {
    fn standing(&self, found: Found) -> Standing;
    /// Called for the bytes about to be written, before they replace the file.
    fn sign(&self, bytes: &[u8]) -> Result<(), SideError>;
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
    /// The file is neither signed here nor answered about.
    Unsigned { path: PathBuf },
    Locked { path: PathBuf },
    /// More than will be looked at.
    TooMuch { path: PathBuf, reason: String },
}

impl SideError {
    pub fn path(&self) -> &Path {
        match self {
            SideError::Read { path, .. }
            | SideError::Format { path, .. }
            | SideError::Newer { path, .. }
            | SideError::Write { path, .. }
            | SideError::Unsigned { path }
            | SideError::Locked { path }
            | SideError::TooMuch { path, .. } => path,
        }
    }

    /// Why, as a notice says it.
    pub fn reason(&self) -> String {
        match self {
            SideError::Format { line: 0, reason, .. } => reason.clone(),
            SideError::Format { line, .. } => format!("line {line} is not valid"),
            SideError::Newer { .. } => "made by a newer version".into(),
            SideError::Read { kind, .. } | SideError::Write { kind, .. } => kind.to_string().to_lowercase(),
            SideError::Unsigned { .. } => "it was changed outside".into(),
            SideError::Locked { .. } => "it stayed locked for 2 s".into(),
            SideError::TooMuch { reason, .. } => reason.clone(),
        }
    }
}

impl Document {
    /// `header_comment` is the whole `#` line; `owned_keys` are the keys the caller owns; `pairs` the caller's pairs
    /// in order. The store adds `format = 1`.
    pub fn new(header_comment: &str, owned_keys: &[&str], pairs: Pairs) -> Self {
        let owned_keys = owned_keys.iter().map(|key| key.to_string()).collect();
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
        self.owned_keys.contains(key)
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

pub fn side_folder(project: &Path) -> PathBuf {
    project.join(SIDE_FOLDER)
}

fn concern_file(project: &Path, concern: &str) -> PathBuf {
    debug_assert!(
        !concern.is_empty() && !concern.contains(['/', '\\']) && !concern.starts_with('.'),
        "a concern names a file in .side: {concern}"
    );
    side_folder(project).join(concern)
}

/// Never more than the limit, and nothing but a file: a clone can hold a link to an endless device, whose length is 0,
/// or to a pipe, whose opening blocks. `InvalidInput` for those.
fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    read_limited(fs::File::open(path)?)
}

/// `FileTooLarge` for more than `MAX_FILE_BYTES`; one byte past them is all that is taken to see it.
fn read_limited(from: impl io::Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

/// Where a concern of `project` is kept.
pub fn file(project: &Path, concern: &'static str) -> PathBuf {
    concern_file(project, concern)
}

/// What stands at the path of a file, read once.
pub(crate) enum Stands {
    Nothing,
    Lines(Vec<u8>),
    Unreadable(Vec<u8>),
    NoBytes(io::ErrorKind, String),
}

impl Stands {
    pub(crate) fn at(path: &Path) -> Stands {
        match read_bytes(path) {
            Ok(bytes) if parse(&bytes).is_ok() => Stands::Lines(bytes),
            Ok(bytes) => Stands::Unreadable(bytes),
            // `NotADirectory`: `.side` is a file, so nothing stands in it.
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                Stands::Nothing
            }
            Err(error) => {
                let reason = match error.kind() {
                    io::ErrorKind::FileTooLarge => "the file is too large".to_string(),
                    io::ErrorKind::InvalidInput => "it is not a regular file".to_string(),
                    kind => kind.to_string(),
                };
                Stands::NoBytes(error.kind(), reason)
            }
        }
    }

    /// `None`: there is no file.
    pub(crate) fn found(&self) -> Option<Found<'_>> {
        match self {
            Stands::Nothing => None,
            Stands::Lines(bytes) => Some(Found::Lines(bytes)),
            Stands::Unreadable(bytes) => Some(Found::Unreadable(bytes)),
            Stands::NoBytes(_, reason) => Some(Found::NoBytes(reason)),
        }
    }

    /// The document of exactly these bytes, or why there is none.
    pub(crate) fn document(self, path: PathBuf) -> Result<Option<Document>, SideError> {
        let bytes = match self {
            Stands::Nothing => return Ok(None),
            Stands::Lines(bytes) | Stands::Unreadable(bytes) => bytes,
            Stands::NoBytes(io::ErrorKind::FileTooLarge | io::ErrorKind::InvalidInput, reason) => {
                return Err(SideError::Format { path, line: 0, reason });
            }
            Stands::NoBytes(kind, _) => return Err(SideError::Read { path, kind }),
        };
        match parse(&bytes) {
            Ok((header, pairs)) => {
                Ok(Some(Document { header, owned_keys: BTreeSet::new(), pairs, baseline: Some(Baseline(bytes)) }))
            }
            Err(Unusable::Format { line, reason }) => {
                Err(SideError::Format { path, line, reason: reason.to_string() })
            }
            Err(Unusable::Newer(format)) => Err(SideError::Newer { path, format }),
        }
    }
}

/// Reads a format-1 file at any path; `Ok(None)`: there is none.
pub(crate) fn read_document(path: PathBuf) -> Result<Option<Document>, SideError> {
    Stands::at(&path).document(path)
}

/// Writes only when the bytes change (AR-18), merging unknown lines three ways against `baseline`. It takes the file
/// it finds only as far as `seal` knows it, and signs what it writes.
pub(crate) fn write_sealed(
    project: &Path,
    concern: &'static str,
    document: &Document,
    baseline: Option<&Baseline>,
    seal: &dyn Seal,
) -> Result<Written, SideError> {
    let path = concern_file(project, concern);
    let folder = side_folder(project);
    let folder_exists = check_folder(&folder)?;
    sweep_leftovers(project, concern);
    // Read once: the bytes that are judged are the bytes that are merged.
    let stands = Stands::at(&path);
    let standing = stands.found().map(|found| seal.standing(found));
    let linked = is_link(&path);
    let pairs = match (&standing, &stands) {
        (Some(Standing::Unknown), _) => {
            // The window holds what it last read or wrote: there is nothing to save, so nothing to ask about.
            let own = render(&document.header, &document.pairs);
            if baseline.is_some_and(|base| base.0 == own) {
                return Ok(Written::Unchanged);
            }
            return Err(SideError::Unsigned { path });
        }
        // No line of a file elsewhere is copied into the project.
        (Some(Standing::Signed), Stands::Lines(bytes)) if !linked => match parse(bytes) {
            Ok((_, current)) => merge(document, current, baseline),
            Err(_) => document.pairs.clone(),
        },
        _ => document.pairs.clone(),
    };
    let bytes = render(&document.header, &pairs);
    // Nothing changed for the user (the baseline) or for the file: no write, no folder (AR-18).
    let on_disk = matches!(&stands, Stands::Lines(current) if *current == bytes);
    if on_disk && matches!(standing, Some(Standing::Refused)) {
        // The user's own setting now: a file left refused would be dropped at the next opening.
        seal.sign(&bytes)?;
    }
    if on_disk || baseline.is_some_and(|base| base.0 == bytes) {
        return Ok(Written::Unchanged);
    }
    // Before the file: a crash between them leaves a signature of a version that nobody sees.
    seal.sign(&bytes)?;
    if !folder_exists {
        make_folder(&folder)?;
    }
    replace_file(project, concern, &path, &bytes)?;
    Ok(if standing.is_some() { Written::Replaced(Baseline(bytes)) } else { Written::Created(Baseline(bytes)) })
}

pub(crate) fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink())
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

pub(crate) fn write_error(path: &Path, error: &io::Error) -> SideError {
    SideError::Write { path: path.to_path_buf(), kind: error.kind() }
}

pub(crate) fn render(header: &str, pairs: &Pairs) -> Vec<u8> {
    let mut lines = vec![
        Line::Comment(header.to_string()),
        Line::Pair { key: FORMAT_KEY.to_string(), value: FORMAT.to_string().into_bytes() },
    ];
    lines.extend(pairs.iter().map(|(key, value)| Line::Pair { key: key.clone(), value: value.clone() }));
    keyvalue::encode(&lines)
}

/// The new document's pairs, plus the unknown pairs of the current file that the baseline did not hold (lines another
/// window added since the read), each right after as many owned pairs as preceded it in the file (clamped to the end).
pub(crate) fn merge(document: &Document, current: Pairs, baseline: Option<&Baseline>) -> Pairs {
    // How often each pair stood in the baseline: it can stand there more than once.
    let mut known: HashMap<(String, Vec<u8>), usize> = HashMap::new();
    for pair in baseline.and_then(|base| parse(&base.0).ok()).into_iter().flat_map(|(_, pairs)| pairs) {
        *known.entry(pair).or_default() += 1;
    }
    let mut added = Vec::new();
    let mut owned_before = 0;
    for pair in current {
        if document.owns(&pair.0) {
            owned_before += 1;
        } else if let Some(left) = known.get_mut(&pair).filter(|left| **left > 0) {
            *left -= 1;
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

/// Whether `name` is `.<concern>.<pid>.<n>.tmp` or `.<concern>.<pid>.tmp`.
fn is_temporary(name: &str, concern: &str) -> bool {
    let numbers = name.strip_prefix('.').and_then(|name| name.strip_prefix(concern)?.strip_prefix('.'));
    let Some(numbers) = numbers.and_then(|rest| rest.strip_suffix(".tmp")) else { return false };
    let counted = numbers.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    counted && numbers.split('.').count() <= 2
}

/// Removes `.<concern>.<pid>.<n>.tmp` (and `.<concern>.<pid>.tmp`) files older than `LEFTOVER_AGE`; nothing else of
/// `.side` is touched.
fn sweep_leftovers(project: &Path, concern: &str) {
    let Ok(entries) = fs::read_dir(side_folder(project)) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_str().is_some_and(|name| is_temporary(name, concern)) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|time| SystemTime::now().duration_since(time).is_ok_and(|age| age > LEFTOVER_AGE));
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

mod entries;
#[cfg(test)]
pub(crate) use entries::Listing;
pub(crate) use crate::os::Kind;
pub(crate) use entries::entries;

#[cfg(test)]
mod entries_tests;
#[cfg(test)]
mod fixtures_tests;
#[cfg(test)]
mod judged_tests;
#[cfg(test)]
mod merge_tests;
#[cfg(test)]
mod side_tests;
#[cfg(test)]
mod unsigned_tests;
