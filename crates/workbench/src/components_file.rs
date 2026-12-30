//! The user's own file of the components switched off: where it is, and the one way it is read and written.

use std::fs::{self, File};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::project_text::LOCKED_REASON;
use crate::{os, private_file};

/// More than any list of parts needs.
pub const MAX_BYTES: u64 = 64 * 1024;

/// Why the file could not be read or written.
#[derive(Debug, PartialEq, Eq)]
pub struct FileError {
    pub path: PathBuf,
    pub reason: String,
}

pub fn path(app_home: &Path) -> PathBuf {
    app_home.join("components")
}

/// What `parse` makes of the file's bytes, of none when there is no file. The file is never touched.
pub fn read<T>(app_home: &Path, parse: impl FnOnce(&[u8]) -> Result<T, String>) -> Result<T, FileError> {
    let file = path(app_home);
    let bytes = bytes(&file).map_err(|unread| match unread {
        Unread::Unfit(reason) => reason.to_owned(),
        Unread::Failed(reason) => reason,
    });
    bytes.and_then(|bytes| parse(&bytes)).map_err(|reason| FileError { path: file, reason })
}

/// Puts what `change` makes of the file in its place, under a lock so that two windows do not lose each other's change;
/// `deadline` bounds the wait for it. A file that is not understood is set aside first and counts as none: its new path
/// is returned.
pub fn change<T>(
    app_home: &Path,
    deadline: Instant,
    parse: impl Fn(&[u8]) -> Result<T, String>,
    change: impl FnOnce(T) -> String,
) -> Result<Option<PathBuf>, FileError> {
    let file = path(app_home);
    let replace = || -> Result<Option<PathBuf>, String> {
        os::ensure_private_dir(app_home).map_err(failed)?;
        let lock = private_file::lock(&app_home.join("components.lock"), deadline).map_err(failed)?;
        let _lock = lock.ok_or(LOCKED_REASON)?;
        let understood = match bytes(&file) {
            Ok(bytes) => parse(&bytes).ok(),
            Err(Unread::Unfit(_)) => None,
            // It may pass, and the choices in the file are still good then.
            Err(Unread::Failed(reason)) => return Err(reason),
        };
        let unfit = understood.is_none();
        let current = match understood {
            Some(current) => current,
            None => parse(b"")?,
        };
        let text = change(current);
        if text.len() as u64 > MAX_BYTES {
            return Err(TOO_LARGE.into());
        }
        let mut kept = None;
        // Set aside only when its successor is on the disk: a process that ends in between leaves a file.
        let written = private_file::write_file_after(&file, text, || {
            if unfit {
                kept = Some(private_file::move_aside(&file)?);
            }
            Ok(())
        });
        // Without a file the next launch would have every part on and say nothing.
        if let (Err(_), Some(kept)) = (&written, &kept) {
            private_file::put_back(kept, &file).map_err(failed)?;
        }
        written.map_err(failed)?;
        Ok(kept)
    };
    replace().map_err(|reason| FileError { path: file.clone(), reason })
}

const TOO_LARGE: &str = "the file is too large";

/// Why the file's bytes were not had.
enum Unread {
    /// What stands there is no list of parts.
    Unfit(&'static str),
    /// The system did not give it.
    Failed(String),
}

fn failed(error: std::io::Error) -> String {
    error.kind().to_string()
}

fn bytes(file: &Path) -> Result<Vec<u8>, Unread> {
    let unread = |error| Unread::Failed(failed(error));
    match fs::symlink_metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(unread(error)),
        // A link could lead anywhere, and the opening of a pipe waits for its writer.
        Ok(meta) if !meta.is_file() => return Err(Unread::Unfit("it is not a regular file")),
        Ok(_) => {}
    }
    let mut bytes = Vec::new();
    File::open(file).map_err(unread)?.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(unread)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Unread::Unfit(TOO_LARGE));
    }
    Ok(bytes)
}
