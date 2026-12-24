//! What differs by operating system for the tree's file operations: the trash and a copied link.

use std::path::Path;

/// Moves `path` to the desktop's trash; the error is the text to show.
#[cfg(target_os = "linux")]
pub fn to_trash(path: &Path) -> Result<(), String> {
    let output = std::process::Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|error| format!("gio: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Asks the system itself, which needs no permission to control the Finder.
#[cfg(target_os = "macos")]
pub fn to_trash(path: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSURL};

    let url = NSURL::from_file_path(path).ok_or("The path cannot be given to the system.")?;
    let moved = NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None);
    moved.map_err(|error| error.localizedDescription().to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn to_trash(_path: &Path) -> Result<(), String> {
    Err(String::from("Moving to the trash is not available on this system yet."))
}

pub(crate) fn copy_link(source: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(std::fs::read_link(source)?, target)
    }
    #[cfg(not(unix))]
    {
        Err(std::io::Error::other("copying a link is not available on this system yet"))
    }
}
