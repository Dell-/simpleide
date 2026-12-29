//! What differs by operating system for the tree's file operations: the trash and a copied link.

use std::path::Path;

use crate::ops::Refused;

/// Moves `path` to the desktop's trash.
#[cfg(target_os = "linux")]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    let output = std::process::Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|error| Refused::Failed(format!("gio: {error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Refused::Failed(String::from_utf8_lossy(&output.stderr).trim().to_string()))
    }
}

/// Asks the system itself, which needs no permission to control the Finder.
#[cfg(target_os = "macos")]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    use objc2_foundation::{NSFileManager, NSURL};

    let url = NSURL::from_file_path(path)
        .ok_or_else(|| Refused::Failed(String::from("The path cannot be given to the system.")))?;
    let moved = NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None);
    moved.map_err(|error| Refused::Failed(error.localizedDescription().to_string()))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn to_trash(_path: &Path) -> Result<(), Refused> {
    Err(Refused::NotHere(crate::ops::Lack::Trash))
}

pub(crate) fn copy_link(source: &Path, target: &Path) -> Result<(), Refused> {
    #[cfg(unix)]
    {
        Ok(std::os::unix::fs::symlink(std::fs::read_link(source)?, target)?)
    }
    #[cfg(not(unix))]
    {
        Err(Refused::NotHere(crate::ops::Lack::LinkCopy))
    }
}

/// What `is_system_hidden` hides, in the words of a sentence.
pub const SYSTEM_HIDES: &str =
    if cfg!(windows) { "Files and folders with the Hidden attribute." } else { "Names that start with a dot." };

/// What the name alone says of `is_system_hidden`; on Windows nothing.
pub fn is_system_hidden_name(name: &str) -> bool {
    !cfg!(windows) && name.starts_with('.')
}

/// `is_system_hidden` of an entry that has a new name: on Windows the attribute stays.
pub(crate) fn is_system_hidden_as(name: &str, before: bool) -> bool {
    if cfg!(windows) { before } else { is_system_hidden_name(name) }
}

/// Whether two names that differ in letter case only are usually one file.
pub(crate) const FILE_NAMES_IGNORE_CASE: bool = cfg!(any(windows, target_os = "macos"));

/// The attribute of the listing itself, so nothing more is read.
#[cfg(windows)]
pub(crate) fn is_system_hidden(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt as _;

    const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
    entry.metadata().is_ok_and(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

#[cfg(not(windows))]
pub(crate) fn is_system_hidden(entry: &std::fs::DirEntry) -> bool {
    entry.file_name().as_encoded_bytes().starts_with(b".")
}
