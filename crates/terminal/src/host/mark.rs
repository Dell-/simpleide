//! The mark of a host without an owner: an empty file `orphan-<pid>-<n>` in the runtime folder, with the numbers of
//! the host's socket.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// Not the start of a socket's name: a connect by pid takes the first name that has that one.
const NAME_START: &str = "orphan-";

/// The processes whose host says, by its mark in `runtime`, that it has no owner.
pub fn marked(runtime: &Path) -> io::Result<Vec<u32>> {
    Ok(marks(runtime)?.map(|(pid, _)| pid).collect())
}

pub(super) fn path(runtime: &Path, pid: u32, number: u64) -> PathBuf {
    runtime.join(format!("{NAME_START}{pid}-{number}"))
}

/// A mark that cannot be written changes nothing else in the host.
pub(super) fn make(mark: &Path) {
    let _ = File::create(mark);
}

pub(super) fn remove(mark: &Path) {
    // Not there, or never written.
    let _ = std::fs::remove_file(mark);
}

/// Removes every mark that names `pid`: a host killed by force leaves its own, and a new host with its pid would read
/// as without an owner.
pub(super) fn remove_all_of(runtime: &Path, pid: u32) -> io::Result<()> {
    marks(runtime)?.filter(|&(marked, _)| marked == pid).for_each(|(_, mark)| remove(&mark));
    Ok(())
}

/// The marks in `runtime`, each with the process it names.
fn marks(runtime: &Path) -> io::Result<impl Iterator<Item = (u32, PathBuf)>> {
    let mark = |entry: std::fs::DirEntry| {
        let name = entry.file_name();
        let numbers = name.to_str()?.strip_prefix(NAME_START)?;
        Some((numbers.split_once('-')?.0.parse().ok()?, entry.path()))
    };
    Ok(std::fs::read_dir(runtime)?.filter_map(Result::ok).filter_map(mark))
}
