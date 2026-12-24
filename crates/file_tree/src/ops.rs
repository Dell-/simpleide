//! The tree's file operations, the one writer of the user's files in the file tree (AR-22): what is made, renamed,
//! copied or replaced never overwrites anything, and a replaced item goes to the trash. Every call blocks: callers run
//! them off the UI thread.

use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;

use crate::os::copy_link;
pub use crate::os::to_trash;

/// Fails when `target` exists.
pub fn ensure_free(target: &Path) -> Result<()> {
    if target.symlink_metadata().is_ok() {
        return Err(Error::new(ErrorKind::AlreadyExists, "a file or folder with this name exists"));
    }
    Ok(())
}

/// A new empty file, or a folder; the folders on the way are made.
pub fn create(target: &Path, folder: bool) -> Result<()> {
    if folder {
        return fs::create_dir_all(target);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new().write(true).create_new(true).open(target).map(drop)
}

pub fn rename(source: &Path, target: &Path) -> Result<()> {
    ensure_free(target)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(source, target)
}

pub fn write_new(target: &Path, bytes: &[u8]) -> Result<()> {
    ensure_free(target)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(target, bytes)
}

/// Copies a file, a link (as a link) or a folder with everything in it; a folder is not copied into itself.
pub fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    let meta = source.symlink_metadata()?;
    if meta.is_dir() {
        if target.starts_with(source) {
            return Err(std::io::Error::other("a folder cannot be pasted into itself"));
        }
        fs::create_dir(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
        Ok(())
    } else if meta.file_type().is_symlink() {
        copy_link(source, target)
    } else {
        copy_file(source, target)
    }
}

/// `create_new`: a target made by another copy in the meantime is never written over.
fn copy_file(source: &Path, target: &Path) -> std::io::Result<()> {
    let mut from = fs::File::open(source)?;
    let mut to = fs::OpenOptions::new().write(true).create_new(true).open(target)?;
    std::io::copy(&mut from, &mut to)?;
    to.set_permissions(from.metadata()?.permissions())
}

/// Replaces `target` with a copy of `source`. The copy is made first, beside the old one, so a copy that fails leaves the
/// old one in place; then the old one goes to the trash and the copy takes its name.
pub fn replace(source: &Path, target: &Path) -> std::result::Result<(), String> {
    if source.starts_with(target) {
        return Err(String::from("the copied item is inside the one it would replace"));
    }
    let name = target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let copy = target.with_file_name(format!(".{name}.{stamp:x}.new"));
    let made = copy_tree(source, &copy).map_err(|error| error.to_string()).and_then(|()| to_trash(target));
    if let Err(error) = made {
        if copy.symlink_metadata().is_ok() {
            let _ = if copy.is_dir() { fs::remove_dir_all(&copy) } else { fs::remove_file(&copy) };
        }
        return Err(error);
    }
    fs::rename(&copy, target)
        .map_err(|error| format!("{error}; the old one is in the trash and the copy is kept as {}", copy.display()))
}
