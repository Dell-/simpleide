//! A private file of the user's: how it is written, and where older builds kept one for each opened folder.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{os, set_mode};

/// The pause between two tries for a lock.
const LOCK_RETRY: Duration = Duration::from_millis(5);

/// `$XDG_STATE_HOME/simple-ide/<kind>` (`~/.local/state` without the variable), on every system: not `Places`, whose
/// state folder on Windows is another one. Only an absolute variable counts.
pub fn kind_folder(var: &dyn Fn(&str) -> Option<OsString>, kind: &str) -> Option<PathBuf> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let base = absolute("XDG_STATE_HOME").or_else(|| absolute("HOME").map(|home| home.join(".local/state")))?;
    Some(base.join("simple-ide").join(kind))
}

/// The file of the opened folder `folder` in `kind_folder`, named by a hash of its path.
pub fn file_in(kind_folder: &Path, folder: &Path) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in folder.as_os_str().as_encoded_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    kind_folder.join(format!("{hash:016x}"))
}

pub fn folder_file(var: &dyn Fn(&str) -> Option<OsString>, kind: &str, folder: &Path) -> Option<PathBuf> {
    kind_folder(var, kind).map(|dir| file_in(&dir, folder))
}

/// The folder of `file`, readable by the user alone: what is kept there is the user's text and names.
fn make_private_folder(file: &Path) -> io::Result<()> {
    let Some(folder) = file.parent() else { return Ok(()) };
    std::fs::create_dir_all(folder)?;
    set_mode(folder, 0o700)
}

pub(crate) fn write_file(file: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    write_file_after(file, text, || Ok(()))
}

/// `before` runs once the new text is on the disk and only its rename is left.
pub(crate) fn write_file_after(
    file: &Path,
    text: impl AsRef<[u8]>,
    before: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    make_private_folder(file)?;
    // A name per process: another window of the folder must not rename this one's half-written file.
    let temporary = file.with_extension(format!("{}.new", std::process::id()));
    let written = write_new(&temporary, text.as_ref())
        .and_then(|()| set_mode(&temporary, 0o600))
        .and_then(|()| before())
        .and_then(|()| std::fs::rename(&temporary, file));
    if written.is_err() {
        // The first error is the one to report.
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = create_new(path)?;
    file.write_all(bytes)?;
    // Before the rename: after a crash the name must not stand for a file with no content.
    file.sync_all()
}

/// A file made here, mode 0600 from the start: a link or a file left under `path` is removed, never followed.
pub(crate) fn create_new(path: &Path) -> io::Result<File> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    os::owner_only(&mut options);
    options.open(path)
}

/// The exclusive lock on the file at `path`, made when missing and held until the returned handle drops. `Ok(None)`:
/// not free before `deadline`. A link is refused: opening it would make its target.
pub(crate) fn lock(path: &Path, deadline: Instant) -> io::Result<Option<File>> {
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut options = File::options();
    options.create(true).write(true).truncate(false);
    os::owner_only(&mut options);
    let file = options.open(path)?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => thread::sleep(LOCK_RETRY),
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

/// Renames the unreadable `file` to `<name>.unreadable-<Unix seconds>`, never over an existing name; returns it.
pub(crate) fn move_aside(file: &Path) -> io::Result<PathBuf> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let mut base = file.file_name().unwrap_or_default().to_os_string();
    base.push(format!(".unreadable-{seconds}"));
    let mut kept = file.with_file_name(&base);
    for copy in 2.. {
        if fs::symlink_metadata(&kept).is_err() {
            break;
        }
        let mut name = base.clone();
        name.push(format!("-{copy}"));
        kept = file.with_file_name(name);
    }
    fs::rename(file, &kept)?;
    Ok(kept)
}

pub(crate) fn put_back(kept: &Path, file: &Path) -> io::Result<()> {
    fs::rename(kept, file)
}
