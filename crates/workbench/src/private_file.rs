//! A file of the user's own in the state folder, one for each opened folder: where it is and how it is written.

use std::ffi::OsString;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use crate::set_mode;

/// `$XDG_STATE_HOME/simple-ide/<kind>` (`~/.local/state` without the variable), on every system: not `Places`, which
/// has no state folder outside Linux. Only an absolute variable counts.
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
pub fn make_private_folder(file: &Path) -> io::Result<()> {
    let Some(folder) = file.parent() else { return Ok(()) };
    std::fs::create_dir_all(folder)?;
    set_mode(folder, 0o700)
}

pub fn write_file(file: &Path, text: &str) -> io::Result<()> {
    make_private_folder(file)?;
    // A name per process: another window of the folder must not rename this one's half-written file.
    let temporary = file.with_extension(format!("{}.new", std::process::id()));
    let written = write_new(&temporary, text)
        .and_then(|()| set_mode(&temporary, 0o600))
        .and_then(|()| std::fs::rename(&temporary, file));
    if written.is_err() {
        // The first error is the one to report.
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// Writes a file made here: a link left under `path` is removed, never followed.
fn write_new(path: &Path, text: &str) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::File::create_new(path)?.write_all(text.as_bytes())
}
