//! Confined Unix filesystem access. Other platforms require an equivalent no-follow opener.

use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub identity: (u64, u64),
    pub len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

pub(crate) fn stamp(metadata: &Metadata) -> io::Result<Stamp> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(Stamp {
            identity: (metadata.dev(), metadata.ino()),
            len: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Err(unsupported())
    }
}

#[cfg(unix)]
pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    use rustix::fs::{self, Mode, OFlags};
    use std::os::unix::fs::MetadataExt;

    let parent = directory(path.parent().ok_or_else(invalid_path)?)?;
    let name = path.file_name().ok_or_else(invalid_path)?;
    let file = File::from(fs::openat(
        &parent,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "source must be a regular file with one directory link",
        ));
    }
    Ok(file)
}

#[cfg(unix)]
fn invalid_path() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid retained source path")
}

#[cfg(unix)]
fn directory(path: &Path) -> io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{self, Mode, OFlags};
    use std::path::Component;

    if !path.is_absolute() {
        return Err(invalid_path());
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = fs::open("/", flags, Mode::empty())?;
    for part in path.components() {
        match part {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(name) => dir = fs::openat(&dir, name, flags, Mode::empty())?,
            _ => return Err(invalid_path()),
        }
    }
    Ok(dir)
}

#[cfg(unix)]
pub(crate) fn names(path: &Path, budget: &mut usize) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in rustix::fs::Dir::new(directory(path)?)? {
        *budget = budget.checked_sub(1).ok_or_else(|| io::Error::other("directory scan limit reached"))?;
        let entry = entry?;
        if let Ok(name) = entry.file_name().to_str()
            && !matches!(name, "." | "..")
        {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

#[cfg(not(unix))]
pub(crate) fn open_file(_path: &Path) -> io::Result<File> {
    Err(unsupported())
}

#[cfg(not(unix))]
pub(crate) fn names(_path: &Path, _budget: &mut usize) -> io::Result<Vec<String>> {
    Err(unsupported())
}

#[cfg(not(unix))]
fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "confined Codex reads are unavailable on this platform")
}
