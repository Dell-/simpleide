//! The step of a save that differs between the systems: the written file takes the place of the old one.

use std::fs::{self, File, Metadata};
use std::path::Path;
#[cfg(not(unix))]
use std::{io, path::PathBuf};

#[cfg(not(unix))]
use super::hook::{self, Step};
use super::{SaveReason, io_reason};

/// Puts the written `file` (at `temp`) in the place of `path`, all or nothing, and returns its metadata: read from the
/// handle after the rename, so it is this file's whatever happens at the path.
#[cfg(unix)]
pub(super) fn replace(
    file: File,
    temp: &Path,
    path: &Path,
    _original: Option<&Metadata>,
    _check: impl Fn() -> Result<(), SaveReason>,
) -> Result<Metadata, SaveReason> {
    fs::rename(temp, path).and_then(|()| file.metadata()).map_err(io_reason)
}

/// Windows: `ReplaceFileW` keeps the old file's access list, alternate streams, creation time, compression and
/// encryption, and fails where it cannot; hidden, system and the like are set on the new file before. The call opens the
/// new file for itself alone, so the handle is closed first. `check` says whether the old file is still the version the
/// caller holds; it is asked again before every further try, because whoever held the file may have changed it.
#[cfg(not(unix))]
pub(super) fn replace(
    file: File,
    temp: &Path,
    path: &Path,
    original: Option<&Metadata>,
    check: impl Fn() -> Result<(), SaveReason>,
) -> Result<Metadata, SaveReason> {
    drop(file);
    let written = fs::metadata(temp).map_err(io_reason)?;
    let Some(original) = original else {
        return fs::rename(temp, path).map(|()| written).map_err(io_reason);
    };
    set_attributes(temp, original).map_err(io_reason)?;
    // Without a name to set the old file aside, one of the call's failures leaves no file at `path` at all.
    let mut aside = temp.as_os_str().to_owned();
    aside.push(".old");
    let aside = PathBuf::from(aside);
    if let Err(reason) = when_free(|| replace_file(path, temp, &aside), check) {
        let absent = || if path.exists() { Err(SaveReason::ChangedOnDisk) } else { Ok(()) };
        if absent().is_ok() && aside.exists() && when_free(|| fs::rename(&aside, path), absent).is_err() {
            let name = aside.file_name().unwrap_or_default().to_string_lossy().into_owned();
            return Err(SaveReason::SetAside(name));
        }
        return Err(reason);
    }
    // The save has happened; a leftover that cannot be removed is no failure of it.
    let _ = fs::remove_file(&aside);
    // The streams that came over may have moved the modified time. Another program's write in this moment is still
    // found: one of another length by the stamp, one of the same length by the hash (`disk::changed`, the racy rule).
    Ok(fs::metadata(path).ok().filter(|now| now.len() == written.len()).unwrap_or(written))
}

/// Tries again for a moment while another program, such as a scanner, holds a file; `check` allows each further try.
#[cfg(not(unix))]
fn when_free(
    mut step: impl FnMut() -> io::Result<()>,
    check: impl Fn() -> Result<(), SaveReason>,
) -> Result<(), SaveReason> {
    const SHARING_VIOLATION: i32 = 32;
    for _ in 0..3 {
        match step() {
            Err(error) if error.raw_os_error() == Some(SHARING_VIOLATION) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
                hook::before(Step::Recheck).map_err(io_reason)?;
                check()?;
            }
            result => return result.map_err(io_reason),
        }
    }
    step().map_err(io_reason)
}

/// Gives the file at `path` the attributes of `original` a program may set.
#[cfg(windows)]
fn set_attributes(path: &Path, original: &Metadata) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    }
    // Hidden, system, archive, not indexed; `NORMAL` stands for none.
    const KEPT: u32 = 0x2 | 0x4 | 0x20 | 0x2000;
    const NORMAL: u32 = 0x80;
    let kept = original.file_attributes() & KEPT;
    let name: Vec<u16> = verbatim(path).as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the name ends in a zero and lives through the call.
    let done = unsafe { SetFileAttributesW(name.as_ptr(), if kept == 0 { NORMAL } else { kept }) };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// `path` in the form without the 260 characters' limit, which std gives its own calls; as it is where it has none.
#[cfg(windows)]
fn verbatim(path: &Path) -> PathBuf {
    let folder = path.parent().and_then(|folder| folder.canonicalize().ok());
    folder.zip(path.file_name()).map_or_else(|| path.to_path_buf(), |(folder, name)| folder.join(name))
}

#[cfg(windows)]
fn replace_file(path: &Path, new: &Path, aside: &Path) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut c_void,
            reserved: *mut c_void,
        ) -> i32;
    }
    let wide = |path: &Path| -> Vec<u16> { verbatim(path).as_os_str().encode_wide().chain([0]).collect() };
    let (path, new, aside) = (wide(path), wide(new), wide(aside));
    // SAFETY: the three names end in a zero and live through the call; the last two arguments must be null.
    let done = unsafe { ReplaceFileW(path.as_ptr(), new.as_ptr(), aside.as_ptr(), 0, null_mut(), null_mut()) };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
