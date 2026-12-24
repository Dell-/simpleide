//! The disk version of a file: what was seen when it was read, and whether the file is still that version.

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, Metadata};
use std::hash::Hasher;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::os;

/// A file's modified time within this long before the read is "racy": equal stamps then prove nothing.
pub const RACY: Duration = Duration::from_secs(2);

/// What the file system says about a file: length, modified time and, where the system has one, the file's identity
/// (the inode on unix, `None` elsewhere).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub len: u64,
    pub modified: SystemTime,
    pub id: Option<u64>,
}

/// The version of a file the editor read: the stamp of the opened handle, the time of the read and the hash of the
/// bytes read. Only `file::open` makes one.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub stamp: Stamp,
    pub read_at: SystemTime,
    pub hash: u64,
}

impl Stamp {
    /// The stamp of the file `meta` describes (taken from the opened handle, never from the path).
    pub fn of(meta: &Metadata) -> io::Result<Stamp> {
        Ok(Stamp { len: meta.len(), modified: meta.modified()?, id: os::file_id(meta) })
    }
}

impl Seen {
    /// Of a tab whose file is still being read: nothing looks at the disk or saves before the read gives a real one.
    pub fn not_read() -> Seen {
        let stamp = Stamp { len: 0, modified: SystemTime::UNIX_EPOCH, id: None };
        Seen { stamp, read_at: SystemTime::UNIX_EPOCH, hash: 0 }
    }
}

/// The hash of the bytes of a file, kept in a `Seen` and compared by `changed`.
pub(crate) fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

/// Whether the file at `path` is no longer the version `base`. `now` is the file's current stamp; the content is read
/// from `path` only when the stamps are equal and `base.stamp.modified` is within `RACY` before `base.read_at`.
pub fn changed(path: &Path, base: &Seen, now: &Stamp) -> io::Result<bool> {
    if *now != base.stamp {
        return Ok(true);
    }
    let racy = base.read_at.duration_since(base.stamp.modified).map_or(true, |before| before <= RACY);
    if !racy {
        return Ok(false);
    }
    let bytes = fs::read(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    Ok(hash(&bytes) != base.hash)
}

/// One name for the file at `path`, however it is spelled or linked to: two paths of one file answer the same. A file
/// that is not there is named in its folder. Blocking.
pub fn identity(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    match (path.parent().and_then(|folder| folder.canonicalize().ok()), path.file_name()) {
        (Some(folder), Some(name)) => folder.join(name),
        _ => path.to_path_buf(),
    }
}

/// How many links and folders `target` follows.
const MAX_STEPS: usize = 256;

/// Where a write to `path` ends, through every link on the way, also when the file or its folders are not there yet. None
/// when that cannot be told. Blocking.
pub fn target(path: &Path) -> Option<PathBuf> {
    let mut steps = MAX_STEPS;
    target_within(path, &mut steps)
}

fn target_within(path: &Path, steps: &mut usize) -> Option<PathBuf> {
    *steps = steps.checked_sub(1)?;
    if let Ok(real) = path.canonicalize() {
        return Some(real);
    }
    let folder = path.parent()?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => target_within(&folder.join(std::fs::read_link(path).ok()?), steps),
        // There, and still not to be followed: no permission, or links in a circle.
        Ok(_) => None,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Some(target_within(folder, steps)?.join(path.file_name()?))
        }
        Err(_) => None,
    }
}

/// Whether the user can write the file at `path` and a save leaves it theirs. False for a missing file. Blocking.
pub fn writable(path: &Path) -> bool {
    os::may_write(path).is_ok()
}
