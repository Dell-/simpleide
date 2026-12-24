//! The one place that names the operating system: the read-only open of a regular file that never blocks on a pipe, the
//! identity of a file, and what `save` needs (link resolution, owner and mode, the folder sync), and the start of
//! a program.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(unix)]
use crate::save::hook::{self, Step};

#[cfg(target_os = "linux")]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(all(unix, not(target_os = "linux")))]
const O_NONBLOCK: i32 = 0x0004; // macOS and the BSDs

/// Opens `path` for reading without blocking on a pipe (`O_NONBLOCK`); the caller then asks `fstat` (the handle's
/// metadata) whether it is a regular file.
pub(crate) fn open_regular(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(O_NONBLOCK);
    }
    options.open(path)
}

/// Whether the user may write the file at `path`; the error is the system's reason. Another owner's file is not writable
/// even where its mode says so: the save replaces it by a rename, and only root can give it back.
#[cfg(unix)]
pub(crate) fn may_write(path: &Path) -> io::Result<()> {
    use rustix::fs::{Access, AtFlags, CWD, accessat};
    use std::os::unix::fs::MetadataExt;
    let user = rustix::process::geteuid();
    accessat(CWD, path, Access::WRITE_OK, AtFlags::EACCESS)?;
    if !user.is_root() && fs::metadata(path)?.uid() != user.as_raw() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn may_write(path: &Path) -> io::Result<()> {
    if fs::metadata(path)?.permissions().readonly() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// The identity of the file `meta` describes: the inode on unix, none elsewhere.
pub(crate) fn file_id(meta: &Metadata) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(meta.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// How many links in a row `resolve_link` follows before it gives up (the system's own limit is 40).
const MAX_LINKS: usize = 40;

/// The path `path` finally names after its links; a link whose file is gone resolves to that missing path.
pub(crate) fn resolve_link(path: &Path) -> io::Result<PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..MAX_LINKS {
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let link = fs::read_link(&current)?;
                current = current.parent().map_or(link.clone(), |dir| dir.join(&link));
            }
            _ => return Ok(current),
        }
    }
    Err(io::Error::new(io::ErrorKind::InvalidInput, "too many levels of links"))
}

/// Gives the temporary `file` (at `path`) the mode of `original`, and its owner and group where the process may.
#[cfg(unix)]
pub(crate) fn copy_attributes(file: &File, path: &Path, original: &Metadata) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, chown};
    // Setting the owner clears the set-id bits, so it comes first. A process that does not own the file's owner's
    // account may still set the group, so a refused owner is retried as the group alone.
    let (uid, gid) = (original.uid(), original.gid());
    let chown_as = |uid: Option<u32>| hook::before(Step::Chown).and_then(|()| chown(path, uid, Some(gid)));
    let result = match chown_as(Some(uid)) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => chown_as(None),
        other => other,
    };
    match result {
        Err(e) if e.kind() != io::ErrorKind::PermissionDenied => return Err(e),
        _ => {}
    }
    file.set_permissions(original.permissions())
}

/// Windows: nothing to copy, the replace (`save::os`) hands over what belongs to the file.
#[cfg(not(unix))]
pub(crate) fn copy_attributes(_file: &File, _path: &Path, _original: &Metadata) -> io::Result<()> {
    Ok(())
}

/// Makes the rename in `folder` durable.
#[cfg(unix)]
pub(crate) fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Windows gives an ordinary user no way to sync a folder: a power cut right after a save may bring the old file back.
#[cfg(not(unix))]
pub(crate) fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}

/// Reads up to `buf.len()` bytes of `file` at `offset` without moving a cursor.
pub(crate) fn read_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_at(file, buf, offset)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::FileExt::seek_read(file, buf, offset)
    }
}

/// Starts a program that outlives this one: in its own process group, with no standard streams.
pub(crate) fn start_detached(program: &OsStr, arguments: impl Iterator<Item = OsString>) -> io::Result<()> {
    let mut command = Command::new(program);
    command.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    // Waited for, else the ended program stays in the system's list as long as this one runs.
    std::thread::Builder::new().name("browser".into()).spawn(move || child.wait())?;
    Ok(())
}
