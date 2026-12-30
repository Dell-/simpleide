//! What gone windows left: the one reader of the records folder, for the list of leftovers and for the sweep.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{Entry, RecordError, WindowRecord, claim, parse_claim_name, parse_file_name, read_unfollowed, same_process};
use crate::os;

/// The files of gone windows that name one living process.
#[derive(Debug)]
pub struct Left {
    /// The newest first.
    pub files: Vec<PathBuf>,
    /// The newest file's record; its processes are the living, not held ones of all `files`.
    pub record: WindowRecord,
    /// The components the user asked to have brought back.
    pub back: Vec<String>,
}

/// A record file as it was read: of a gone writer or claimer, or one the asking window has claimed.
struct Found {
    path: PathBuf,
    written: SystemTime,
    claimed: bool,
    record: WindowRecord,
}

type Process = (u32, u64);

impl Found {
    fn read(path: PathBuf, claimed: bool) -> Result<Self, RecordError> {
        let written = fs::symlink_metadata(&path).and_then(|meta| meta.modified())?;
        let record = read_unfollowed(&path)?;
        Ok(Found { path, written, claimed, record })
    }
}

/// The leftovers of the records folder `dir`, the newest first.
pub fn left(dir: &Path) -> io::Result<Vec<Left>> {
    let files = read_files(dir, None)?;
    Ok(group(files.gone, &files.held).into_iter().filter_map(leftover).collect())
}

/// The leftovers of `dir`, those of the opened folder `folder` first.
pub fn search(dir: &Path, folder: Option<&Path>) -> io::Result<Vec<Left>> {
    let mut found = left(dir)?;
    // Bytes, as `read_named` compares folders.
    let folder = folder.map(os::path_to_bytes);
    found.sort_by_key(|left| folder.is_some() && left.record.folder.as_deref().map(os::path_to_bytes) != folder);
    Ok(found)
}

/// What of the files claimed by one window no tab has and no tab waits for.
#[derive(Debug, Default)]
pub struct Unseen {
    /// Those with a living process that is not seen and that nobody else holds, joined as `left` joins them.
    pub left: Vec<Left>,
    /// Those whose writer lives and whose record does not say who has the host.
    pub unsure: Vec<Left>,
    /// The files whose living processes a living window's own record names.
    pub spare: Vec<PathBuf>,
}

/// Reads the files `claimed` by `asker` in the records folder `dir`; `seen` are the processes the window shows or
/// waits for. Moves and removes nothing.
pub fn unseen(dir: &Path, claimed: &[PathBuf], seen: &HashSet<u32>, asker: (u32, u64)) -> io::Result<Unseen> {
    let files = read_twice_if_vanished(|| read_files(dir, Some(asker)))?;
    if files.incomplete() {
        return Err(cannot_tell());
    }
    let mut unnamed = Vec::new();
    let mut unseen = Unseen::default();
    for path in claimed {
        let mut found = match Found::read(path.clone(), true) {
            Ok(found) => found,
            // Removed meanwhile, or it names nobody.
            Err(RecordError::Unreadable { .. }) => continue,
            Err(RecordError::Io(error)) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(RecordError::Io(error)) => return Err(error),
        };
        let living: Vec<Process> = processes(&found.record).filter(|&(pid, start)| same_process(pid, start)).collect();
        let shown = living.iter().any(|(pid, _)| seen.contains(pid));
        if !shown && living.iter().all(|process| files.recorded.contains(process)) {
            unseen.spare.push(found.path);
            continue;
        }
        found.record.head.retain(|entry| process(entry).is_none_or(|(pid, _)| !seen.contains(&pid)));
        unnamed.push(found);
    }
    (unseen.unsure, unseen.left) = group(unnamed, &files.held)
        .into_iter()
        .filter_map(leftover)
        .partition(|left| files.awaits_writer(&processes(&left.record).collect()));
    Ok(unseen)
}

/// Whether a living window or claimer holds a process of `record`. The claim folder of `asker` is left out.
/// An error where that cannot be told, which is no leave to take or to end it.
pub fn held(dir: &Path, record: &WindowRecord, asker: (u32, u64)) -> io::Result<bool> {
    held_in(|| read_files(dir, Some(asker)), record)
}

pub(super) fn held_in(read: impl FnMut() -> io::Result<Files>, record: &WindowRecord) -> io::Result<bool> {
    let files = read_twice_if_vanished(read)?;
    let named: HashSet<Process> = processes(record).collect();
    if !named.is_disjoint(&files.held) {
        return Ok(true);
    }
    if files.awaits_writer(&named) || files.incomplete() {
        return Err(cannot_tell());
    }
    Ok(false)
}

fn read_twice_if_vanished(mut read: impl FnMut() -> io::Result<Files>) -> io::Result<Files> {
    let files = read()?;
    // A living owner's file that went between the listing and its reading was just claimed, perhaps into a folder
    // made after the listing.
    if files.vanished { read() } else { Ok(files) }
}

fn cannot_tell() -> io::Error {
    io::Error::other("cannot tell whether a living window holds a process of the record")
}

/// Whether `own` names each process of `claimed` that still lives, by pid and start time.
pub fn settled(claimed: &WindowRecord, own: &WindowRecord, lives: impl Fn(u32, u64) -> bool) -> bool {
    let named: HashSet<Process> = processes(own).collect();
    processes(claimed).all(|(pid, start)| named.contains(&(pid, start)) || !lives(pid, start))
}

/// Claim every file of `left` for the process `pid`, started at `start`, and give their new paths, the newest first.
/// The newest file decides between two claimers: the one who does not get it gets `None` and takes nothing.
pub fn claim_left(left: &Left, pid: u32, start: u64) -> io::Result<Option<Vec<PathBuf>>> {
    let Some((newest, older)) = left.files.split_first() else { return Ok(None) };
    let Some(newest) = claim(newest, pid, start)? else { return Ok(None) };
    let mut claimed = vec![newest];
    for file in older {
        match claim(file, pid, start) {
            // It has the name of a newer one: it stays, and the sweep takes it once this claimer holds its processes.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            moved => claimed.extend(moved?),
        }
    }
    Ok(Some(claimed))
}

/// Remove what gone windows left and nothing would be lost with: a record that is unreadable or names no process but
/// dead ones and ones in a living window's record, an unfinished write, an emptied claimer's folder. `keep` stays.
/// Gives what could not be read or removed, which stays.
pub fn sweep(dir: &Path, keep: Option<&Path>) -> io::Result<Vec<(PathBuf, io::Error)>> {
    let Files { gone, recorded, useless, claims, mut failed, .. } = read_files(dir, None)?;
    // A living claimer's claim is not enough: its take may still fail.
    let spent = gone
        .into_iter()
        .filter(|found| {
            processes(&found.record).all(|(pid, start)| recorded.contains(&(pid, start)) || !same_process(pid, start))
        })
        .map(|found| found.path);
    for path in useless.into_iter().chain(spent).filter(|path| Some(path.as_path()) != keep) {
        match super::remove(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => failed.push((path, error)),
            _ => {}
        }
    }
    for folder in claims {
        match fs::remove_dir(&folder) {
            Err(error) if !matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty) => {
                failed.push((folder, error));
            }
            _ => {}
        }
    }
    Ok(failed)
}

/// What the records folder holds: the one reading of it.
#[derive(Default)]
pub(super) struct Files {
    /// The records of gone writers and claimers.
    gone: Vec<Found>,
    /// The processes that a living window or claimer holds.
    pub(super) held: HashSet<Process>,
    /// Those of `held` that a living window's own record names, the asker's not counted.
    recorded: HashSet<Process>,
    /// Unreadable records and unfinished writes of the gone.
    useless: Vec<PathBuf>,
    /// The folders of gone claimers.
    claims: Vec<PathBuf>,
    failed: Vec<(PathBuf, io::Error)>,
    /// The writer of each claimed file, with the processes the file names.
    claimed_from: Vec<(Process, HashSet<Process>)>,
    /// The living writers whose own record is no hand-over's.
    running: HashSet<Process>,
    /// A living owner's record was unreadable.
    unreadable: bool,
    /// A living owner's record was gone when it was read.
    pub(super) vanished: bool,
}

impl Files {
    fn add(&mut self, path: PathBuf, owner: Process, claimed: bool, asker: Option<Process>) {
        let alive = same_process(owner.0, owner.1);
        let read = Found::read(path.clone(), claimed);
        if let Ok(found) = &read
            && claimed
            && let Some(writer) = path.file_name().and_then(|name| name.to_str()).and_then(parse_file_name)
        {
            self.claimed_from.push((writer, processes(&found.record).collect()));
        }
        match read {
            Ok(Found { record, .. }) if alive => {
                if !claimed {
                    if Some(owner) != asker {
                        self.recorded.extend(processes(&record));
                    }
                    if !record.head.iter().any(|entry| matches!(entry, Entry::Unknown { key, .. } if key == super::HAND_OVER)) {
                        self.running.insert(owner);
                    }
                }
                if !claimed || Some(owner) != asker {
                    self.held.extend(processes(&record));
                }
            }
            Ok(found) => self.gone.push(found),
            Err(RecordError::Unreadable { .. }) if !alive => self.useless.push(path),
            Err(RecordError::Unreadable { .. }) => self.unreadable = true,
            // Gone since it was listed.
            Err(RecordError::Io(error)) if error.kind() == io::ErrorKind::NotFound => self.vanished |= alive,
            Err(RecordError::Io(error)) => self.failed.push((path, error)),
        }
    }

    /// A writer that lives still has what its claimed file names, until a record of its own says otherwise.
    fn awaits_writer(&self, named: &HashSet<Process>) -> bool {
        self.claimed_from.iter().any(|(writer, names)| {
            !named.is_disjoint(names) && !self.running.contains(writer) && same_process(writer.0, writer.1)
        })
    }

    fn incomplete(&self) -> bool {
        self.vanished || self.unreadable || !self.failed.is_empty()
    }
}

pub(super) fn read_files(dir: &Path, asker: Option<Process>) -> io::Result<Files> {
    let mut files = Files::default();
    let mut claims = Vec::new();
    // The records before the claims: a file claimed in between is then seen where it went.
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let kind = entry.file_type()?;
        if let Some(writer) = parse_file_name(name).filter(|_| kind.is_file()) {
            files.add(entry.path(), writer, false, asker);
        } else if let Some((pid, start)) = name.strip_suffix(".tmp").and_then(parse_file_name) {
            if kind.is_file() && !same_process(pid, start) {
                files.useless.push(entry.path());
            }
        } else if let Some(claimer) = parse_claim_name(name).filter(|_| kind.is_dir()) {
            claims.push((entry.path(), claimer));
        }
    }
    for (folder, claimer) in claims {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let is_record = entry.file_name().to_str().and_then(parse_file_name).is_some();
            if is_record && entry.file_type()?.is_file() {
                files.add(entry.path(), claimer, true, asker);
            }
        }
        if !same_process(claimer.0, claimer.1) {
            files.claims.push(folder);
        }
    }
    Ok(files)
}

fn processes(record: &WindowRecord) -> impl Iterator<Item = Process> + '_ {
    record.head.iter().filter_map(process)
}

fn process(entry: &Entry) -> Option<Process> {
    match entry {
        Entry::Process { pid, start, .. } => Some((*pid, *start)),
        _ => None,
    }
}

/// The files that share a living, not held process, each group and the groups newest first.
fn group(mut gone: Vec<Found>, held: &HashSet<Process>) -> Vec<Vec<Found>> {
    for found in &mut gone {
        found.record.head.retain(|entry| {
            process(entry).is_none_or(|(pid, start)| !held.contains(&(pid, start)) && same_process(pid, start))
        });
    }
    gone.retain(|found| processes(&found.record).next().is_some());
    gone.sort_by_key(|found| Reverse(found.written));
    let mut groups: Vec<Vec<Found>> = Vec::new();
    for found in gone {
        let named: HashSet<Process> = processes(&found.record).collect();
        let (sharing, mut apart): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|group| group.iter().any(|other| processes(&other.record).any(|process| named.contains(&process))));
        let mut joined: Vec<Found> = sharing.into_iter().flatten().collect();
        joined.push(found);
        joined.sort_by_key(|found| Reverse(found.written));
        apart.push(joined);
        groups = apart;
    }
    groups.sort_by_key(|group| Reverse(group[0].written));
    groups
}

fn leftover(group: Vec<Found>) -> Option<Left> {
    let mut group = group.into_iter();
    let Found { path, claimed, mut record, .. } = group.next()?;
    // A claim uses the answer up: a window that died while it took is asked about, not started again unasked.
    let back = record.head.iter().filter(|_| !claimed).filter_map(asked_back).collect();
    let mut files = vec![path];
    let mut named: HashSet<Process> = processes(&record).collect();
    for older in group {
        files.push(older.path);
        record.head.extend(older.record.head.into_iter().filter(|entry| process(entry).is_some_and(|p| named.insert(p))));
    }
    Some(Left { files, record, back })
}

fn asked_back(entry: &Entry) -> Option<String> {
    match entry {
        Entry::Unknown { key, value } if key == "back" => Some(String::from_utf8_lossy(value).into_owned()),
        _ => None,
    }
}
