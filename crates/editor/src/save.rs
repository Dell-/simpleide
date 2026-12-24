//! The one writer of the user's files (AR-22): the bytes go to a temporary file in the
//! target's own folder and replace the target by a rename. The function blocks; the caller runs it on a background
//! executor, one save in flight per document.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use crate::disk::{self, Seen, Stamp};

pub(crate) mod hook;
mod os;
use hook::Step;

/// The version of the target the caller holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base {
    /// The `Seen` that `file::open` or the last `save` returned.
    Seen(Seen),
    /// The caller holds the deleted mark: the file was gone when it last looked.
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMode {
    /// Write only when the target is still the `base` version.
    Checked,
    /// Write whatever the target is now.
    Overwrite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveReason {
    ChangedOnDisk,
    PermissionDenied,
    DiskFull,
    FolderGone,
    /// The replace failed halfway and could not be taken back: the old version is beside the target under this name.
    /// Only Windows has it.
    SetAside(String),
    /// The caller gave the save up before the replace; the target is as it was.
    GivenUp,
    Other(io::ErrorKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveError {
    pub path: PathBuf,
    pub reason: SaveReason,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl SaveReason {
    /// The mapping of an io error: the one table of the failures `save` names.
    fn of(kind: io::ErrorKind) -> SaveReason {
        match kind {
            io::ErrorKind::PermissionDenied => SaveReason::PermissionDenied,
            io::ErrorKind::StorageFull => SaveReason::DiskFull,
            io::ErrorKind::NotFound => SaveReason::FolderGone,
            other => SaveReason::Other(other),
        }
    }
}

/// Writes `bytes` to `target` (a link is resolved first) and returns the `Seen` of the file written.
pub fn save(target: &Path, bytes: &[u8], base: Base, mode: SaveMode) -> Result<Seen, SaveError> {
    save_unless(&AtomicBool::new(false), target, bytes, base, mode)
}

/// `save`, which leaves the target alone when `given_up` is set before the replace.
pub fn save_unless(
    given_up: &AtomicBool,
    target: &Path,
    bytes: &[u8],
    base: Base,
    mode: SaveMode,
) -> Result<Seen, SaveError> {
    let resolved = crate::os::resolve_link(target).map_err(|e| fail(target, e.kind()))?;
    write_atomically(&resolved, bytes, &Terms { base, mode, given_up }).map_err(|reason| SaveError { path: resolved, reason })
}

/// What lets a save replace the target.
struct Terms<'a> {
    base: Base,
    mode: SaveMode,
    given_up: &'a AtomicBool,
}

fn fail(path: &Path, kind: io::ErrorKind) -> SaveError {
    SaveError { path: path.to_path_buf(), reason: SaveReason::of(kind) }
}

fn write_atomically(path: &Path, bytes: &[u8], terms: &Terms) -> Result<Seen, SaveReason> {
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().ok_or(SaveReason::Other(io::ErrorKind::InvalidInput))?;
    match fs::metadata(folder) {
        // A folder the system does not let us look at is not a gone one.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(io_reason(e)),
        Ok(meta) if meta.is_dir() => {}
        _ => return Err(SaveReason::FolderGone),
    }
    let original = check(path, terms)?;
    let (file, temp) = create_temp(folder, name).map_err(io_reason)?;
    let result = fill_and_replace(file, &temp, path, bytes, terms, original.as_ref());
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    let stamp = result?;
    Ok(Seen { stamp, read_at: SystemTime::now(), hash: disk::hash(bytes) })
}

fn io_reason(e: io::Error) -> SaveReason {
    SaveReason::of(e.kind())
}

/// Returns the stamp of the written file, which is the target now.
fn fill_and_replace(
    mut file: File,
    temp: &Path,
    path: &Path,
    bytes: &[u8],
    terms: &Terms,
    original: Option<&Metadata>,
) -> Result<Stamp, SaveReason> {
    if let Some(original) = original {
        crate::os::copy_attributes(&file, temp, original).map_err(io_reason)?;
    }
    hook::before(Step::Write).and_then(|()| file.write_all(bytes)).map_err(io_reason)?;
    hook::before(Step::SyncFile).and_then(|()| file.sync_all()).map_err(io_reason)?;
    hook::before(Step::Recheck).map_err(io_reason)?;
    check(path, terms)?;
    hook::before(Step::Rename).map_err(io_reason)?;
    let replaced = os::replace(file, temp, path, original, || check(path, terms).map(drop))?;
    let stamp = Stamp::of(&replaced).map_err(io_reason)?;
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    hook::before(Step::SyncFolder).and_then(|()| crate::os::sync_folder(folder)).map_err(io_reason)?;
    Ok(stamp)
}

/// Whether the target is still the version the caller holds; returns the target's metadata when it exists.
fn check(path: &Path, terms: &Terms) -> Result<Option<Metadata>, SaveReason> {
    let found = check_version(path, &terms.base, terms.mode);
    // Last: the look at the target is what a disk that hangs holds up.
    if terms.given_up.load(Ordering::SeqCst) { Err(SaveReason::GivenUp) } else { found }
}

fn check_version(path: &Path, base: &Base, mode: SaveMode) -> Result<Option<Metadata>, SaveReason> {
    let found = match fs::metadata(path) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_reason(e)),
    };
    // No mode replaces a folder, so this is no question of versions.
    if found.as_ref().is_some_and(Metadata::is_dir) {
        return Err(SaveReason::Other(io::ErrorKind::IsADirectory));
    }
    // The rename needs only the folder's permission: the file's own has to be asked for.
    if found.is_some() {
        hook::before(Step::Access).and_then(|()| crate::os::may_write(path)).map_err(io_reason)?;
    }
    if mode == SaveMode::Overwrite {
        return Ok(found);
    }
    let unchanged = match (base, &found) {
        (Base::Gone, None) => true,
        (Base::Seen(seen), Some(meta)) => {
            let now = Stamp::of(meta).map_err(io_reason)?;
            !disk::changed(path, seen, &now).map_err(io_reason)?
        }
        _ => false,
    };
    if unchanged { Ok(found) } else { Err(SaveReason::ChangedOnDisk) }
}

/// Creates `.<name>.<pid>.<n>.save` in `folder`; a name already taken is skipped.
fn create_temp(folder: &Path, name: &OsStr) -> io::Result<(File, PathBuf)> {
    loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut temp_name = OsString::from(".");
        temp_name.push(name);
        temp_name.push(format!(".{}.{n}.save", std::process::id()));
        let temp = folder.join(temp_name);
        match File::options().write(true).create_new(true).open(&temp) {
            Ok(file) => return Ok((file, temp)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod save_tests;

#[cfg(all(test, windows))]
mod windows_tests;
